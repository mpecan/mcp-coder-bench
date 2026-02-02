//! Implementation of the `init` command.

use anyhow::Result;

use super::InitArgs;

/// Execute the init command to generate a sample configuration
pub fn execute(args: InitArgs) -> Result<()> {
    let config = if args.with_boarder {
        generate_boarder_config()
    } else {
        generate_basic_config()
    };

    if let Some(output_path) = &args.output {
        std::fs::write(output_path, &config)?;
        eprintln!("Configuration written to {:?}", output_path);
    } else {
        println!("{}", config);
    }

    Ok(())
}

fn generate_basic_config() -> String {
    r#"# mcp-coder-bench configuration
name: "MCP Benchmark"

# =============================================================================
# Authentication (choose ONE method)
# =============================================================================
#
# Method 1: API Key (pay-per-use) - Recommended for benchmarks
#   Set the ANTHROPIC_API_KEY environment variable before running:
#     export ANTHROPIC_API_KEY=sk-ant-api03-...
#   No config changes needed - the API key is read from the environment.
#
# Method 2: Claude Max/Pro subscription (no extra API costs)
#   Uncomment the auth section below and set use_claude_subscription: true
#   The OAuth token will be obtained from one of these sources (in order):
#     1. oauth_token in config (below)
#     2. CLAUDE_CODE_OAUTH_TOKEN environment variable
#     3. macOS Keychain (automatic after logging in with 'claude' CLI)
#
# Example for Claude Max/Pro subscription:
# auth:
#   use_claude_subscription: true
#   # Optional: Provide token directly (overrides env var and Keychain)
#   # oauth_token: "your-oauth-token-here"
#
# Tip: Run 'mcp-coder-bench validate config.yaml' to check authentication.
# =============================================================================

# Container configuration (optional)
# Use this section to build a custom container with your MCP server
# container:
#   # Builder: compile MCP server from source
#   builder:
#     context: "../my-mcp-server"  # Directory with Dockerfile and source
#     # stage: "builder"          # Optional: specific stage from multi-stage Dockerfile
#
#   # Artifacts to copy from builder to runtime
#   artifacts:
#     - from: "/build/target/release/my-mcp"
#       to: "/usr/local/bin/my-mcp"
#
#   # Or use a pre-built image:
#   # image: "my-registry/my-mcp-image:latest"

# Scenarios to benchmark
scenarios:
  - name: "baseline"
    description: "No MCP servers"
    mcp_config: {}

  - name: "with-mcp"
    description: "With MCP server enabled"
    mcp_config:
      mcpServers:
        example:
          command: "/path/to/mcp-server"
          args: []

# Task definition
task:
  # Path to prompt file containing the task description
  prompt_file: "prompts/task.md"

  # Directory containing the test workspace/repository
  workspace: "test-repo/"

  # Maximum time for each run in seconds
  timeout_seconds: 600

  # Reset strategy: git (reset via git), copy (restore backup), none (persist changes)
  reset_strategy: "git"

# Execution settings
execution:
  # Number of times to run each scenario
  runs_per_scenario: 3

  # Maximum parallel container executions
  parallelism: 2

  # Container runtime: auto, docker, or podman
  container_runtime: "auto"

# Output settings
output:
  # Directory for results
  directory: "results/"

  # Output formats to generate
  formats:
    - "json"
    - "markdown"
"#
    .to_string()
}

