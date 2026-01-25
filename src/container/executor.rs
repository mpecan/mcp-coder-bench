//! Container execution for benchmarks.

use anyhow::{Context, Result};
use bollard::container::Config;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, warn};

use super::client::DockerClient;
use super::image::ImageBuilder;
use super::runtime::ContainerRuntime;
use crate::config::{BenchmarkConfig, Scenario};
use crate::progress::StreamingTracker;
use crate::prompt::PromptTemplate;
use indicatif::ProgressBar;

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
    client: Arc<dyn DockerClient>,
    config: Arc<BenchmarkConfig>,
    image_tag: String,
    #[allow(dead_code)]
    image_builder: Arc<ImageBuilder>,
    /// Active container names for cleanup on cancellation
    active_containers: Arc<RwLock<HashSet<String>>>,
}

impl ContainerExecutor {
    /// Create a new container executor
    pub async fn new(runtime: ContainerRuntime, config: &BenchmarkConfig) -> Result<Self> {
        Self::new_with_options(runtime, config, false).await
    }

    /// Create a new container executor with options
    pub async fn new_with_options(
        runtime: ContainerRuntime,
        config: &BenchmarkConfig,
        rebuild_image: bool,
    ) -> Result<Self> {
        let client = runtime.connect().await?;
        let image_builder = ImageBuilder::new_dummy();

        // Use custom image tag if specified, otherwise default
        let image_tag = config
            .container
            .image
            .clone()
            .unwrap_or_else(|| "mcp-coder-bench:latest".to_string());

        // Remove existing image if rebuild requested
        if rebuild_image && client.image_exists(&image_tag).await? {
            println!("Removing existing container image...");
            client.remove_image(&image_tag).await?;
            println!("Image removed.");
        }

        // Build image if not exists (skip if using pre-built custom image)
        if !client.image_exists(&image_tag).await? {
            println!("Building benchmark container image...");

            // Use CLI-based build if custom builder is specified (respects .dockerignore)
            // Otherwise use bollard API with tar archive
            if config.container.builder.is_some() {
                ImageBuilder::build_with_cli(runtime.name(), &image_tag, &config.container)?;
            } else {
                let base_scenario = &config.scenarios[0];
                let context =
                    image_builder.create_build_context(base_scenario, &config.container)?;
                client.build_image(&image_tag, context).await?;
            }

            println!("Image built successfully.");
        }

        Ok(Self {
            client,
            config: Arc::new(config.clone()),
            image_tag,
            image_builder: Arc::new(image_builder),
            active_containers: Arc::new(RwLock::new(HashSet::new())),
        })
    }

    /// Create a new container executor with a custom DockerClient (for testing)
    #[cfg(test)]
    pub fn with_client(
        client: Arc<dyn DockerClient>,
        config: &BenchmarkConfig,
        image_tag: String,
    ) -> Self {
        Self {
            client,
            config: Arc::new(config.clone()),
            image_tag,
            image_builder: Arc::new(ImageBuilder::new_dummy()),
            active_containers: Arc::new(RwLock::new(HashSet::new())),
        }
    }

    /// Run a benchmark container for a scenario
    pub async fn run(
        &self,
        scenario: &Scenario,
        run_id: &str,
        run_number: u32,
        cancel_token: CancellationToken,
    ) -> Result<ContainerOutput> {
        self.run_with_workspace(scenario, run_id, run_number, cancel_token, None)
            .await
    }

    /// Run a benchmark container for a scenario with optional workspace override
    /// If workspace_path is provided, it overrides the config's workspace (for isolated workspaces)
    pub async fn run_with_workspace(
        &self,
        scenario: &Scenario,
        run_id: &str,
        run_number: u32,
        cancel_token: CancellationToken,
        workspace_path: Option<&std::path::Path>,
    ) -> Result<ContainerOutput> {
        self.run_with_progress(
            scenario,
            run_id,
            run_number,
            cancel_token,
            workspace_path,
            None,
        )
        .await
    }

