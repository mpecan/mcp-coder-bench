# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

mcp-coder-bench is a Rust-based benchmarking tool for measuring MCP (Model Context Protocol) server effectiveness in LLM-assisted development. It runs Claude Code in containers with and without MCP servers, comparing token usage, cost, and task completion.

**Current Features:**
- Parallel container execution with Docker/Podman support
- Real-time streaming progress with live tool call tracking
- MCP tool detection from Claude Code's stream-json output
- Statistical analysis (confidence intervals, significance testing, effect sizes)
- Multiple output formats (JSON, CSV, Markdown, HTML, terminal tables)
- Workspace isolation with copy-based reset strategy
- Structured logging with tracing (file + console)

## Build and Test Commands

```bash
# Build
cargo build                    # Debug build
cargo build --release          # Release build

# Test
cargo test                     # Run all tests (62+ tests)
cargo test --lib               # Run library tests only (faster)
cargo test collector           # Run tests matching "collector"
cargo test metrics::statistics # Run statistics tests

# Lint and Format
cargo fmt                      # Format code
cargo clippy                   # Run linter

# Run CLI
cargo run -- --help
cargo run -- init              # Generate sample config
cargo run -- init --with-boarder  # Config with MCP example
cargo run -- validate          # Validate config and connectivity
cargo run -- run config.yaml   # Run benchmark
cargo run -- analyze results/ --format markdown --stats
cargo run -- compare results/v1 results/v2 --significance
```

## Architecture

```
src/
├── main.rs              # CLI entry point (signal handling, logging init)
├── lib.rs               # Library root with module exports
├── logging.rs           # Tracing setup (file + console logging)
├── errors.rs            # Custom error types with actionable suggestions
├── cli/                 # User interface layer (clap-based)
│   ├── run.rs           # Execute benchmarks (parallel, cancellation)
│   ├── analyze.rs       # Analyze results (--stats, --exclude-outliers)
│   ├── compare.rs       # Compare scenarios (--significance)
│   ├── validate.rs      # Dry-run validation
│   └── init.rs          # Generate sample configs
├── config/              # Configuration management
│   ├── schema.rs        # Type definitions (BenchmarkConfig, Scenario)
│   └── loader.rs        # YAML parsing & validation
├── container/           # Docker/Podman orchestration
│   ├── client.rs        # DockerClient trait (mockable)
│   ├── runtime.rs       # Runtime detection & connection
│   ├── executor.rs      # Container execution with streaming
│   ├── image.rs         # Dockerfile generation, CLI builds
│   └── retry.rs         # Retry logic with exponential backoff
├── metrics/             # Data collection & analysis
│   ├── types.rs         # Data structures (RunMetrics, StreamEvent, etc.)
│   ├── collector.rs     # Claude output parsing (nested tool_use extraction)
│   ├── aggregator.rs    # Statistical aggregation
│   ├── comparison.rs    # Scenario comparison
│   └── statistics.rs    # Statistical functions (t-test, Cohen's d)
├── progress/            # UI feedback
│   ├── display.rs       # Progress bar formatting
│   └── streaming.rs     # Real-time streaming stats tracker
├── prompt/              # Prompt template handling
│   └── template.rs      # Variable substitution ({{scenario_name}}, etc.)
├── report/              # Output generation
│   ├── json.rs          # JSON format
│   ├── csv.rs           # CSV format
│   ├── markdown.rs      # Markdown with ASCII charts
│   ├── html.rs          # HTML with inline SVG charts
│   ├── charts.rs        # ASCII chart generation
│   └── terminal.rs      # Terminal tables (tabled)
└── workspace/           # Workspace management
    └── reset.rs         # Reset strategies (git, copy, none)

tests/
├── integration.rs       # Mock-based integration tests
└── e2e.rs               # End-to-end CLI tests
```

## Key Patterns

**Error Handling**: Uses `anyhow::Result<T>` with `Context` trait. Custom `BenchError` types provide actionable suggestions.

**Async Runtime**: Tokio with `Semaphore` for parallelism control and `CancellationToken` for graceful shutdown.

**Container Abstraction**: `DockerClient` trait enables mocking. `BollardClient` wraps the bollard crate for Docker API.

**MCP Tool Detection**: Claude Code outputs tool_use events nested in assistant messages:
```json
{"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__boarder__cut_from_source",...}]}}
```
The collector extracts these from `message.content[]` arrays.

**Streaming Progress**: `StreamingTracker` processes log lines in real-time, tracking tool calls and MCP usage for live progress updates.

**Workspace Isolation**: `WorkspaceManager` with `copy` strategy creates isolated workspace copies per run, ensuring reproducibility.

**Configuration**: YAML-based with scenario definitions. Container builder can be specified for CLI-based builds (respects .dockerignore).

## Testing

Tests are inline using `#[cfg(test)]` blocks. Current count: 62+ tests.

Test coverage:
- **Collector**: 8 tests (stream-json parsing, nested tool_use, MCP detection)
- **Statistics**: 10 tests (CI, t-test, Cohen's d, outliers, percentiles)
- **Streaming**: 4 tests (tool tracking, MCP display, non-JSON handling)
- **Container**: Mock client tests, retry logic tests
- **Integration**: 8 tests (mock Docker client lifecycle)
- **E2E**: 6 tests (CLI commands, validation)

## Important Implementation Details

### Stream-JSON Parsing
Claude Code's `--output-format stream-json --verbose` outputs JSONL where tool calls are nested:
```
{"type":"assistant","message":{"content":[{"type":"tool_use","id":"...","name":"Read","input":{...}}]}}
```

The `StreamEvent` enum and `ContentBlock` type handle this structure. Both `collector.rs` and `streaming.rs` extract tool_use from nested content blocks.

### MCP Configuration
MCP config is mounted to `/home/claude/.mcp.json` in the container. The entrypoint script conditionally adds `--mcp-config` flag based on whether the config contains actual servers.

### Container Builder
When `container.builder` is set, uses CLI-based builds (`docker build` or `podman build`) which respect `.dockerignore`. Otherwise uses bollard's API with tar archive.

## Dependencies

- **CLI**: clap, indicatif, console, tabled
- **Container**: bollard (Docker API), tar
- **Async**: tokio, tokio-util, futures
- **Serialization**: serde, serde_json, serde_yaml
- **Logging**: tracing, tracing-subscriber, tracing-appender
- **Testing**: mockall, tempfile, tokio-test
