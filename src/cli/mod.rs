//! CLI command definitions and implementations.

pub mod analyze;
pub mod compare;
pub mod init;
pub mod run;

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
}

/// Arguments for the `run` command
#[derive(Parser, Debug)]
pub struct RunArgs {
    /// Path to configuration file
    #[arg(short, long, default_value = "mcp-coder-bench.yaml")]
    pub config: PathBuf,

    /// Number of parallel containers to run
    #[arg(short = 'p', long, default_value = "1")]
    pub parallelism: usize,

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

    /// Verbose output
    #[arg(short, long)]
    pub verbose: bool,
}

/// Arguments for the `analyze` command
#[derive(Parser, Debug)]
pub struct AnalyzeArgs {
    /// Path to results directory
    pub results_dir: PathBuf,

    /// Output format (json, csv, markdown, table)
    #[arg(short, long, default_value = "table")]
    pub format: String,

    /// Output file (stdout if not specified)
    #[arg(short, long)]
    pub output: Option<PathBuf>,
}

/// Arguments for the `compare` command
#[derive(Parser, Debug)]
pub struct CompareArgs {
    /// Path to baseline results directory
    pub baseline: PathBuf,

    /// Path to comparison results directory
    pub comparison: PathBuf,

    /// Output format (json, csv, markdown, table)
    #[arg(short, long, default_value = "table")]
    pub format: String,

    /// Output file (stdout if not specified)
    #[arg(short, long)]
    pub output: Option<PathBuf>,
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
