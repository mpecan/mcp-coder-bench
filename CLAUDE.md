# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

mcp-coder-bench is a Rust-based benchmarking tool for measuring MCP (Model Context Protocol) server effectiveness in LLM-assisted development. It supports parallel container execution with Docker/Podman, YAML configuration, and multi-format output (JSON, CSV, Markdown, terminal tables).

**Status**: Phase 2 complete (benchmark execution). The tool can now build container images, execute benchmarks with signal handling, reset workspaces between runs, and use prompt templates.

## Build and Test Commands

```bash
# Build
cargo build                    # Debug build
cargo build --release          # Release build

# Test
cargo test                     # Run all tests (21 tests)
cargo test --lib               # Run library tests only (faster)
cargo test config              # Run tests matching "config"
cargo test metrics::collector  # Run specific module tests

# Lint and Format
cargo fmt                      # Format code
cargo clippy                   # Run linter

# Run CLI
cargo run -- --help
cargo run -- init              # Generate sample config
cargo run -- run config.yaml   # Run benchmark
```

## Architecture

```
src/
├── main.rs              # CLI entry point (with Ctrl+C signal handling)
├── lib.rs               # Library root with module exports
├── cli/                 # User interface layer (clap-based)
│   ├── run.rs           # Execute benchmarks (with cancellation support)
│   ├── analyze.rs       # Analyze results
│   ├── compare.rs       # Compare scenarios
│   └── init.rs          # Generate sample configs
├── config/              # Configuration management
│   ├── schema.rs        # Type definitions (BenchmarkConfig, Scenario, McpConfig)
│   └── loader.rs        # YAML parsing & validation
├── container/           # Docker/Podman orchestration
│   ├── runtime.rs       # Runtime detection & connection
│   ├── executor.rs      # Container execution with metrics capture
│   └── image.rs         # Image building (auto-builds if missing)
├── metrics/             # Data collection & analysis
│   ├── types.rs         # Data structures (RunMetrics, TokenMetrics)
│   ├── collector.rs     # Claude output parsing (JSON with text fallback)
│   └── aggregator.rs    # Statistical analysis
├── progress/            # UI feedback (progress bars via indicatif)
├── prompt/              # Prompt template handling
│   └── template.rs      # Variable substitution ({{scenario_name}}, etc.)
├── report/              # Output generation (JSON, CSV, Markdown, terminal)
└── workspace/           # Workspace management
    └── reset.rs         # Reset strategies (git, copy, none)

prompts/                 # Sample prompt templates
test-repo.tar.gz         # Sample Rust project for benchmarking (extract before use)
examples/                # Sample YAML configurations
```

## Key Patterns

**Error Handling**: Uses `anyhow::Result<T>` with the `Context` trait for adding context to errors. All async functions return `Result<T>`.

**Async Runtime**: Uses tokio with `tokio::sync::Semaphore` for parallelism control. Avoid blocking calls in async functions.

**Container Abstraction**: `ContainerRuntime` enum abstracts Docker/Podman. Uses `bollard` crate for both via Docker API.

**Metrics Parsing**: Two-pass strategy - JSON parsing first, regex text parsing fallback. See `metrics/collector.rs`.

**Configuration**: YAML-based with two-tier schema (`BenchmarkConfig` contains `Scenario`s). See `examples/` for sample configs.

**Signal Handling**: Uses `tokio_util::sync::CancellationToken` for graceful Ctrl+C handling. Active containers are tracked and cleaned up on cancellation.

**Workspace Reset**: `WorkspaceManager` supports three strategies: `git` (checkout + clean), `copy` (restore from backup), `none` (persist state).

**Prompt Templates**: `PromptTemplate` supports `{{variable}}` substitution with built-in variables: `scenario_name`, `run_number`, `workspace`.

## Dependencies

- **CLI**: clap, indicatif, console, tabled
- **Container**: bollard (Docker API), tar (build context)
- **Async**: tokio, tokio-util (CancellationToken), futures
- **Serialization**: serde, serde_json, serde_yaml
- **Utilities**: anyhow, chrono, regex, uuid

## Testing

Tests are inline in modules using `#[cfg(test)]` blocks. Run `cargo test` before committing - all tests must pass.

## Current Warnings

`src/container/executor.rs` has a warning for `image_builder` field being stored but not directly read (it's used during construction). This is expected behavior.

## Sample Content Setup

Extract the test repository before running benchmarks:

```bash
tar -xzf test-repo.tar.gz
```

This creates a `test-repo/` directory with a sample Rust project that has its own git history for workspace reset testing.
