//! Configuration schema types.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Authentication configuration
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AuthConfig {
    /// Use Claude Max/Pro subscription instead of API key
    /// Extracts OAuth token from macOS Keychain and passes to container
    #[serde(default)]
    pub use_claude_subscription: bool,

    /// OAuth token for Claude Max/Pro subscription (optional)
    /// If not provided, will attempt to extract from macOS Keychain
    #[serde(default)]
    pub oauth_token: Option<String>,
}

/// Root configuration for a benchmark
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BenchmarkConfig {
    /// Name of the benchmark
    pub name: String,

    /// List of scenarios to run
    pub scenarios: Vec<Scenario>,

    /// Task definition
    pub task: TaskConfig,

    /// Container configuration (optional)
    #[serde(default)]
    pub container: ContainerConfig,

    /// Execution settings
    #[serde(default)]
    pub execution: ExecutionConfig,

    /// Output settings
    #[serde(default)]
    pub output: OutputConfig,

    /// Authentication settings
    #[serde(default)]
    pub auth: AuthConfig,
}

impl BenchmarkConfig {
    /// Load configuration from a file
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        super::ConfigLoader::load(path)
    }
}

/// A benchmark scenario
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Scenario {
    /// Unique name for this scenario
    pub name: String,

    /// Human-readable description
    #[serde(default)]
    pub description: String,

    /// MCP server configuration
    #[serde(default)]
    pub mcp_config: McpConfig,

    /// Additional environment variables
    #[serde(default)]
    pub env: HashMap<String, String>,
}

/// MCP server configuration (Claude Code format)
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct McpConfig {
    /// Map of server names to their configurations
    #[serde(default, rename = "mcpServers")]
    pub mcp_servers: HashMap<String, McpServerConfig>,
}

impl McpConfig {
    /// Check if any MCP servers are configured
    pub fn is_empty(&self) -> bool {
        self.mcp_servers.is_empty()
    }
}

/// Configuration for a single MCP server
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpServerConfig {
    /// Command to execute
    pub command: String,

    /// Arguments to pass to the command
    #[serde(default)]
    pub args: Vec<String>,

    /// Environment variables for the server
    #[serde(default)]
    pub env: HashMap<String, String>,
}

/// Container configuration
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ContainerConfig {
    /// Custom image tag to use (skip building, use pre-existing image)
    #[serde(default)]
    pub image: Option<String>,

    /// Builder configuration for MCP server
    /// If specified, we'll build the MCP server and copy artifacts to our runtime
    #[serde(default)]
    pub builder: Option<BuilderConfig>,

    /// Artifacts to copy from builder stage to runtime
    /// Only used when builder is specified
    #[serde(default)]
    pub artifacts: Vec<ArtifactConfig>,
}

/// Builder stage configuration for building MCP servers
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BuilderConfig {
    /// Path to build context directory containing Dockerfile and source
    /// The Dockerfile should build the MCP server binary
    pub context: PathBuf,

    /// Optional: specific stage name to use from multi-stage Dockerfile
    /// If not specified, the entire Dockerfile is used as the builder
    #[serde(default)]
    pub stage: Option<String>,

    /// Optional: path to Dockerfile within context (default: Dockerfile)
    #[serde(default)]
    pub dockerfile: Option<PathBuf>,
}

/// Artifact to copy from builder to runtime
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArtifactConfig {
    /// Path in the builder stage (source)
    pub from: String,

    /// Path in the runtime container (destination)
    pub to: String,
}

/// Task configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskConfig {
    /// Path to the prompt file
    pub prompt_file: PathBuf,

    /// Path to the workspace directory
    pub workspace: PathBuf,

    /// Timeout in seconds
    #[serde(default = "default_timeout")]
    pub timeout_seconds: u64,

    /// Workspace reset strategy: "git" (default), "copy", or "none"
    #[serde(default = "default_reset_strategy")]
    pub reset_strategy: String,
}

fn default_reset_strategy() -> String {
    "git".to_string()
}

fn default_timeout() -> u64 {
    600
}

