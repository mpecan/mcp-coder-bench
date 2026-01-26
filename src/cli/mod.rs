//! CLI command definitions and implementations.

pub mod analyze;
pub mod compare;
pub mod init;
pub mod run;
pub mod validate;

use clap::{Parser, Subcommand};
use std::path::PathBuf;

/// Benchmark tool for LLM coding assistants with MCP server support
#[derive(Parser, Debug)]
#[command(name = "mcp-coder-bench")]
#[command(version, about, long_about = None)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// Execute benchmark scenarios
    Run(RunArgs),

    /// Analyze results from a benchmark run
    Analyze(AnalyzeArgs),

    /// Compare two benchmark result sets
    Compare(CompareArgs),

    /// Generate sample configuration file
    Init(InitArgs),

    /// Validate configuration without running benchmarks
    Validate(ValidateArgs),
}

/// Arguments for the `run` command
#[derive(Parser, Debug)]
pub struct RunArgs {
    /// Path to configuration file
    #[arg(short, long, default_value = "mcp-coder-bench.yaml")]
    pub config: PathBuf,

    /// Number of parallel containers to run (overrides config)
    #[arg(short = 'p', long)]
    pub parallelism: Option<usize>,

    /// Number of runs per scenario
    #[arg(short = 'n', long)]
    pub runs: Option<usize>,

    /// Run only a specific scenario by name
    #[arg(short, long)]
    pub scenario: Option<String>,

    /// Output directory for results
    #[arg(short, long)]
    pub output: Option<PathBuf>,

    /// Container runtime to use (auto, docker, podman)
    #[arg(long, default_value = "auto")]
    pub runtime: String,

    /// Validate configuration without running benchmarks (dry-run)
    #[arg(long)]
    pub dry_run: bool,

    /// Force rebuild of the container image
    #[arg(long)]
    pub rebuild_image: bool,
}

/// Arguments for the `analyze` command
#[derive(Parser, Debug)]
pub struct AnalyzeArgs {
    /// Path to results directory
    pub results_dir: PathBuf,

    /// Output format (json, csv, markdown, html, table)
    #[arg(short, long, default_value = "table")]
    pub format: String,

    /// Output file (stdout if not specified)
    #[arg(short, long)]
    pub output: Option<PathBuf>,

    /// Include statistical analysis (confidence intervals, outliers)
    #[arg(long)]
    pub stats: bool,

    /// Detect and exclude outliers from statistics
    #[arg(long)]
    pub exclude_outliers: bool,

    /// Include raw data appendix in reports
    #[arg(long)]
    pub include_raw: bool,

    /// Only include runs where MCP tools were actually used
    #[arg(long)]
    pub mcp_used_only: bool,

    /// Group scenarios by MCP usage (creates sub-scenarios like "with-mcp (MCP used)" and "with-mcp (no MCP)")
    #[arg(long)]
    pub group_by_mcp: bool,

    /// Show per-run breakdown instead of just aggregates
    #[arg(long)]
    pub show_runs: bool,
}

/// Arguments for the `compare` command
#[derive(Parser, Debug)]
pub struct CompareArgs {
    /// Paths to result directories (2 or more for multi-comparison)
    #[arg(required = true, num_args = 2..)]
    pub results: Vec<PathBuf>,

    /// Output format (json, csv, markdown, html, table)
    #[arg(short, long, default_value = "table")]
    pub format: String,

    /// Output file (stdout if not specified)
    #[arg(short, long)]
    pub output: Option<PathBuf>,

    /// Perform statistical significance testing
    #[arg(long)]
    pub significance: bool,

    /// Confidence level for statistical tests (default: 0.95)
    #[arg(long, default_value = "0.95")]
    pub confidence: f64,
}

/// Arguments for the `init` command
#[derive(Parser, Debug)]
pub struct InitArgs {
    /// Output file (stdout if not specified)
    #[arg(short, long)]
    pub output: Option<PathBuf>,

    /// Include example MCP configuration for Boarder
    #[arg(long)]
    pub with_boarder: bool,
}

/// Arguments for the `validate` command
#[derive(Parser, Debug)]
pub struct ValidateArgs {
    /// Path to configuration file
    #[arg(short, long, default_value = "mcp-coder-bench.yaml")]
    pub config: PathBuf,

    /// Container runtime to use (auto, docker, podman)
    #[arg(long, default_value = "auto")]
    pub runtime: String,

    /// Also check if the container image exists
    #[arg(long)]
    pub check_image: bool,
}