    /// Run a benchmark container with streaming progress updates
    /// progress_bar: Optional progress bar to update with live streaming stats
    pub async fn run_with_progress(
        &self,
        scenario: &Scenario,
        run_id: &str,
        run_number: u32,
        cancel_token: CancellationToken,
        workspace_path: Option<&std::path::Path>,
        progress_bar: Option<ProgressBar>,
    ) -> Result<ContainerOutput> {
        let start_time = std::time::Instant::now();

        // Generate container name
        let container_name = format!("mcp-bench-{}", run_id.replace('_', "-"));
        debug!(container_name = %container_name, "Generated container name");

        // Load and render prompt template
        let prompt = self.read_prompt_file(scenario, run_number).await?;
        debug!(prompt_len = prompt.len(), "Loaded prompt template");

        // Always create MCP config file (empty {} for non-MCP scenarios)
        // This allows us to always use --mcp-config in ENTRYPOINT
        // Write to ~/.mcp-coder-bench/tmp/ instead of system temp dir
        // because Podman on macOS can't access /private/var/folders/...
        let mcp_json = super::image::generate_mcp_config(scenario)?;
        let home_dir = std::env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| PathBuf::from("."));
        let mcp_tmp_dir = home_dir.join(".mcp-coder-bench").join("tmp");
        tokio::fs::create_dir_all(&mcp_tmp_dir)
            .await
            .context("Failed to create MCP config temp directory")?;
        let mcp_config_path = mcp_tmp_dir.join(format!("mcp-config-{}.json", run_id));
        tokio::fs::write(&mcp_config_path, &mcp_json)
            .await
            .context("Failed to write MCP config file")?;

        let has_mcp = !scenario.mcp_config.is_empty();
        debug!(
            path = ?mcp_config_path,
            has_mcp = has_mcp,
            config = %mcp_json,
            "Wrote MCP config"
        );

        // Build command - just the prompt (--mcp-config is in ENTRYPOINT)
        let cmd = vec![prompt.clone()];
        debug!(cmd = ?cmd, "Built container command");

