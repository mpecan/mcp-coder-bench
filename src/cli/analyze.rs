//! Implementation of the `analyze` command.

use anyhow::{Context, Result};
use console::style;
use std::path::Path;

use crate::metrics::{Aggregator, RunMetrics};
use crate::report;

use super::AnalyzeArgs;

/// Execute the analyze command
pub async fn execute(args: AnalyzeArgs) -> Result<()> {
    // Load results
    let metrics = load_results(&args.results_dir).await?;

    if metrics.is_empty() {
        anyhow::bail!("No results found in {:?}", args.results_dir);
    }

    println!(
        "{} Loaded {} run(s) from {:?}",
        style("Analyze:").bold().cyan(),
        metrics.len(),
        args.results_dir
    );
    println!();

    // Aggregate metrics
    let summaries = Aggregator::aggregate(&metrics);

    // Output in requested format
    let output = match args.format.as_str() {
        "json" => report::json::format_summaries(&summaries)?,
        "csv" => report::csv::format_summaries(&summaries)?,
        "markdown" => report::markdown::format_summaries(&summaries)?,
        "table" | _ => report::terminal::format_summaries(&summaries)?,
    };

    // Write output
    if let Some(output_path) = &args.output {
        tokio::fs::write(output_path, &output).await?;
        println!(
            "{} {:?}",
            style("Results written to:").bold().green(),
            output_path
        );
    } else {
        println!("{}", output);
    }

    Ok(())
}

/// Load results from a directory
async fn load_results(results_dir: &Path) -> Result<Vec<RunMetrics>> {
    let results_file = results_dir.join("results.json");

    if results_file.exists() {
        // Load from combined results file
        let content = tokio::fs::read_to_string(&results_file)
            .await
            .with_context(|| format!("Failed to read {:?}", results_file))?;
        let metrics: Vec<RunMetrics> = serde_json::from_str(&content)
            .with_context(|| format!("Failed to parse {:?}", results_file))?;
        return Ok(metrics);
    }

    // Otherwise, scan for individual run files
    let mut metrics = Vec::new();
    let mut entries = tokio::fs::read_dir(results_dir).await?;

    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        if path.is_dir() {
            // Scan scenario directory
            let mut scenario_entries = tokio::fs::read_dir(&path).await?;
            while let Some(run_entry) = scenario_entries.next_entry().await? {
                let run_path = run_entry.path();
                if run_path.extension().is_some_and(|ext| ext == "json") {
                    if let Ok(content) = tokio::fs::read_to_string(&run_path).await {
                        if let Ok(run_metrics) = serde_json::from_str::<RunMetrics>(&content) {
                            metrics.push(run_metrics);
                        }
                    }
                }
            }
        }
    }

    Ok(metrics)
}
