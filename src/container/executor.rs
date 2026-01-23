//! Container execution for benchmarks.

use anyhow::{Context, Result};
use bollard::container::{
    Config, CreateContainerOptions, LogOutput, LogsOptions, RemoveContainerOptions,
    StartContainerOptions, WaitContainerOptions,
};
use bollard::Docker;
use futures::StreamExt;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;

use super::image::ImageBuilder;
use super::runtime::ContainerRuntime;
use crate::config::{BenchmarkConfig, Scenario};
use crate::prompt::PromptTemplate;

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
    image_builder: Arc<ImageBuilder>,
    /// Active container names for cleanup on cancellation
    active_containers: Arc<RwLock<HashSet<String>>>,
}

impl ContainerExecutor {
    /// Create a new container executor
    pub async fn new(runtime: ContainerRuntime, config: &BenchmarkConfig) -> Result<Self> {
        let docker = runtime.connect().await?;
        let image_builder = ImageBuilder::new(docker.clone());
        let image_tag = "mcp-coder-bench:latest".to_string();

        // Build image if not exists
        if !image_builder.image_exists(&image_tag).await {
            println!("Building benchmark container image...");
            // Use first scenario for base image (MCP config passed at runtime)
            let base_scenario = &config.scenarios[0];
            image_builder.build_image(base_scenario, &image_tag).await?;
            println!("Image built successfully.");
        }

        Ok(Self {
            docker: Arc::new(docker),
            config: Arc::new(config.clone()),
            image_tag,
            image_builder: Arc::new(image_builder),
            active_containers: Arc::new(RwLock::new(HashSet::new())),
        })
    }

    /// Run a benchmark container for a scenario
    pub async fn run(
        &self,
        scenario: &Scenario,
        run_id: &str,
        run_number: u32,
        cancel_token: CancellationToken,
    ) -> Result<ContainerOutput> {
        let start_time = std::time::Instant::now();

        // Generate container name
        let container_name = format!("mcp-bench-{}", run_id.replace('_', "-"));

        // Load and render prompt template
        let prompt = self.read_prompt_file(scenario, run_number).await?;

        // Build command
        let cmd = self.build_command(&prompt, scenario);

        // Create MCP config temp file if needed
        let mcp_config_path = if !scenario.mcp_config.is_empty() {
            let mcp_json = super::image::generate_mcp_config(scenario)?;
            let temp_path = std::env::temp_dir().join(format!("mcp-config-{}.json", run_id));
            tokio::fs::write(&temp_path, &mcp_json)
                .await
                .context("Failed to write MCP config file")?;
            Some(temp_path)
        } else {
            None
        };

        // Create container config
        let container_config = self.create_container_config(scenario, &cmd, mcp_config_path.as_ref())?;

        // Create container
        let create_options = CreateContainerOptions {
            name: &container_name,
            platform: None,
        };

        self.docker
            .create_container(Some(create_options), container_config)
            .await
            .context("Failed to create container")?;

        // Register container for cleanup on cancellation
        self.register_container(&container_name).await;

        // Start container
        self.docker
            .start_container(&container_name, None::<StartContainerOptions<String>>)
            .await
            .context("Failed to start container")?;

        // Wait for container with timeout, racing against cancellation
        let timeout = Duration::from_secs(self.config.task.timeout_seconds);
        let wait_future = self.wait_for_container(&container_name);
        let timeout_future = tokio::time::timeout(timeout, wait_future);

        let result = tokio::select! {
            res = timeout_future => res,
            _ = cancel_token.cancelled() => {
                // Cancelled - cleanup and return error
                let _ = self.docker.kill_container::<&str>(&container_name, None).await;
                self.cleanup_container(&container_name).await;
                anyhow::bail!("Execution cancelled by user");
            }
        };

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

        // Cleanup container
        self.cleanup_container(&container_name).await;

        // Cleanup MCP config temp file
        if let Some(mcp_path) = mcp_config_path {
            let _ = tokio::fs::remove_file(&mcp_path).await;
        }

        let wall_time = start_time.elapsed().as_secs_f64();

        Ok(ContainerOutput {
            raw_output: logs,
            exit_code,
            wall_time_seconds: wall_time,
        })
    }

    /// Register a container as active for cleanup tracking
    async fn register_container(&self, container_name: &str) {
        let mut containers = self.active_containers.write().await;
        containers.insert(container_name.to_string());
    }

    /// Unregister a container from active tracking
    async fn unregister_container(&self, container_name: &str) {
        let mut containers = self.active_containers.write().await;
        containers.remove(container_name);
    }

    /// Cleanup all active containers (called on cancellation)
    pub async fn cleanup_all(&self) {
        let containers = self.active_containers.read().await;
        for container_name in containers.iter() {
            eprintln!("Cleaning up container: {}", container_name);
            let _ = self.docker.kill_container::<&str>(container_name, None).await;
            let options = RemoveContainerOptions {
                force: true,
                ..Default::default()
            };
            let _ = self.docker.remove_container(container_name, Some(options)).await;
        }
    }

    /// Read and render the prompt file with template variables
    async fn read_prompt_file(&self, scenario: &Scenario, run_number: u32) -> Result<String> {
        let prompt_path = &self.config.task.prompt_file;
        let template = PromptTemplate::load(prompt_path).await?;

        // Build template variables
        let vars = PromptTemplate::build_variables(
            &scenario.name,
            run_number,
            &self.config.task.workspace,
        );

        Ok(template.render(&vars))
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
        mcp_config_path: Option<&PathBuf>,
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

        // Build volume mounts
        let mut binds = vec![format!("{}:/workspace:rw", workspace_path.display())];

        // Mount MCP config file if provided
        if let Some(mcp_path) = mcp_config_path {
            let mcp_path_str = mcp_path.display().to_string();
            binds.push(format!("{}:/root/.mcp.json:ro", mcp_path_str));
        }

        // Build host config with volume mounts
        let host_config = bollard::models::HostConfig {
            binds: Some(binds),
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
        // Unregister from active containers
        self.unregister_container(container_name).await;

        let options = RemoveContainerOptions {
            force: true,
            ..Default::default()
        };

        let _ = self.docker.remove_container(container_name, Some(options)).await;
    }
}
