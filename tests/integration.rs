//! Integration tests for container operations using mocks.

use anyhow::Result;
use async_trait::async_trait;
use bollard::container::Config;
use std::sync::atomic::{AtomicU32, Ordering};

use mcp_coder_bench::container::{ContainerInspectInfo, ContainerRuntime, DockerClient};

/// Mock Docker client for testing
pub struct MockClient {
    ping_result: Result<()>,
    create_result: Result<String>,
    start_result: Result<()>,
    wait_result: Result<i64>,
    logs_result: Result<String>,
    image_exists_result: Result<bool>,
    call_count: AtomicU32,
}

impl Default for MockClient {
    fn default() -> Self {
        Self::new()
    }
}

impl MockClient {
    pub fn new() -> Self {
        Self {
            ping_result: Ok(()),
            create_result: Ok("container-id-123".to_string()),
            start_result: Ok(()),
            wait_result: Ok(0),
            logs_result: Ok("mock output".to_string()),
            image_exists_result: Ok(true),
            call_count: AtomicU32::new(0),
        }
    }

    pub fn with_ping_error(mut self, err: &str) -> Self {
        self.ping_result = Err(anyhow::anyhow!("{}", err));
        self
    }

    pub fn with_wait_result(mut self, exit_code: i64) -> Self {
        self.wait_result = Ok(exit_code);
        self
    }

    pub fn with_logs(mut self, logs: String) -> Self {
        self.logs_result = Ok(logs);
        self
    }

    pub fn with_image_exists(mut self, exists: bool) -> Self {
        self.image_exists_result = Ok(exists);
        self
    }

