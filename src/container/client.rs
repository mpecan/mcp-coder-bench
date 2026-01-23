//! Docker client abstraction for mockability.

use anyhow::{Context, Result};
use async_trait::async_trait;
use bollard::auth::DockerCredentials;
use bollard::container::{
    Config, CreateContainerOptions, LogOutput, LogsOptions, RemoveContainerOptions,
    StartContainerOptions, WaitContainerOptions,
};
use bollard::image::BuildImageOptions;
use bollard::Docker;
use futures::StreamExt;
use std::collections::HashMap;

/// Abstraction over Docker API operations for testability
#[cfg_attr(test, mockall::automock)]
#[async_trait]
pub trait DockerClient: Send + Sync {
    /// Ping the Docker daemon
    async fn ping(&self) -> Result<()>;

    /// Create a container
    async fn create_container(&self, name: &str, config: Config<String>) -> Result<String>;

    /// Start a container
    async fn start_container(&self, id: &str) -> Result<()>;

    /// Wait for a container to complete
    async fn wait_container(&self, id: &str) -> Result<i64>;

    /// Get container logs
    async fn logs(&self, id: &str) -> Result<String>;

    /// Remove a container
    async fn remove_container(&self, id: &str, force: bool) -> Result<()>;

    /// Kill a container
    async fn kill_container(&self, id: &str) -> Result<()>;

    /// Check if an image exists
    async fn image_exists(&self, tag: &str) -> Result<bool>;

    /// Build an image from a tar context
    async fn build_image(&self, tag: &str, context: Vec<u8>) -> Result<()>;
}

/// Implementation of DockerClient using bollard
pub struct BollardClient {
    docker: Docker,
}

impl BollardClient {
    /// Create a new BollardClient from a Docker connection
    pub fn new(docker: Docker) -> Self {
        Self { docker }
    }

    /// Connect to Docker using local defaults
    pub fn connect_local() -> Result<Self> {
        let docker =
            Docker::connect_with_local_defaults().context("Failed to connect to Docker daemon")?;
        Ok(Self::new(docker))
    }

    /// Connect to Docker using a socket path
    pub fn connect_socket(socket_path: &str) -> Result<Self> {
        let docker = Docker::connect_with_socket(socket_path, 120, bollard::API_DEFAULT_VERSION)
            .context("Failed to connect to Docker socket")?;
        Ok(Self::new(docker))
    }

    /// Get the underlying bollard Docker instance
    pub fn inner(&self) -> &Docker {
        &self.docker
    }
}

#[async_trait]
impl DockerClient for BollardClient {
    async fn ping(&self) -> Result<()> {
        self.docker
            .ping()
            .await
            .context("Docker daemon is not responding")?;
        Ok(())
    }

    async fn create_container(&self, name: &str, config: Config<String>) -> Result<String> {
        let options = CreateContainerOptions {
            name,
            platform: None,
        };

        let response = self
            .docker
            .create_container(Some(options), config)
            .await
            .context("Failed to create container")?;

        Ok(response.id)
    }

    async fn start_container(&self, id: &str) -> Result<()> {
        self.docker
            .start_container(id, None::<StartContainerOptions<String>>)
            .await
            .context("Failed to start container")?;
        Ok(())
    }

    async fn wait_container(&self, id: &str) -> Result<i64> {
        let options = WaitContainerOptions {
            condition: "not-running",
        };

        let mut stream = self.docker.wait_container(id, Some(options));

        if let Some(result) = stream.next().await {
            match result {
                Ok(response) => Ok(response.status_code),
                Err(e) => Err(anyhow::anyhow!("Wait failed: {}", e)),
            }
        } else {
            Ok(0)
        }
    }

    async fn logs(&self, id: &str) -> Result<String> {
        let options = LogsOptions::<String> {
            stdout: true,
            stderr: true,
            follow: false,
            ..Default::default()
        };

        let mut logs = String::new();
        let mut stream = self.docker.logs(id, Some(options));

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

    async fn remove_container(&self, id: &str, force: bool) -> Result<()> {
        let options = RemoveContainerOptions {
            force,
            ..Default::default()
        };

        self.docker
            .remove_container(id, Some(options))
            .await
            .context("Failed to remove container")?;
        Ok(())
    }

    async fn kill_container(&self, id: &str) -> Result<()> {
        // Ignore errors when killing - container might already be stopped
        let _ = self.docker.kill_container::<&str>(id, None).await;
        Ok(())
    }

    async fn image_exists(&self, tag: &str) -> Result<bool> {
        Ok(self.docker.inspect_image(tag).await.is_ok())
    }

    async fn build_image(&self, tag: &str, context: Vec<u8>) -> Result<()> {
        let options = BuildImageOptions {
            dockerfile: "Dockerfile",
            t: tag,
            rm: true,
            ..Default::default()
        };

        // Pass empty credentials map instead of None to avoid Podman header parsing issues
        let credentials: HashMap<String, DockerCredentials> = HashMap::new();
        let mut stream = self
            .docker
            .build_image(options, Some(credentials), Some(context.into()));

        while let Some(result) = stream.next().await {
            match result {
                Ok(output) => {
                    if let Some(error) = output.error {
                        anyhow::bail!("Build error: {}", error);
                    }
                }
                Err(e) => {
                    anyhow::bail!("Build failed: {}", e);
                }
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_bollard_client_creation() {
        // This test verifies that BollardClient can be created
        // Actual connection may fail in CI environments without Docker
        let result = BollardClient::connect_local();
        // We just verify it doesn't panic, success depends on Docker availability
        let _ = result;
    }

    #[tokio::test]
    async fn test_mock_docker_client() {
        let mut mock = MockDockerClient::new();
        mock.expect_ping().times(1).returning(|| Ok(()));

        let result = mock.ping().await;
        assert!(result.is_ok());
    }
}
