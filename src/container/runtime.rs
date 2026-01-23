//! Container runtime detection and abstraction.

use anyhow::{Context, Result};
use bollard::Docker;

/// Supported container runtimes
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerRuntime {
    Docker,
    Podman,
}

impl ContainerRuntime {
    /// Detect available container runtime
    pub async fn detect(preference: &str) -> Result<Self> {
        match preference.to_lowercase().as_str() {
            "docker" => {
                Self::check_docker().await?;
                Ok(ContainerRuntime::Docker)
            }
            "podman" => {
                Self::check_podman().await?;
                Ok(ContainerRuntime::Podman)
            }
            "auto" | _ => Self::auto_detect().await,
        }
    }

    /// Auto-detect available runtime, preferring Docker
    async fn auto_detect() -> Result<Self> {
        // Try Docker first
        if Self::check_docker().await.is_ok() {
            return Ok(ContainerRuntime::Docker);
        }

        // Try Podman
        if Self::check_podman().await.is_ok() {
            return Ok(ContainerRuntime::Podman);
        }

        anyhow::bail!(
            "No container runtime found. Please install Docker or Podman.\n\
             Docker: https://docs.docker.com/get-docker/\n\
             Podman: https://podman.io/getting-started/installation"
        )
    }

    /// Check if Docker is available
    async fn check_docker() -> Result<()> {
        let docker = Docker::connect_with_local_defaults()
            .context("Failed to connect to Docker")?;

        docker
            .ping()
            .await
            .context("Docker daemon is not responding")?;

        Ok(())
    }

    /// Check if Podman is available
    async fn check_podman() -> Result<()> {
        // Podman can expose a Docker-compatible API
        // Try standard Podman socket locations
        let podman_socket = if cfg!(target_os = "macos") {
            format!(
                "unix:///Users/{}/.local/share/containers/podman/machine/podman.sock",
                std::env::var("USER").unwrap_or_default()
            )
        } else {
            format!(
                "unix:///run/user/{}/podman/podman.sock",
                users::get_current_uid()
            )
        };

        let docker = Docker::connect_with_socket(&podman_socket, 120, bollard::API_DEFAULT_VERSION)
            .context("Failed to connect to Podman")?;

        docker
            .ping()
            .await
            .context("Podman daemon is not responding")?;

        Ok(())
    }

    /// Get connection for this runtime
    pub async fn connect(&self) -> Result<Docker> {
        match self {
            ContainerRuntime::Docker => {
                Docker::connect_with_local_defaults().context("Failed to connect to Docker")
            }
            ContainerRuntime::Podman => {
                let podman_socket = if cfg!(target_os = "macos") {
                    format!(
                        "unix:///Users/{}/.local/share/containers/podman/machine/podman.sock",
                        std::env::var("USER").unwrap_or_default()
                    )
                } else {
                    format!(
                        "unix:///run/user/{}/podman/podman.sock",
                        users::get_current_uid()
                    )
                };

                Docker::connect_with_socket(&podman_socket, 120, bollard::API_DEFAULT_VERSION)
                    .context("Failed to connect to Podman")
            }
        }
    }

    /// Get human-readable name
    pub fn name(&self) -> &'static str {
        match self {
            ContainerRuntime::Docker => "Docker",
            ContainerRuntime::Podman => "Podman",
        }
    }
}
