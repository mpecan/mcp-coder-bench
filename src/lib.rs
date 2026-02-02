//! # mcp-coder-bench
//!
//! A benchmark tool for measuring MCP server effectiveness in LLM-assisted development.
//!
//! ## Features
//!
//! - Run benchmarks with configurable scenarios (with/without MCP servers)
//! - Parallel execution using Docker or Podman containers
//! - Parse Claude Code output for token usage and cost metrics
//! - Generate comparison reports in multiple formats
//!
//! ## Quick Start
//!
//! ```bash
//! # Initialize a sample configuration
//! mcp-coder-bench init > mcp-coder-bench.yaml
//!
//! # Run benchmarks
//! mcp-coder-bench run --config mcp-coder-bench.yaml
//!
//! # Analyze results
//! mcp-coder-bench analyze results/
//!
//! # Compare two scenarios
//! mcp-coder-bench compare results/baseline results/with-mcp
//! ```

pub mod auth;
pub mod cli;
pub mod config;
pub mod container;
pub mod errors;
pub mod logging;
pub mod metrics;
pub mod progress;
pub mod prompt;
pub mod report;
pub mod workspace;

pub use config::BenchmarkConfig;
pub use errors::{BenchError, is_transient_error};
pub use metrics::{RunMetrics, ScenarioSummary, TokenMetrics};
