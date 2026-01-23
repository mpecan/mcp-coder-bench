use anyhow::Result;
use clap::Parser;

use mcp_coder_bench::cli::{Cli, Commands};

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Run(args) => mcp_coder_bench::cli::run::execute(args).await,
        Commands::Analyze(args) => mcp_coder_bench::cli::analyze::execute(args).await,
        Commands::Compare(args) => mcp_coder_bench::cli::compare::execute(args).await,
        Commands::Init(args) => mcp_coder_bench::cli::init::execute(args),
    }
}
