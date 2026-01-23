//! Implementation of the `analyze` command.

use anyhow::{Context, Result};
use console::style;
use std::path::Path;

use crate::metrics::{Aggregator, RunMetrics};
use crate::report;
use crate::report::markdown::MarkdownOptions;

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

    // Optionally filter outliers
    let metrics = if args.exclude_outliers {
        filter_outliers(&metrics)
    } else {
        metrics
    };

    println!();

    // Aggregate metrics with statistical analysis if requested
    let summaries = if args.stats {
        Aggregator::aggregate_with_options(&metrics, true, 0.95)
    } else {
        Aggregator::aggregate(&metrics)
    };

    // Build markdown options
    let md_options = MarkdownOptions {
        include_stats: args.stats,
        include_charts: args.format == "markdown" || args.format == "html",
        include_raw: args.include_raw,
    };

    // Output in requested format
    let output = match args.format.as_str() {
        "json" => report::json::format_summaries(&summaries)?,
        "csv" => report::csv::format_summaries(&summaries)?,
        "markdown" => report::markdown::format_summaries_with_options(&summaries, &md_options)?,
        "html" => report::html::format_summaries(&summaries)?,
        _ => report::terminal::format_summaries(&summaries)?,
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

/// Filter outliers from metrics using IQR method
fn filter_outliers(metrics: &[RunMetrics]) -> Vec<RunMetrics> {
    use std::collections::HashMap;
    use crate::metrics::statistics;

    // Group by scenario
    let mut by_scenario: HashMap<String, Vec<&RunMetrics>> = HashMap::new();
    for m in metrics {
        by_scenario.entry(m.scenario.clone()).or_default().push(m);
    }

    let mut filtered = Vec::new();

    for (scenario, runs) in by_scenario {
        if runs.len() < 4 {
            // Not enough data for outlier detection
            filtered.extend(runs.into_iter().cloned());
            continue;
        }

        // Get token values for outlier detection
        let token_values: Vec<f64> = runs.iter().map(|r| r.tokens.total() as f64).collect();
        let outliers = statistics::detect_outliers_iqr(&token_values);

        // Include non-outliers
        let kept_count = runs.len() - outliers.outlier_indices.len();
        for (i, run) in runs.into_iter().enumerate() {
            if !outliers.outlier_indices.contains(&i) {
                filtered.push(run.clone());
            }
        }

        if !outliers.outlier_indices.is_empty() {
            println!(
                "{} Excluded {} outlier(s) from scenario '{}' ({} runs remaining)",
                style("Outliers:").bold().yellow(),
                outliers.outlier_indices.len(),
                scenario,
                kept_count
            );
        }
    }

    filtered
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
                    match tokio::fs::read_to_string(&run_path).await {
                        Ok(content) => {
                            match serde_json::from_str::<RunMetrics>(&content) {
                                Ok(run_metrics) => metrics.push(run_metrics),
                                Err(e) => {
                                    eprintln!(
                                        "{} Failed to parse {:?}: {}",
                                        console::style("Warning:").yellow(),
                                        run_path,
                                        e
                                    );
                                }
                            }
                        }
                        Err(e) => {
                            eprintln!(
                                "{} Failed to read {:?}: {}",
                                console::style("Warning:").yellow(),
                                run_path,
                                e
                            );
                        }
                    }
                }
            }
        }
    }

    Ok(metrics)
}
