# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

mcp-coder-bench is a Rust-based benchmarking tool for measuring MCP (Model Context Protocol) server effectiveness in LLM-assisted development. It supports parallel container execution with Docker/Podman, YAML configuration, and multi-format output (JSON, CSV, Markdown, HTML, terminal tables).

**Status**: Phase 3 complete (analysis & reporting). The tool now includes:
- Full statistical analysis (confidence intervals, significance testing, effect sizes)
- Enhanced metrics collection with tool call parsing
- Professional report generation (Markdown with charts, HTML with SVG visualizations)
- Multi-scenario comparison support
- Outlier detection and filtering

## Build and Test Commands

```bash
# Build
cargo build                    # Debug build
cargo build --release          # Release build

# Test
cargo test                     # Run all tests (41 tests)
cargo test --lib               # Run library tests only (faster)
cargo test config              # Run tests matching "config"
cargo test metrics::statistics # Run statistics tests

# Lint and Format
cargo fmt                      # Format code
cargo clippy                   # Run linter

# Run CLI
cargo run -- --help
cargo run -- init              # Generate sample config
cargo run -- run config.yaml   # Run benchmark
cargo run -- analyze results/ --format markdown --stats
cargo run -- compare results/v1 results/v2 --significance
```

## Architecture

```
src/
├── main.rs              # CLI entry point (with Ctrl+C signal handling)
├── lib.rs               # Library root with module exports
├── cli/                 # User interface layer (clap-based)
│   ├── run.rs           # Execute benchmarks (with cancellation support)
│   ├── analyze.rs       # Analyze results (--stats, --exclude-outliers, --include-raw)
│   ├── compare.rs       # Compare scenarios (multi-directory, --significance)
│   └── init.rs          # Generate sample configs
├── config/              # Configuration management
│   ├── schema.rs        # Type definitions (BenchmarkConfig, Scenario, McpConfig)
│   └── loader.rs        # YAML parsing & validation
├── container/           # Docker/Podman orchestration
│   ├── runtime.rs       # Runtime detection & connection
│   ├── executor.rs      # Container execution with metrics capture
│   └── image.rs         # Image building (auto-builds if missing)
├── metrics/             # Data collection & analysis
│   ├── types.rs         # Data structures (RunMetrics, ScenarioSummary, etc.)
│   ├── collector.rs     # Claude output parsing (JSON with text fallback, tool calls)
│   ├── aggregator.rs    # Statistical aggregation (CI, outliers, distributions)
│   ├── comparison.rs    # Scenario comparison (significance testing, multi-compare)
│   └── statistics.rs    # Statistical functions (t-test, Cohen's d, percentiles)
├── progress/            # UI feedback (progress bars via indicatif)
├── prompt/              # Prompt template handling
│   └── template.rs      # Variable substitution ({{scenario_name}}, etc.)
├── report/              # Output generation
│   ├── json.rs          # JSON format
│   ├── csv.rs           # CSV format
│   ├── markdown.rs      # Markdown with charts and stats sections
│   ├── html.rs          # HTML with inline SVG charts
│   ├── charts.rs        # ASCII chart generation
│   └── terminal.rs      # Terminal tables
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

**Metrics Parsing**: Two-pass strategy - JSON parsing first, regex text parsing fallback. Tool calls are parsed from both formats.

**Statistical Analysis**: Confidence intervals use t-distribution for small samples. Welch's t-test for unequal variances. Cohen's d for effect sizes. IQR method for outlier detection.

**Configuration**: YAML-based with two-tier schema (`BenchmarkConfig` contains `Scenario`s). See `examples/` for sample configs.

**Signal Handling**: Uses `tokio_util::sync::CancellationToken` for graceful Ctrl+C handling. Active containers are tracked and cleaned up on cancellation.

**Workspace Reset**: `WorkspaceManager` supports three strategies: `git` (checkout + clean), `copy` (restore from backup), `none` (persist state).

**Prompt Templates**: `PromptTemplate` supports `{{variable}}` substitution with built-in variables: `scenario_name`, `run_number`, `workspace`.

## Phase 3 Features

### Statistical Analysis
- Confidence intervals for token usage and cost
- Welch's t-test for significance testing between scenarios
- Cohen's d effect size calculation with labels (negligible/small/medium/large)
- IQR-based outlier detection and filtering
- Distribution histograms with percentiles

### Enhanced Reports
- Executive summaries with best performers
- ASCII charts embedded in Markdown
- SVG charts in HTML reports
- Statistical significance tables
- Tool usage breakdown
- Raw data appendix (opt-in)

### CLI Enhancements
```bash
# Analyze with statistics
cargo run -- analyze results/ --stats --format markdown

# Exclude outliers from analysis
cargo run -- analyze results/ --exclude-outliers

# Compare with significance testing
cargo run -- compare baseline/ comparison/ --significance --confidence 0.95

# Multi-scenario comparison (3+ directories)
cargo run -- compare results/v1 results/v2 results/v3 --format html
```

## Dependencies

- **CLI**: clap, indicatif, console, tabled
- **Container**: bollard (Docker API), tar (build context)
- **Async**: tokio, tokio-util (CancellationToken), futures
- **Serialization**: serde, serde_json, serde_yaml
- **Utilities**: anyhow, chrono, regex, uuid

## Testing

Tests are inline in modules using `#[cfg(test)]` blocks. Run `cargo test` before committing - all tests must pass.

Test coverage includes:
- Statistics: 10 tests (CI, t-test, Cohen's d, outliers, percentile, histogram)
- Collector: 5 tests (JSON/text parsing, tool calls, cost estimation)
- Comparison: 4 tests (improvement, regression, significance, multi-compare)
- Charts: 4 tests (ASCII bar, histogram, comparison)
- HTML: 2 tests (SVG generation, structure)

## Current Warnings

`src/container/executor.rs` has a warning for `image_builder` field being stored but not directly read (it's used during construction). This is expected behavior.

## Sample Content Setup

Extract the test repository before running benchmarks:

```bash
tar -xzf test-repo.tar.gz
```

This creates a `test-repo/` directory with a sample Rust project that has its own git history for workspace reset testing.
