# mcp-coder-bench

Benchmark tool for measuring MCP server effectiveness in LLM-assisted development.

## Features

- **Parallel Execution**: Run multiple benchmark containers simultaneously
- **Multi-Runtime Support**: Works with Docker and Podman
- **Flexible Configuration**: YAML-based configuration for scenarios
- **Multiple Output Formats**: JSON, CSV, Markdown, and terminal tables
- **Statistical Analysis**: Averages, standard deviations, and comparisons

## Installation

```bash
cargo install --path .
```

Or build from source:

```bash
cargo build --release
```

## Quick Start

### 1. Initialize Configuration

```bash
mcp-coder-bench init > mcp-coder-bench.yaml
```

For a Boarder MCP benchmark configuration:

```bash
mcp-coder-bench init --with-boarder > mcp-coder-bench.yaml
```

### 2. Run Benchmarks

```bash
# Run with default configuration
mcp-coder-bench run

# Run with custom settings
mcp-coder-bench run -p 4 -n 5  # 4 parallel containers, 5 runs each

# Run a single scenario
mcp-coder-bench run --scenario baseline
```

### 3. Analyze Results

```bash
# Analyze results in terminal
mcp-coder-bench analyze results/20260123/

# Export as JSON
mcp-coder-bench analyze results/20260123/ --format json -o report.json

# Export as Markdown
mcp-coder-bench analyze results/20260123/ --format markdown -o report.md
```

### 4. Compare Scenarios

```bash
mcp-coder-bench compare results/baseline results/with-mcp
```

## Configuration

Example configuration file:

```yaml
name: "MCP Benchmark"

scenarios:
  - name: "baseline"
    description: "No MCP servers"
    mcp_config: {}

  - name: "with-mcp"
    description: "With MCP server enabled"
    mcp_config:
      mcpServers:
        boarder:
          command: "/usr/local/bin/boarder"
          args: ["mcp"]

task:
  prompt_file: "prompts/task.md"
  workspace: "test-repo/"
  timeout_seconds: 600

execution:
  runs_per_scenario: 3
  parallelism: 2
  container_runtime: "auto"

output:
  directory: "results/"
  formats: ["json", "markdown"]
```

## Commands

### `run`

Execute benchmark scenarios.

```
mcp-coder-bench run [OPTIONS]

Options:
  -c, --config <FILE>       Configuration file [default: mcp-coder-bench.yaml]
  -p, --parallelism <N>     Number of parallel containers [default: 1]
  -n, --runs <N>            Number of runs per scenario
  -s, --scenario <NAME>     Run only a specific scenario
  -o, --output <DIR>        Output directory for results
      --runtime <RUNTIME>   Container runtime (auto, docker, podman) [default: auto]
  -v, --verbose             Verbose output
```

### `analyze`

Analyze results from a benchmark run.

```
mcp-coder-bench analyze <RESULTS_DIR> [OPTIONS]

Options:
  -f, --format <FORMAT>     Output format (json, csv, markdown, table) [default: table]
  -o, --output <FILE>       Output file (stdout if not specified)
```

### `compare`

Compare two benchmark result sets.

```
mcp-coder-bench compare <BASELINE> <COMPARISON> [OPTIONS]

Options:
  -f, --format <FORMAT>     Output format (json, csv, markdown, table) [default: table]
  -o, --output <FILE>       Output file (stdout if not specified)
```

### `init`

Generate a sample configuration file.

```
mcp-coder-bench init [OPTIONS]

Options:
  -o, --output <FILE>       Output file (stdout if not specified)
      --with-boarder        Include example Boarder MCP configuration
```

## Requirements

- Docker or Podman
- Rust 1.75+ (for building)
- ANTHROPIC_API_KEY environment variable

## License

MIT License - see [LICENSE](LICENSE) for details.
