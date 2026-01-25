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