fn generate_boarder_config() -> String {
    r#"# mcp-coder-bench configuration for Boarder MCP benchmark
name: "Boarder MCP Efficiency Benchmark"

# =============================================================================
# Authentication (choose ONE method)
# =============================================================================
#
# Method 1: API Key (pay-per-use) - Recommended for benchmarks
#   Set the ANTHROPIC_API_KEY environment variable before running:
#     export ANTHROPIC_API_KEY=sk-ant-api03-...
#   No config changes needed - the API key is read from the environment.
#
# Method 2: Claude Max/Pro subscription (no extra API costs)
#   Uncomment the auth section below. Token obtained from (in order):
#     1. oauth_token in this config
#     2. CLAUDE_CODE_OAUTH_TOKEN environment variable
#     3. macOS Keychain (automatic after 'claude' CLI login)
#
# auth:
#   use_claude_subscription: true
#   # oauth_token: "your-token"  # Optional: overrides env var and Keychain
#
# Run 'mcp-coder-bench validate' to check authentication setup.
# =============================================================================

# Container configuration - build the MCP server from source
container:
  # Builder stage: compile boarder from the source directory
  builder:
    # Path to directory containing Dockerfile and source code
    context: "../boarder"
    # Optional: specific stage name if multi-stage Dockerfile
    # stage: "builder"

  # Artifacts to copy from builder to runtime container
  artifacts:
    - from: "/build/target/release/boarder"
      to: "/usr/local/bin/boarder"

# Scenarios to benchmark
scenarios:
  - name: "baseline"
    description: "No MCP servers - baseline measurement"
    mcp_config: {}

  - name: "with-boarder"
    description: "Boarder MCP enabled for project context"
    mcp_config:
      mcpServers:
        boarder:
          command: "/usr/local/bin/boarder"
          args: ["mcp"]

# Task definition
task:
  # Prompt file with refactoring task
  prompt_file: "prompts/refactor-extract-module.md"

  # Test workspace with code to refactor
  workspace: "test-repo/"

  # 10 minute timeout per run
  timeout_seconds: 600

  # Reset strategy: git (reset via git), copy (restore backup), none (persist changes)
  reset_strategy: "git"

# Execution settings
execution:
  runs_per_scenario: 5
  parallelism: 2
  container_runtime: "auto"

# Output settings
output:
  directory: "results/"
  formats:
    - "json"
    - "markdown"
"#
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_basic_config() {
        let config = generate_basic_config();

        // Should contain essential sections
        assert!(config.contains("name:"));
        assert!(config.contains("scenarios:"));
        assert!(config.contains("task:"));
        assert!(config.contains("execution:"));
        assert!(config.contains("output:"));

        // Should have baseline and with-mcp scenarios
        assert!(config.contains("- name: \"baseline\""));
        assert!(config.contains("- name: \"with-mcp\""));

        // Should have prompt_file and workspace
        assert!(config.contains("prompt_file:"));
        assert!(config.contains("workspace:"));
    }

    #[test]
    fn test_generate_boarder_config() {
        let config = generate_boarder_config();

        // Should have boarder-specific content
        assert!(config.contains("Boarder MCP"));
        assert!(config.contains("with-boarder"));
        assert!(config.contains("/usr/local/bin/boarder"));

        // Should have container builder section
        assert!(config.contains("container:"));
        assert!(config.contains("builder:"));
        assert!(config.contains("artifacts:"));
    }

    #[test]
    fn test_basic_config_is_valid_yaml() {
        let config = generate_basic_config();

        // Should parse as valid YAML
        let parsed: Result<serde_yaml::Value, _> = serde_yaml::from_str(&config);
        assert!(parsed.is_ok(), "Basic config should be valid YAML");

        let value = parsed.unwrap();
        assert!(value.get("name").is_some());
        assert!(value.get("scenarios").is_some());
        assert!(value.get("task").is_some());
    }

    #[test]
    fn test_boarder_config_has_mcp_servers() {
        let config = generate_boarder_config();

        // Should parse as valid YAML
        let parsed: serde_yaml::Value = serde_yaml::from_str(&config).unwrap();

        // Find with-boarder scenario and check it has mcpServers
        let scenarios = parsed.get("scenarios").unwrap().as_sequence().unwrap();
        let with_boarder = scenarios
            .iter()
            .find(|s| {
                s.get("name")
                    .and_then(|n| n.as_str())
                    .map(|n| n == "with-boarder")
                    .unwrap_or(false)
            })
            .expect("Should have with-boarder scenario");

        let mcp_config = with_boarder.get("mcp_config").unwrap();
        let mcp_servers = mcp_config.get("mcpServers").unwrap();
        assert!(mcp_servers.get("boarder").is_some());
    }

    #[test]
    fn test_execute_to_stdout() {
        // Test that execute works with no output file (prints to stdout)
        let args = super::super::InitArgs {
            output: None,
            with_boarder: false,
        };

        // This should not error
        let result = execute(args);
        assert!(result.is_ok());
    }

    #[test]
    fn test_execute_to_file() {
        use tempfile::TempDir;

        let temp_dir = TempDir::new().unwrap();
        let output_path = temp_dir.path().join("config.yaml");

        let args = super::super::InitArgs {
            output: Some(output_path.clone()),
            with_boarder: false,
        };

        let result = execute(args);
        assert!(result.is_ok());

        // File should exist and contain config
        assert!(output_path.exists());
        let content = std::fs::read_to_string(&output_path).unwrap();
        assert!(content.contains("name:"));
        assert!(content.contains("scenarios:"));
    }

    #[test]
    fn test_execute_with_boarder_flag() {
        use tempfile::TempDir;

        let temp_dir = TempDir::new().unwrap();
        let output_path = temp_dir.path().join("boarder-config.yaml");

        let args = super::super::InitArgs {
            output: Some(output_path.clone()),
            with_boarder: true,
        };

        let result = execute(args);
        assert!(result.is_ok());

        let content = std::fs::read_to_string(&output_path).unwrap();
        assert!(content.contains("Boarder MCP"));
        assert!(content.contains("with-boarder"));
    }
}
