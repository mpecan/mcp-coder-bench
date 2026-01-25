//! Logging configuration for mcp-coder-bench.
//!
//! Logs are written to a file in the results directory for debugging.
//! Console shows only warnings and errors to keep the UI clean.

use std::path::Path;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::{
    fmt,
    layer::SubscriberExt,
    util::SubscriberInitExt,
    EnvFilter,
    Layer,
};

/// Initialize logging with file output.
///
/// Returns a guard that must be kept alive for the duration of the program
/// to ensure all logs are flushed to the file.
pub fn init(log_dir: &Path) -> anyhow::Result<WorkerGuard> {
    // Create log directory if it doesn't exist
    std::fs::create_dir_all(log_dir)?;

    // Create file appender (daily rotation)
    let file_appender = tracing_appender::rolling::daily(log_dir, "mcp-coder-bench.log");
    let (file_writer, guard) = tracing_appender::non_blocking(file_appender);

    // File layer - always DEBUG level for comprehensive logging
    let file_layer = fmt::layer()
        .with_writer(file_writer)
        .with_ansi(false)
        .with_target(true)
        .with_thread_ids(true)
        .with_file(true)
        .with_line_number(true);

    // Console layer - always minimal output (warn and above only)
    // All debug/info logs go to the file for post-run inspection
    let console_filter = EnvFilter::new("mcp_coder_bench=warn");

    let console_layer = fmt::layer()
        .with_writer(std::io::stderr)
        .with_target(false)
        .with_thread_ids(false)
        .with_file(false)
        .with_line_number(false)
        .compact()
        .with_filter(console_filter);

    // File filter - always debug level
    let file_filter = EnvFilter::new("mcp_coder_bench=debug,bollard=warn");

    tracing_subscriber::registry()
        .with(file_layer.with_filter(file_filter))
        .with(console_layer)
        .init();

    Ok(guard)
}

/// Initialize minimal logging for commands that don't need file logging (like --help)
pub fn init_minimal() {
    let filter = EnvFilter::new("mcp_coder_bench=warn");
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .compact()
        .init();
}
