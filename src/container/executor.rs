//! Container execution for benchmarks.

use anyhow::{Context, Result};
use bollard::container::{
    Config, CreateContainerOptions, LogOutput, LogsOptions, RemoveContainerOptions,
    StartContainerOptions, WaitContainerOptions,
};
use bollard::Docker;
use futures::StreamExt;
use std::sync::Arc;
use std::time::Duration;

use super::runtime::ContainerRuntime;
use crate::config::{BenchmarkConfig, Scenario};

/// Output from a container execution
#[derive(Debug, Clone)]
pub struct ContainerOutput {
    /// Raw stdout/stderr output
    pub raw_output: String,

    /// Exit code (0 = success)
    pub exit_code: i64,

    /// Wall clock time in seconds
    pub wall_time_seconds: f64,
}

/// Executor for running benchmark containers
#[derive(Clone)]
pub struct ContainerExecutor {
    docker: Arc<Docker>,
    config: Arc<BenchmarkConfig>,
    image_tag: String,
}

impl ContainerExecutor {
    /// Create a new container executor
    pub async fn new(runtime: ContainerRuntime, config: &BenchmarkConfig) -> Result<Self> {
        let docker = runtime.connect().await?;

        Ok(Self {
            docker: Arc::new(docker),
            config: Arc::new(config.clone()),
            image_tag: "mcp-coder-bench:latest".to_string(),
        })
    }

    /// Run a benchmark container for a scenario
    pub async fn run(&self, scenario: &Scenario, run_id: &str) -> Result<ContainerOutput> {
        let start_time = std::time::Instant::now();

        // Generate container name
        let container_name = format!("mcp-bench-{}", run_id.replace('_', "-"));

        // Read prompt file
        let prompt = self.read_prompt_file().await?;

        // Build command
        let cmd = self.build_command(&prompt, scenario);

        // Create container config
        let container_config = self.create_container_config(scenario, &cmd)?;

        // Create container
        let create_options = CreateContainerOptions {
            name: &container_name,
            platform: None,
        };

        self.docker
            .create_container(Some(create_options), container_config)
            .await
            .context("Failed to create container")?;

        // Start container
        self.docker
            .start_container(&container_name, None::<StartContainerOptions<String>>)
            .await
            .context("Failed to start container")?;

        // Wait for container with timeout
        let timeout = Duration::from_secs(self.config.task.timeout_seconds);
        let result = tokio::time::timeout(timeout, self.wait_for_container(&container_name)).await;

        // Collect logs
        let logs = self.collect_logs(&container_name).await?;

        // Get exit code
        let exit_code = match result {
            Ok(Ok(code)) => code,
            Ok(Err(e)) => {
                self.cleanup_container(&container_name).await;
                return Err(e);
            }
            Err(_) => {
                // Timeout - kill container
                let _ = self.docker.kill_container::<&str>(&container_name, None).await;
                self.cleanup_container(&container_name).await;
                anyhow::bail!("Container execution timed out after {:?}", timeout);
            }
        };

        // Cleanup
        self.cleanup_container(&container_name).await;

        let wall_time = start_time.elapsed().as_secs_f64();

        Ok(ContainerOutput {
            raw_output: logs,
            exit_code,
            wall_time_seconds: wall_time,
        })
    }

    /// Read the prompt file
    async fn read_prompt_file(&self) -> Result<String> {
        let prompt_path = &self.config.task.prompt_file;
        tokio::fs::read_to_string(prompt_path)
            .await
            .with_context(|| format!("Failed to read prompt file: {:?}", prompt_path))
    }

    /// Build the command to run
    fn build_command(&self, prompt: &str, _scenario: &Scenario) -> Vec<String> {
        vec![
            "claude".to_string(),
            "--print".to_string(),
            "--output-format".to_string(),
            "json".to_string(),
            "--dangerously-skip-permissions".to_string(),
            "-p".to_string(),
            prompt.to_string(),
        ]
    }

    /// Create container configuration
    fn create_container_config(
        &self,
        scenario: &Scenario,
        cmd: &[String],
    ) -> Result<Config<String>> {
        // Resolve workspace path
        let workspace_path = std::fs::canonicalize(&self.config.task.workspace)
            .with_context(|| {
                format!(
                    "Failed to resolve workspace path: {:?}",
                    self.config.task.workspace
                )
            })?;

        // Build environment variables
        let mut env = vec![
            format!(
                "ANTHROPIC_API_KEY={}",
                std::env::var("ANTHROPIC_API_KEY").unwrap_or_default()
            ),
            "CLAUDE_CODE_OUTPUT_FORMAT=json".to_string(),
        ];

        // Add scenario-specific environment variables
        for (key, value) in &scenario.env {
            env.push(format!("{}={}", key, value));
        }

        // Build MCP config if needed
        if !scenario.mcp_config.is_empty() {
            let mcp_json = serde_json::to_string(&scenario.mcp_config)?;
            env.push(format!("CLAUDE_MCP_CONFIG={}", mcp_json));
        }

        // Build host config with volume mount
        let host_config = bollard::models::HostConfig {
            binds: Some(vec![format!("{}:/workspace:rw", workspace_path.display())]),
            ..Default::default()
        };

        Ok(Config {
            image: Some(self.image_tag.clone()),
            cmd: Some(cmd.to_vec()),
            env: Some(env),
            working_dir: Some("/workspace".to_string()),
            host_config: Some(host_config),
            ..Default::default()
        })
    }

    /// Wait for container to complete
    async fn wait_for_container(&self, container_name: &str) -> Result<i64> {
        let options = WaitContainerOptions {
            condition: "not-running",
        };

        let mut stream = self.docker.wait_container(container_name, Some(options));

        while let Some(result) = stream.next().await {
            match result {
                Ok(response) => {
                    return Ok(response.status_code);
                }
                Err(e) => {
                    return Err(anyhow::anyhow!("Wait failed: {}", e));
                }
            }
        }

        Ok(0)
    }

    /// Collect container logs
    async fn collect_logs(&self, container_name: &str) -> Result<String> {
        let options = LogsOptions::<String> {
            stdout: true,
            stderr: true,
            follow: false,
            ..Default::default()
        };

        let mut logs = String::new();
        let mut stream = self.docker.logs(container_name, Some(options));

        while let Some(result) = stream.next().await {
            match result {
                Ok(LogOutput::StdOut { message }) => {
                    logs.push_str(&String::from_utf8_lossy(&message));
                }
                Ok(LogOutput::StdErr { message }) => {
                    logs.push_str(&String::from_utf8_lossy(&message));
                }
                Ok(_) => {}
                Err(e) => {
                    return Err(anyhow::anyhow!("Log collection failed: {}", e));
                }
            }
        }

        Ok(logs)
    }

    /// Clean up container
    async fn cleanup_container(&self, container_name: &str) {
        let options = RemoveContainerOptions {
            force: true,
            ..Default::default()
        };

        let _ = self.docker.remove_container(container_name, Some(options)).await;
    }
}