/// Execution configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutionConfig {
    /// Number of runs per scenario
    #[serde(default = "default_runs")]
    pub runs_per_scenario: usize,

    /// Maximum parallel executions
    #[serde(default = "default_parallelism")]
    pub parallelism: usize,

    /// Container runtime preference
    #[serde(default = "default_runtime")]
    pub container_runtime: String,

    /// Retry configuration for transient failures
    #[serde(default)]
    pub retry: crate::container::retry::RetryConfig,
}

fn default_runs() -> usize {
    3
}

fn default_parallelism() -> usize {
    1
}

fn default_runtime() -> String {
    "auto".to_string()
}

impl Default for ExecutionConfig {
    fn default() -> Self {
        Self {
            runs_per_scenario: default_runs(),
            parallelism: default_parallelism(),
            container_runtime: default_runtime(),
            retry: crate::container::retry::RetryConfig::default(),
        }
    }
}

/// Output configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutputConfig {
    /// Directory for results
    #[serde(default = "default_directory")]
    pub directory: String,

    /// Output formats to generate
    #[serde(default = "default_formats")]
    pub formats: Vec<String>,
}

fn default_directory() -> String {
    "results/".to_string()
}

fn default_formats() -> Vec<String> {
    vec!["json".to_string(), "markdown".to_string()]
}

impl Default for OutputConfig {
    fn default() -> Self {
        Self {
            directory: default_directory(),
            formats: default_formats(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_minimal_config() {
        let yaml = r#"
name: "Test"
scenarios:
  - name: "baseline"
    mcp_config: {}
task:
  prompt_file: "prompt.md"
  workspace: "test/"
"#;
        let config: BenchmarkConfig = serde_yaml::from_str(yaml).unwrap();
        assert_eq!(config.name, "Test");
        assert_eq!(config.scenarios.len(), 1);
        assert_eq!(config.execution.runs_per_scenario, 3);
    }

    #[test]
    fn test_parse_full_config() {
        let yaml = r#"
name: "Full Test"
scenarios:
  - name: "baseline"
    description: "No MCP"
    mcp_config: {}
  - name: "with-mcp"
    description: "With MCP"
    mcp_config:
      mcpServers:
        test:
          command: "/bin/test"
          args: ["--flag"]
task:
  prompt_file: "prompt.md"
  workspace: "test/"
  timeout_seconds: 300
execution:
  runs_per_scenario: 5
  parallelism: 4
  container_runtime: "docker"
output:
  directory: "output/"
  formats: ["json", "csv"]
"#;
        let config: BenchmarkConfig = serde_yaml::from_str(yaml).unwrap();
        assert_eq!(config.scenarios.len(), 2);
        assert_eq!(config.execution.runs_per_scenario, 5);
        assert_eq!(config.execution.parallelism, 4);
        assert!(!config.scenarios[1].mcp_config.is_empty());
    }

    #[test]
    fn test_parse_config_with_auth() {
        let yaml = r#"
name: "Test"
scenarios:
  - name: "baseline"
task:
  prompt_file: "prompt.md"
  workspace: "test/"
auth:
  use_claude_subscription: true
"#;
        let config: BenchmarkConfig = serde_yaml::from_str(yaml).unwrap();
        assert!(config.auth.use_claude_subscription);
        assert!(config.auth.oauth_token.is_none());
    }

    #[test]
    fn test_parse_config_with_auth_token() {
        let yaml = r#"
name: "Test"
scenarios:
  - name: "baseline"
task:
  prompt_file: "prompt.md"
  workspace: "test/"
auth:
  use_claude_subscription: true
  oauth_token: "test-token-123"
"#;
        let config: BenchmarkConfig = serde_yaml::from_str(yaml).unwrap();
        assert!(config.auth.use_claude_subscription);
        assert_eq!(config.auth.oauth_token, Some("test-token-123".to_string()));
    }

    #[test]
    fn test_auth_defaults_to_disabled() {
        let yaml = r#"
name: "Test"
scenarios:
  - name: "baseline"
task:
  prompt_file: "prompt.md"
  workspace: "test/"
"#;
        let config: BenchmarkConfig = serde_yaml::from_str(yaml).unwrap();
        assert!(!config.auth.use_claude_subscription);
    }
}
