use anyhow::Result;
use clap::Parser;
use std::path::PathBuf;
use tokio_util::sync::CancellationToken;
use tracing::info;

use mcp_coder_bench::cli::{Cli, Commands};

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    // Determine log directory based on command
    let log_dir = match &cli.command {
        Commands::Run(args) => Some(
            args.output
                .clone()
                .unwrap_or_else(|| PathBuf::from("results")),
        ),
        _ => None,
    };

    // Initialize logging
    let _log_guard = if let Some(dir) = log_dir {
        // Full logging with file output for run command
        Some(mcp_coder_bench::logging::init(&dir)?)
    } else {
        // Minimal console-only logging for other commands
        mcp_coder_bench::logging::init_minimal();
        None
    };

    info!("Starting mcp-coder-bench");

    // Set up cancellation token for graceful shutdown
    let cancel_token = CancellationToken::new();

    // Clone token for the signal handler
    let cancel_for_signal = cancel_token.clone();

    // Spawn Ctrl+C signal handler
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            tracing::warn!("Received Ctrl+C, shutting down gracefully...");
            cancel_for_signal.cancel();
        }
    });

    let result = match cli.command {
        Commands::Run(args) => {
            // Handle --dry-run as alias for validate
            if args.dry_run {
                let validate_args = mcp_coder_bench::cli::ValidateArgs {
                    config: args.config,
                    runtime: args.runtime,
                    check_image: false,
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
    };

    if let Err(ref e) = result {
        tracing::error!("Command failed: {:?}", e);
    }

    result
}
