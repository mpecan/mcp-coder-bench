use anyhow::Result;
use clap::Parser;
use tokio_util::sync::CancellationToken;

use mcp_coder_bench::cli::{Cli, Commands};

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    // Set up cancellation token for graceful shutdown
    let cancel_token = CancellationToken::new();

    // Clone token for the signal handler
    let cancel_for_signal = cancel_token.clone();

    // Spawn Ctrl+C signal handler
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            eprintln!("\nReceived Ctrl+C, shutting down gracefully...");
            cancel_for_signal.cancel();
        }
    });

    match cli.command {
        Commands::Run(args) => {
            // Handle --dry-run as alias for validate
            if args.dry_run {
                let validate_args = mcp_coder_bench::cli::ValidateArgs {
                    config: args.config,
                    runtime: args.runtime,
                    check_image: false,
                    verbose: args.verbose,
                };
                mcp_coder_bench::cli::validate::execute(validate_args).await
            } else {
                mcp_coder_bench::cli::run::execute(args, cancel_token).await
            }
        }
        Commands::Analyze(args) => mcp_coder_bench::cli::analyze::execute(args).await,
        Commands::Compare(args) => mcp_coder_bench::cli::compare::execute(args).await,
        Commands::Init(args) => mcp_coder_bench::cli::init::execute(args),
        Commands::Validate(args) => mcp_coder_bench::cli::validate::execute(args).await,
    }
}
