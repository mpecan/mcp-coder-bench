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

# Scenarios to benchmark
scenarios:
  - name: "baseline"
    description: "No MCP servers - baseline measurement"
    mcp_config: {}

  - name: "with-boarder"
    description: "Boarder MCP enabled for clipboard operations"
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
