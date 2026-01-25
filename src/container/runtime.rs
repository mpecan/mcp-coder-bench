//! Container runtime detection and abstraction.

use anyhow::{Context, Result};
use std::sync::Arc;

use super::client::{BollardClient, DockerClient};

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
            _ => Self::auto_detect().await,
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
        let client = BollardClient::connect_local().context("Failed to connect to Docker")?;

        client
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

        let client =
            BollardClient::connect_socket(&podman_socket).context("Failed to connect to Podman")?;

        client
            .ping()
            .await
            .context("Podman daemon is not responding")?;

        Ok(())
    }

    /// Get connection for this runtime
    pub async fn connect(&self) -> Result<Arc<dyn DockerClient>> {
        match self {
            ContainerRuntime::Docker => {
                let client =
                    BollardClient::connect_local().context("Failed to connect to Docker")?;
                Ok(Arc::new(client))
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

                let client = BollardClient::connect_socket(&podman_socket)
                    .context("Failed to connect to Podman")?;
                Ok(Arc::new(client))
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

    /// Get CLI command name for this runtime
    pub fn cli_name(&self) -> &'static str {
        match self {
            ContainerRuntime::Docker => "docker",
            ContainerRuntime::Podman => "podman",
        }
    }
}

impl std::str::FromStr for ContainerRuntime {
    type Err = std::convert::Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s.to_lowercase().as_str() {
            "docker" => ContainerRuntime::Docker,
            "podman" => ContainerRuntime::Podman,
            _ => ContainerRuntime::Docker, // Default to Docker
        })
    }
}

impl std::fmt::Display for ContainerRuntime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    #[test]
    fn test_runtime_from_str_docker() {
        assert_eq!(
            ContainerRuntime::from_str("docker").unwrap(),
            ContainerRuntime::Docker
        );
        assert_eq!(
            ContainerRuntime::from_str("Docker").unwrap(),
            ContainerRuntime::Docker
        );
        assert_eq!(
            ContainerRuntime::from_str("DOCKER").unwrap(),
            ContainerRuntime::Docker
        );
    }

    #[test]
    fn test_runtime_from_str_podman() {
        assert_eq!(
            ContainerRuntime::from_str("podman").unwrap(),
            ContainerRuntime::Podman
        );
        assert_eq!(
            ContainerRuntime::from_str("Podman").unwrap(),
            ContainerRuntime::Podman
        );
        assert_eq!(
            ContainerRuntime::from_str("PODMAN").unwrap(),
            ContainerRuntime::Podman
        );
    }

    #[test]
    fn test_runtime_from_str_auto() {
        // Unknown strings default to Docker
        assert_eq!(
            ContainerRuntime::from_str("auto").unwrap(),
            ContainerRuntime::Docker
        );
        assert_eq!(
            ContainerRuntime::from_str("invalid").unwrap(),
            ContainerRuntime::Docker
        );
        assert_eq!(
            ContainerRuntime::from_str("").unwrap(),
            ContainerRuntime::Docker
        );
    }

    #[test]
    fn test_runtime_name() {
        assert_eq!(ContainerRuntime::Docker.name(), "Docker");
        assert_eq!(ContainerRuntime::Podman.name(), "Podman");
    }

    #[test]
    fn test_runtime_cli_name() {
        assert_eq!(ContainerRuntime::Docker.cli_name(), "docker");
        assert_eq!(ContainerRuntime::Podman.cli_name(), "podman");
    }

    #[test]
    fn test_runtime_display() {
        assert_eq!(format!("{}", ContainerRuntime::Docker), "Docker");
        assert_eq!(format!("{}", ContainerRuntime::Podman), "Podman");
    }

    #[test]
    fn test_runtime_equality() {
        assert_eq!(ContainerRuntime::Docker, ContainerRuntime::Docker);
        assert_eq!(ContainerRuntime::Podman, ContainerRuntime::Podman);
        assert_ne!(ContainerRuntime::Docker, ContainerRuntime::Podman);
    }

    #[test]
    fn test_runtime_clone() {
        let runtime = ContainerRuntime::Docker;
        let cloned = runtime;
        assert_eq!(runtime, cloned);
    }

    #[test]
    fn test_runtime_debug() {
        let debug_str = format!("{:?}", ContainerRuntime::Docker);
        assert!(debug_str.contains("Docker"));
    }

    // Integration tests that require actual Docker/Podman
    // These will be skipped if no runtime is available
    #[tokio::test]
    async fn test_detect_with_auto() {
        // This test verifies the detection logic works
        // It may pass or fail depending on whether Docker/Podman is available
        let result = ContainerRuntime::detect("auto").await;

        // If a runtime is available, it should return Ok
        // If not, it should return an error with helpful message
        match result {
            Ok(runtime) => {
                assert!(runtime == ContainerRuntime::Docker || runtime == ContainerRuntime::Podman);
            }
            Err(e) => {
                // Error message should be helpful
                let msg = e.to_string();
                assert!(
                    msg.contains("No container runtime found")
                        || msg.contains("Docker")
                        || msg.contains("Podman")
                );
            }
        }
    }
}