    pub fn call_count(&self) -> u32 {
        self.call_count.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl DockerClient for MockClient {
    async fn ping(&self) -> Result<()> {
        self.call_count.fetch_add(1, Ordering::SeqCst);
        self.ping_result
            .as_ref()
            .map(|_| ())
            .map_err(|e| anyhow::anyhow!("{}", e))
    }

    async fn create_container(&self, _name: &str, _config: Config<String>) -> Result<String> {
        self.call_count.fetch_add(1, Ordering::SeqCst);
        self.create_result
            .as_ref()
            .cloned()
            .map_err(|e| anyhow::anyhow!("{}", e))
    }

    async fn start_container(&self, _id: &str) -> Result<()> {
        self.call_count.fetch_add(1, Ordering::SeqCst);
        self.start_result
            .as_ref()
            .map(|_| ())
            .map_err(|e| anyhow::anyhow!("{}", e))
    }

    async fn wait_container(&self, _id: &str) -> Result<i64> {
        self.call_count.fetch_add(1, Ordering::SeqCst);
        self.wait_result
            .as_ref()
            .cloned()
            .map_err(|e| anyhow::anyhow!("{}", e))
    }

    async fn logs(&self, _id: &str) -> Result<String> {
        self.call_count.fetch_add(1, Ordering::SeqCst);
        self.logs_result
            .as_ref()
            .cloned()
            .map_err(|e| anyhow::anyhow!("{}", e))
    }

    async fn stream_logs(&self, _id: &str, _print_output: bool) -> Result<String> {
        self.logs(_id).await
    }

    async fn stream_logs_with_callback(
        &self,
        id: &str,
        callback: Option<mcp_coder_bench::container::StreamCallback>,
    ) -> Result<String> {
        let logs = self.logs(id).await?;
        // If callback provided, call it for each line
        if let Some(cb) = callback {
            for line in logs.lines() {
                cb(line);
            }
        }
        Ok(logs)
    }

    async fn remove_container(&self, _id: &str, _force: bool) -> Result<()> {
        self.call_count.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    async fn kill_container(&self, _id: &str) -> Result<()> {
        self.call_count.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    async fn image_exists(&self, _tag: &str) -> Result<bool> {
        self.call_count.fetch_add(1, Ordering::SeqCst);
        self.image_exists_result
            .as_ref()
            .cloned()
            .map_err(|e| anyhow::anyhow!("{}", e))
    }

    async fn build_image(&self, _tag: &str, _context: Vec<u8>) -> Result<()> {
        self.call_count.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    async fn inspect_container(&self, _id: &str) -> Result<ContainerInspectInfo> {
        self.call_count.fetch_add(1, Ordering::SeqCst);
        Ok(ContainerInspectInfo {
            running: false,
            exit_code: self.wait_result.as_ref().cloned().unwrap_or(0),
        })
    }

    async fn remove_image(&self, _tag: &str) -> Result<()> {
        self.call_count.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

// Container Tests

#[tokio::test]
async fn test_mock_client_ping_success() {
    let client = MockClient::new();
    assert!(client.ping().await.is_ok());
    assert_eq!(client.call_count(), 1);
}

#[tokio::test]
async fn test_mock_client_ping_failure() {
    let client = MockClient::new().with_ping_error("connection refused");
    let result = client.ping().await;
    assert!(result.is_err());
    assert!(
        result
            .unwrap_err()
            .to_string()
            .contains("connection refused")
    );
}

#[tokio::test]
async fn test_mock_client_container_lifecycle() {
    let client = MockClient::new()
        .with_logs("test output".to_string())
        .with_wait_result(0);

    // Create container
    let id = client
        .create_container("test", Config::default())
        .await
        .unwrap();
    assert_eq!(id, "container-id-123");

    // Start container
    client.start_container(&id).await.unwrap();

    // Wait for container
    let exit_code = client.wait_container(&id).await.unwrap();
    assert_eq!(exit_code, 0);

    // Get logs
    let logs = client.logs(&id).await.unwrap();
    assert_eq!(logs, "test output");

    // Remove container
    client.remove_container(&id, true).await.unwrap();

    // Verify call count (5 operations)
    assert_eq!(client.call_count(), 5);
}

#[tokio::test]
async fn test_mock_client_non_zero_exit() {
    let client = MockClient::new().with_wait_result(1);

    let exit_code = client.wait_container("test").await.unwrap();
    assert_eq!(exit_code, 1);
}

#[tokio::test]
async fn test_mock_client_image_check() {
    // Image exists
    let client = MockClient::new().with_image_exists(true);
    assert!(client.image_exists("test:latest").await.unwrap());

    // Image doesn't exist
    let client = MockClient::new().with_image_exists(false);
    assert!(!client.image_exists("test:latest").await.unwrap());
}

// Runtime Tests

#[tokio::test]
async fn test_runtime_detection_auto() {
    // Auto-detect should either succeed (Docker/Podman available) or fail gracefully
    let result = ContainerRuntime::detect("auto").await;

    // If successful, verify we get a valid runtime
    if let Ok(runtime) = result {
        assert!(runtime.name() == "Docker" || runtime.name() == "Podman");
    }
    // If it fails, that's okay - no runtime available
}

#[tokio::test]
async fn test_runtime_detection_docker() {
    let result = ContainerRuntime::detect("docker").await;

    // Either Docker is available or we get an error
    match result {
        Ok(runtime) => {
            assert_eq!(runtime, ContainerRuntime::Docker);
            assert_eq!(runtime.name(), "Docker");
        }
        Err(e) => {
            // Expected if Docker not installed
            let msg = e.to_string().to_lowercase();
            assert!(
                msg.contains("docker") || msg.contains("connect") || msg.contains("daemon"),
                "Unexpected error: {}",
                e
            );
        }
    }
}

#[tokio::test]
async fn test_runtime_detection_podman() {
    let result = ContainerRuntime::detect("podman").await;

    // Either Podman is available or we get an error
    match result {
        Ok(runtime) => {
            assert_eq!(runtime, ContainerRuntime::Podman);
            assert_eq!(runtime.name(), "Podman");
        }
        Err(e) => {
            // Expected if Podman not installed
            let msg = e.to_string().to_lowercase();
            assert!(
                msg.contains("podman") || msg.contains("connect") || msg.contains("daemon"),
                "Unexpected error: {}",
                e
            );
        }
    }
}
