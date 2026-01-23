//! Error types with actionable suggestions for users.

use thiserror::Error;

/// Custom error types for the benchmark tool with user-friendly messages
#[derive(Error, Debug)]
pub enum BenchError {
    /// Docker daemon is not running or not accessible
    #[error(
        "Docker daemon not responding.\n\nSuggestions:\n  - Ensure Docker Desktop is running\n  - Check 'docker ps' works in terminal\n  - On Linux, try: sudo systemctl start docker"
    )]
    DockerNotRunning,

    /// Podman daemon is not running or not accessible
    #[error(
        "Podman daemon not responding.\n\nSuggestions:\n  - Start Podman machine: podman machine start\n  - Check 'podman ps' works in terminal"
    )]
    PodmanNotRunning,

    /// No container runtime found
    #[error(
        "No container runtime found.\n\nSuggestions:\n  - Install Docker: https://docs.docker.com/get-docker/\n  - Or install Podman: https://podman.io/getting-started/installation"
    )]
    NoContainerRuntime,

    /// Configuration file not found
    #[error(
        "Config file not found: {path}\n\nSuggestions:\n  - Create with: mcp-coder-bench init > {path}\n  - Check the file path is correct"
    )]
    ConfigNotFound { path: String },

    /// Configuration file has invalid syntax
    #[error(
        "Invalid config syntax in {path}: {details}\n\nSuggestions:\n  - Check YAML syntax at line {line}\n  - Generate a valid template: mcp-coder-bench init"
    )]
    ConfigInvalid {
        path: String,
        details: String,
        line: usize,
    },

    /// Workspace directory not found
    #[error(
        "Workspace not found: {path}\n\nSuggestions:\n  - Create directory: mkdir -p {path}\n  - Check the path in your config file"
    )]
    WorkspaceNotFound { path: String },

    /// Prompt file not found
    #[error(
        "Prompt file not found: {path}\n\nSuggestions:\n  - Create the prompt file at: {path}\n  - Check the 'prompt_file' path in your config"
    )]
    PromptNotFound { path: String },

    /// API key is not set
    #[error(
        "ANTHROPIC_API_KEY environment variable not set.\n\nSuggestions:\n  - export ANTHROPIC_API_KEY=sk-ant-...\n  - Get an API key at: https://console.anthropic.com/"
    )]
    ApiKeyNotSet,

    /// Workspace is not a git repository (when reset_strategy=git)
    #[error(
        "Workspace is not a git repository: {path}\n\nSuggestions:\n  - Initialize git: cd {path} && git init && git add . && git commit -m 'initial'\n  - Or change reset_strategy to 'copy' or 'none' in config"
    )]
    NotGitRepo { path: String },

    /// Container image not found
    #[error(
        "Container image not found: {tag}\n\nSuggestions:\n  - Run a benchmark first to build the image\n  - Or build manually: docker build -t {tag} ."
    )]
    ImageNotFound { tag: String },

    /// Container execution timeout
    #[error(
        "Container execution timed out after {seconds}s.\n\nSuggestions:\n  - Increase timeout_seconds in config\n  - Check if the task is too complex\n  - Verify the container isn't stuck"
    )]
    ContainerTimeout { seconds: u64 },

    /// Container exited with non-zero code
    #[error(
        "Container exited with code {code}.\n\nDetails: {details}\n\nSuggestions:\n  - Check the container logs above\n  - Verify the prompt is valid\n  - Check workspace permissions"
    )]
    ContainerFailed { code: i64, details: String },

    /// Results directory not found
    #[error(
        "Results directory not found: {path}\n\nSuggestions:\n  - Run benchmarks first: mcp-coder-bench run\n  - Check the path is correct"
    )]
    ResultsNotFound { path: String },

    /// No results files found in directory
    #[error(
        "No result files found in: {path}\n\nSuggestions:\n  - Ensure benchmarks completed successfully\n  - Look for .json files in the directory"
    )]
    NoResultsFound { path: String },

    /// Invalid result file format
    #[error("Invalid result file format: {path}\n\nDetails: {details}")]
    InvalidResultFormat { path: String, details: String },

    /// Network error during container operation
    #[error(
        "Network error during container operation: {details}\n\nSuggestions:\n  - Check your network connection\n  - Retry the operation"
    )]
    NetworkError { details: String },

    /// Permission denied error
    #[error(
        "Permission denied: {details}\n\nSuggestions:\n  - Check file/directory permissions\n  - On Linux, you may need to add user to docker group: sudo usermod -aG docker $USER"
    )]
    PermissionDenied { details: String },
}

impl BenchError {
    /// Check if this error is transient and may succeed on retry
    pub fn is_transient(&self) -> bool {
        matches!(
            self,
            BenchError::DockerNotRunning
                | BenchError::PodmanNotRunning
                | BenchError::NetworkError { .. }
                | BenchError::ContainerTimeout { .. }
        )
    }
}

/// Helper function to check if an anyhow error is a transient BenchError
pub fn is_transient_error(error: &anyhow::Error) -> bool {
    if let Some(bench_error) = error.downcast_ref::<BenchError>() {
        return bench_error.is_transient();
    }

    // Check for common transient patterns in error messages
    let msg = error.to_string().to_lowercase();
    msg.contains("connection refused")
        || msg.contains("connection reset")
        || msg.contains("timeout")
        || msg.contains("503")
        || msg.contains("429")
        || msg.contains("too many requests")
        || msg.contains("service unavailable")
        || msg.contains("temporary failure")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_error_formatting() {
        let error = BenchError::ConfigNotFound {
            path: "config.yaml".to_string(),
        };
        let msg = error.to_string();
        assert!(msg.contains("config.yaml"));
        assert!(msg.contains("Suggestions"));
        assert!(msg.contains("mcp-coder-bench init"));
    }

    #[test]
    fn test_is_transient() {
        assert!(BenchError::DockerNotRunning.is_transient());
        assert!(
            BenchError::NetworkError {
                details: "timeout".to_string()
            }
            .is_transient()
        );

        assert!(
            !BenchError::ConfigNotFound {
                path: "x".to_string()
            }
            .is_transient()
        );
        assert!(!BenchError::ApiKeyNotSet.is_transient());
    }

    #[test]
    fn test_is_transient_error_helper() {
        let transient = anyhow::anyhow!("connection refused");
        assert!(is_transient_error(&transient));

        let transient_503 = anyhow::anyhow!("server returned 503 Service Unavailable");
        assert!(is_transient_error(&transient_503));

        let permanent = anyhow::anyhow!("file not found");
        assert!(!is_transient_error(&permanent));
    }
}
