//! Container orchestration for Docker and Podman.

mod client;
mod executor;
mod image;
pub mod retry;
mod runtime;

pub use client::{BollardClient, ContainerInspectInfo, DockerClient, StreamCallback};
pub use executor::{ContainerExecutor, ContainerOutput};
pub use image::ImageBuilder;
pub use retry::{RetryConfig, is_transient_docker_error, with_retry};
pub use runtime::ContainerRuntime;

#[cfg(test)]
pub use client::MockDockerClient;
