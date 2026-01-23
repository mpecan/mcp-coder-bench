//! Implementation of the `compare` command.

use anyhow::{Context, Result};
use console::style;
use std::path::Path;

use crate::metrics::{Aggregator, Comparison, RunMetrics};
use crate::report;

use super::CompareArgs;

/// Execute the compare command
pub async fn execute(args: CompareArgs) -> Result<()> {
    // Load baseline results
    let baseline_metrics = load_results(&args.baseline).await?;
    if baseline_metrics.is_empty() {
        anyhow::bail!("No results found in baseline directory {:?}", args.baseline);
    }

    // Load comparison results
    let comparison_metrics = load_results(&args.comparison).await?;
    if comparison_metrics.is_empty() {
        anyhow::bail!(
            "No results found in comparison directory {:?}",
            args.comparison
        );
    }

    println!(
        "{} Comparing {} baseline run(s) vs {} comparison run(s)",
        style("Compare:").bold().cyan(),
        baseline_metrics.len(),
        comparison_metrics.len()
    );
    println!();

    // Aggregate both sets
    let baseline_summaries = Aggregator::aggregate(&baseline_metrics);
    let comparison_summaries = Aggregator::aggregate(&comparison_metrics);

    // Generate comparison
    let comparison = Comparison::new(&baseline_summaries, &comparison_summaries);

    // Output in requested format
    let output = match args.format.as_str() {
        "json" => report::json::format_comparison(&comparison)?,
        "csv" => report::csv::format_comparison(&comparison)?,
        "markdown" => report::markdown::format_comparison(&comparison)?,
        "table" | _ => report::terminal::format_comparison(&comparison)?,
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
        let content = tokio::fs::read_to_string(&results_file)
            .await
            .with_context(|| format!("Failed to read {:?}", results_file))?;
        let metrics: Vec<RunMetrics> = serde_json::from_str(&content)
            .with_context(|| format!("Failed to parse {:?}", results_file))?;
        return Ok(metrics);
    }

    // Scan for individual run files
    let mut metrics = Vec::new();
    let mut entries = tokio::fs::read_dir(results_dir).await?;

    while let Some(entry) = entries.next_entry().await? {
        let path = entry.path();
        if path.is_dir() {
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
