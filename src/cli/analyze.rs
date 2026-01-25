//! Implementation of the `analyze` command.

use anyhow::{Context, Result};
use console::style;
use std::path::Path;
use tracing::warn;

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
    use crate::metrics::statistics;
    use std::collections::HashMap;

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
                        Ok(content) => match serde_json::from_str::<RunMetrics>(&content) {
                            Ok(run_metrics) => metrics.push(run_metrics),
                            Err(e) => {
                                warn!(path = ?run_path, error = %e, "Failed to parse metrics file");
                            }
                        },
                        Err(e) => {
                            warn!(path = ?run_path, error = %e, "Failed to read metrics file");
                        }
                    }
                }
            }
        }
    }

    Ok(metrics)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::TokenMetrics;
    use tempfile::TempDir;

    fn make_run_metrics(scenario: &str, run_number: u32, tokens: u64) -> RunMetrics {
        RunMetrics {
            scenario: scenario.to_string(),
            run_number,
            tokens: TokenMetrics {
                input_tokens: tokens,
                output_tokens: 1000,
                cache_creation_tokens: 0,
                cache_read_tokens: 0,
            },
            cost_usd: tokens as f64 * 0.00001,
            wall_time_seconds: 60.0,
            tool_calls: Vec::new(),
            mcp_tool_calls: Vec::new(),
            mcp_used: false,
            success: true,
            error: None,
        }
    }

    #[tokio::test]
    async fn test_load_results_from_combined_json() {
        let temp_dir = TempDir::new().unwrap();

        // Create combined results.json
        let metrics = vec![
            make_run_metrics("baseline", 1, 10000),
            make_run_metrics("baseline", 2, 11000),
            make_run_metrics("with-mcp", 1, 8000),
        ];
        let json = serde_json::to_string(&metrics).unwrap();
        tokio::fs::write(temp_dir.path().join("results.json"), &json)
            .await
            .unwrap();

        let loaded = load_results(temp_dir.path()).await.unwrap();
        assert_eq!(loaded.len(), 3);
        assert_eq!(loaded[0].scenario, "baseline");
        assert_eq!(loaded[2].scenario, "with-mcp");
    }

    #[tokio::test]
    async fn test_load_results_from_scenario_dirs() {
        let temp_dir = TempDir::new().unwrap();

        // Create scenario directories with individual run files
        let baseline_dir = temp_dir.path().join("baseline");
        tokio::fs::create_dir(&baseline_dir).await.unwrap();

        let run1 = make_run_metrics("baseline", 1, 10000);
        let run2 = make_run_metrics("baseline", 2, 11000);
        tokio::fs::write(
            baseline_dir.join("run_1.json"),
            serde_json::to_string(&run1).unwrap(),
        )
        .await
        .unwrap();
        tokio::fs::write(
            baseline_dir.join("run_2.json"),
            serde_json::to_string(&run2).unwrap(),
        )
        .await
        .unwrap();

        let loaded = load_results(temp_dir.path()).await.unwrap();
        assert_eq!(loaded.len(), 2);
    }

    #[tokio::test]
    async fn test_load_results_empty_dir() {
        let temp_dir = TempDir::new().unwrap();

        let loaded = load_results(temp_dir.path()).await.unwrap();
        assert!(loaded.is_empty());
    }

    #[test]
    fn test_filter_outliers() {
        // Create metrics with one clear outlier
        let metrics = vec![
            make_run_metrics("test", 1, 10000),
            make_run_metrics("test", 2, 10500),
            make_run_metrics("test", 3, 10200),
            make_run_metrics("test", 4, 10300),
            make_run_metrics("test", 5, 50000), // Outlier
        ];

        let filtered = filter_outliers(&metrics);

        // Should have removed the outlier
        assert_eq!(filtered.len(), 4);
        assert!(!filtered.iter().any(|m| m.tokens.input_tokens == 50000));
    }

    #[test]
    fn test_filter_outliers_not_enough_data() {
        // With less than 4 data points, no outlier detection
        let metrics = vec![
            make_run_metrics("test", 1, 10000),
            make_run_metrics("test", 2, 50000), // Would be outlier with more data
            make_run_metrics("test", 3, 10500),
        ];

        let filtered = filter_outliers(&metrics);

        // Should keep all since not enough data
        assert_eq!(filtered.len(), 3);
    }

    #[test]
    fn test_filter_outliers_by_scenario() {
        // Outliers should be detected per-scenario
        let metrics = vec![
            make_run_metrics("baseline", 1, 10000),
            make_run_metrics("baseline", 2, 10500),
            make_run_metrics("baseline", 3, 10200),
            make_run_metrics("baseline", 4, 10300),
            make_run_metrics("baseline", 5, 50000), // Outlier in baseline
            make_run_metrics("with-mcp", 1, 8000),
            make_run_metrics("with-mcp", 2, 8500),
            make_run_metrics("with-mcp", 3, 8200),
            make_run_metrics("with-mcp", 4, 8300),
            make_run_metrics("with-mcp", 5, 40000), // Outlier in with-mcp
        ];

        let filtered = filter_outliers(&metrics);

        // Should have removed both outliers (one from each scenario)
        assert_eq!(filtered.len(), 8);

        let baseline_count = filtered.iter().filter(|m| m.scenario == "baseline").count();
        let with_mcp_count = filtered.iter().filter(|m| m.scenario == "with-mcp").count();
        assert_eq!(baseline_count, 4);
        assert_eq!(with_mcp_count, 4);
    }

    #[test]
    fn test_filter_outliers_empty() {
        let metrics: Vec<RunMetrics> = Vec::new();
        let filtered = filter_outliers(&metrics);
        assert!(filtered.is_empty());
    }

    #[tokio::test]
    async fn test_load_results_ignores_invalid_json() {
        let temp_dir = TempDir::new().unwrap();

        let scenario_dir = temp_dir.path().join("test");
        tokio::fs::create_dir(&scenario_dir).await.unwrap();

        // Write valid run
        let valid = make_run_metrics("test", 1, 10000);
        tokio::fs::write(
            scenario_dir.join("run_1.json"),
            serde_json::to_string(&valid).unwrap(),
        )
        .await
        .unwrap();

        // Write invalid JSON
        tokio::fs::write(scenario_dir.join("run_2.json"), "not valid json")
            .await
            .unwrap();

        let loaded = load_results(temp_dir.path()).await.unwrap();

        // Should only load the valid one
        assert_eq!(loaded.len(), 1);
    }
}