        // Create container config (use provided workspace or fall back to config)
        let effective_workspace = workspace_path
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| self.config.task.workspace.clone());

        debug!(
            workspace = ?effective_workspace,
            exists = effective_workspace.exists(),
            "Using workspace"
        );

        let container_config = self.create_container_config(
            scenario,
            &cmd,
            Some(&mcp_config_path),
            &effective_workspace,
        )?;

        debug!(
            image = ?container_config.image,
            binds = ?container_config.host_config.as_ref().and_then(|hc| hc.binds.as_ref()),
            "Creating container"
        );

        // Create container
        let container_id = match self
            .client
            .create_container(&container_name, container_config)
            .await
        {
            Ok(id) => id,
            Err(e) => {
                error!(error = ?e, "Container creation failed");
                return Err(e).with_context(|| {
                    format!(
                        "Failed to create container (workspace: {:?})",
                        effective_workspace
                    )
                });
            }
        };

        debug!(container_id = %&container_id[..12.min(container_id.len())], "Container created");

        // Register container for cleanup on cancellation
        self.register_container(&container_name).await;

        debug!("Starting container");

        // Start container
        self.client
            .start_container(&container_name)
            .await
            .context("Failed to start container")?;

        info!(
            timeout_seconds = self.config.task.timeout_seconds,
            "Container started, waiting for completion"
        );

        // Wait for container with timeout, racing against cancellation
        let timeout = Duration::from_secs(self.config.task.timeout_seconds);
        let container_name_clone = container_name.clone();
        let client_clone = self.client.clone();

        // Create streaming tracker for live progress updates
        let tracker = Arc::new(StreamingTracker::new(progress_bar));
        let callback = tracker.create_callback();

        let wait_and_log_future = async {
            let (wait_result, logs) = tokio::join!(
                self.client.wait_container(&container_name),
                client_clone.stream_logs_with_callback(&container_name_clone, Some(callback))
            );
            (wait_result, logs)
        };

        let timeout_future = tokio::time::timeout(timeout, wait_and_log_future);

        // Track whether we timed out (None = timeout, Some = got result)
        let outcome: Option<(Result<i64>, Result<String>)> = tokio::select! {
            res = timeout_future => {
                match res {
                    Ok((wait_res, log_res)) => Some((wait_res, log_res)),
                    Err(_) => None, // Timeout
                }
            },
            _ = cancel_token.cancelled() => {
                // Cancelled - cleanup and return error
                warn!("Cancelled by user, killing container");
                let _ = self.client.kill_container(&container_name).await;
                self.cleanup_container(&container_name).await;
                anyhow::bail!("Execution cancelled by user");
            }
        };

        // Handle timeout case
        let (result, logs) = match outcome {
            Some((wait_res, log_res)) => (Some(wait_res), log_res),
            None => (None, Err(anyhow::anyhow!("Timeout"))),
        };

        // Get logs (either from streaming or fetch them now if streaming failed)
        let logs = match logs {
            Ok(l) => l,
            Err(_) => self.client.logs(&container_name).await.unwrap_or_default(),
        };

        debug!(log_bytes = logs.len(), "Collected container logs");

        // Get exit code
        let exit_code = match result {
            Some(Ok(code)) => {
                debug!(exit_code = code, "Container exited");
                code
            }
            Some(Err(e)) => {
                // Wait failed - try to inspect the container for exit code (Podman compatibility)
                warn!(error = %e, "Wait error, trying inspect fallback");
                match self.client.inspect_container(&container_name).await {
                    Ok(info) => {
                        if !info.running {
                            debug!(exit_code = info.exit_code, "Inspect fallback succeeded");
                            info.exit_code
                        } else {
                            // Container still running, this shouldn't happen
                            warn!("Container still running after wait, killing");
                            let _ = self.client.kill_container(&container_name).await;
                            self.cleanup_container(&container_name).await;
                            return Err(e).context("Wait failed and container was still running");
                        }
                    }
                    Err(inspect_err) => {
                        error!(error = %inspect_err, "Inspect fallback also failed");
                        self.cleanup_container(&container_name).await;
                        return Err(e).context("Wait failed and could not inspect container");
                    }
                }
            }
            None => {
                // Timeout - kill container
                warn!(timeout = ?timeout, "Timeout reached, killing container");
                let _ = self.client.kill_container(&container_name).await;
                self.cleanup_container(&container_name).await;
                anyhow::bail!("Container execution timed out after {:?}", timeout);
            }
        };

        // Cleanup container
        self.cleanup_container(&container_name).await;

        // Cleanup MCP config temp file
        let _ = tokio::fs::remove_file(&mcp_config_path).await;

        let wall_time = start_time.elapsed().as_secs_f64();
        info!(
            wall_time_seconds = wall_time,
            exit_code = exit_code,
            "Run complete"
        );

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
            info!(container = %container_name, "Cleaning up container");
            let _ = self.client.kill_container(container_name).await;
            let _ = self.client.remove_container(container_name, true).await;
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

    /// Create container configuration
    fn create_container_config(
        &self,
        scenario: &Scenario,
        cmd: &[String],
        mcp_config_path: Option<&PathBuf>,
        workspace: &std::path::Path,
    ) -> Result<Config<String>> {
        // Resolve workspace path
        let workspace_path = std::fs::canonicalize(workspace)
            .with_context(|| format!("Failed to resolve workspace path: {:?}", workspace))?;

        // Build environment variables
        // Use stream-json format to capture individual tool calls (including MCP tools)
        let mut env = vec![
            format!(
                "ANTHROPIC_API_KEY={}",
                std::env::var("ANTHROPIC_API_KEY").unwrap_or_default()
            ),
            "CLAUDE_CODE_OUTPUT_FORMAT=stream-json".to_string(),
        ];

        // Add scenario-specific environment variables
        for (key, value) in &scenario.env {
            env.push(format!("{}={}", key, value));
        }

        // Build volume mounts (workspace + optional MCP config)
        let mut binds = vec![format!("{}:/workspace:rw", workspace_path.display())];

        // Mount MCP config file if provided (to non-root user's home)
        if let Some(mcp_path) = mcp_config_path {
            let mcp_path_str = mcp_path.display().to_string();
            binds.push(format!("{}:/home/claude/.mcp.json:ro", mcp_path_str));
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

    /// Clean up container
    async fn cleanup_container(&self, container_name: &str) {
        // Unregister from active containers
        self.unregister_container(container_name).await;

        let _ = self.client.remove_container(container_name, true).await;
    }
}
