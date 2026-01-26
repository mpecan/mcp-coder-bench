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

    // Apply MCP filtering if requested
    let metrics = if args.mcp_used_only {
        let filtered = filter_mcp_used(&metrics);
        println!(
            "{} Filtered to {} run(s) where MCP tools were used",
            style("Filter:").bold().yellow(),
            filtered.len()
        );
        filtered
    } else {
        metrics
    };

    // Optionally filter outliers
    let metrics = if args.exclude_outliers {
        filter_outliers(&metrics)
    } else {
        metrics
    };

    // Group by MCP usage if requested (creates sub-scenarios)
    let metrics = if args.group_by_mcp {
        group_by_mcp_usage(&metrics)
    } else {
        metrics
    };

    println!();

    // Show per-run breakdown if requested
    if args.show_runs {
        print_per_run_breakdown(&metrics);
        println!();
    }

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

/// Filter to only include runs where MCP tools were actually used
fn filter_mcp_used(metrics: &[RunMetrics]) -> Vec<RunMetrics> {
    metrics.iter().filter(|m| m.mcp_used).cloned().collect()
}

/// Group runs by MCP usage within each scenario
/// Creates sub-scenarios like "with-mcp (used MCP)" and "with-mcp (no MCP)"
fn group_by_mcp_usage(metrics: &[RunMetrics]) -> Vec<RunMetrics> {
    metrics
        .iter()
        .map(|m| {
            let mut new_m = m.clone();
            let suffix = if m.mcp_used {
                " (used MCP)"
            } else {
                " (no MCP)"
            };
            new_m.scenario = format!("{}{}", m.scenario, suffix);
            new_m
        })
        .collect()
}

/// Print per-run breakdown of results
fn print_per_run_breakdown(metrics: &[RunMetrics]) {
    use crate::progress::display::{format_cost, format_duration, format_tokens};

    println!("{}", style("Per-Run Breakdown:").bold().cyan());
    println!();
    println!(
        "{:20} {:>5} {:>12} {:>10} {:>10} {:>8} {:>12}",
        "Scenario", "Run", "Tokens", "Cost", "Time", "MCP", "MCP Tools"
    );
    println!("{}", "-".repeat(85));

    let mut current_scenario = String::new();
    for m in metrics {
        // Print scenario header if changed
        if m.scenario != current_scenario {
            if !current_scenario.is_empty() {
                println!();
            }
            current_scenario = m.scenario.clone();
        }

        let mcp_indicator = if m.mcp_used {
            style("Yes").green().to_string()
        } else {
            style("No").dim().to_string()
        };

        let mcp_tools = if m.mcp_used {
            m.mcp_tool_calls
                .iter()
                .map(|t| t.name.split("__").last().unwrap_or(&t.name))
                .collect::<Vec<_>>()
                .join(", ")
        } else {
            "-".to_string()
        };

        println!(
            "{:20} {:>5} {:>12} {:>10} {:>10} {:>8} {:>12}",
            m.scenario,
            m.run_number,
            format_tokens(m.tokens.total()),
            format_cost(m.cost_usd),
            format_duration(m.wall_time_seconds),
            mcp_indicator,
            if mcp_tools.len() > 12 {
                format!("{}...", &mcp_tools[..9])
            } else {
                mcp_tools
            }
        );
    }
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
        let mut metrics: Vec<RunMetrics> = serde_json::from_str(&content)
            .with_context(|| format!("Failed to parse {:?}", results_file))?;

        // Try to backfill missing wall times from raw run files
        backfill_wall_times(&mut metrics, results_dir).await;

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

/// Backfill wall_time_seconds from raw run files when it's 0
async fn backfill_wall_times(metrics: &mut [RunMetrics], results_dir: &Path) {
    use regex::Regex;

    // Regex to extract duration_ms from result event
    let duration_re = Regex::new(r#""duration_ms"\s*:\s*(\d+)"#).ok();

    for m in metrics.iter_mut() {
        // Only backfill if wall_time is 0 or very small (< 1 second)
        if m.wall_time_seconds >= 1.0 {
            continue;
        }

        // Try to find the raw run file
        let raw_file = results_dir
            .join(&m.scenario)
            .join(format!("run_{}.json", m.run_number));

        if !raw_file.exists() {
            continue;
        }

        // Read and parse the raw output for duration_ms
        if let Ok(content) = tokio::fs::read_to_string(&raw_file).await {
            if let Some(ref re) = duration_re {
                if let Some(cap) = re.captures(&content) {
                    if let Ok(duration_ms) = cap[1].parse::<u64>() {
                        let wall_time = duration_ms as f64 / 1000.0;
                        m.wall_time_seconds = wall_time;
                    }
                }
            }
        }
    }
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

    fn make_run_metrics_with_mcp(
        scenario: &str,
        run_number: u32,
        tokens: u64,
        mcp_used: bool,
    ) -> RunMetrics {
        use crate::metrics::ToolCall;

        let mcp_tool_calls = if mcp_used {
            vec![ToolCall {
                name: "mcp__test__tool".to_string(),
                count: 1,
            }]
        } else {
            Vec::new()
        };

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
            mcp_tool_calls,
            mcp_used,
            success: true,
            error: None,
        }
    }

    #[test]
    fn test_filter_mcp_used() {
        let metrics = vec![
            make_run_metrics_with_mcp("with-mcp", 1, 10000, true),
            make_run_metrics_with_mcp("with-mcp", 2, 11000, false), // Didn't use MCP
            make_run_metrics_with_mcp("with-mcp", 3, 9000, true),
            make_run_metrics_with_mcp("baseline", 1, 12000, false),
        ];

        let filtered = filter_mcp_used(&metrics);

        // Should only include runs where MCP was used
        assert_eq!(filtered.len(), 2);
        assert!(filtered.iter().all(|m| m.mcp_used));
    }

    #[test]
    fn test_filter_mcp_used_empty() {
        let metrics = vec![
            make_run_metrics_with_mcp("baseline", 1, 10000, false),
            make_run_metrics_with_mcp("baseline", 2, 11000, false),
        ];

        let filtered = filter_mcp_used(&metrics);

        // No MCP usage, empty result
        assert!(filtered.is_empty());
    }

    #[test]
    fn test_group_by_mcp_usage() {
        let metrics = vec![
            make_run_metrics_with_mcp("with-mcp", 1, 10000, true),
            make_run_metrics_with_mcp("with-mcp", 2, 11000, false),
            make_run_metrics_with_mcp("baseline", 1, 12000, false),
        ];

        let grouped = group_by_mcp_usage(&metrics);

        assert_eq!(grouped.len(), 3);
        assert_eq!(grouped[0].scenario, "with-mcp (used MCP)");
        assert_eq!(grouped[1].scenario, "with-mcp (no MCP)");
        assert_eq!(grouped[2].scenario, "baseline (no MCP)");
    }
}
