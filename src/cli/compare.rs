//! Implementation of the `compare` command.

use anyhow::{Context, Result};
use console::style;
use std::path::Path;

use crate::metrics::comparison::MultiComparison;
use crate::metrics::{Aggregator, Comparison, RunMetrics};
use crate::report;
use crate::report::markdown::MarkdownOptions;

use super::CompareArgs;

/// Execute the compare command
pub async fn execute(args: CompareArgs) -> Result<()> {
    // Validate confidence level
    if args.significance && (args.confidence <= 0.0 || args.confidence >= 1.0) {
        anyhow::bail!(
            "Confidence level must be between 0 and 1 (exclusive), got {}",
            args.confidence
        );
    }

    // Load results from all directories
    let mut all_metrics: Vec<(String, Vec<RunMetrics>)> = Vec::new();

    for path in &args.results {
        let metrics = load_results(path).await?;
        if metrics.is_empty() {
            anyhow::bail!("No results found in directory {:?}", path);
        }
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("unknown")
            .to_string();
        all_metrics.push((name, metrics));
    }

    if all_metrics.len() < 2 {
        anyhow::bail!("At least 2 result directories are required for comparison");
    }

    println!(
        "{} Comparing {} result set(s)",
        style("Compare:").bold().cyan(),
        all_metrics.len()
    );
    for (name, metrics) in &all_metrics {
        println!("  - {} ({} runs)", name, metrics.len());
    }
    println!();

    // Aggregate all sets with stats if significance testing is requested
    let aggregated: Vec<_> = all_metrics
        .iter()
        .map(|(_, m)| {
            if args.significance {
                Aggregator::aggregate_with_options(m, true, args.confidence)
            } else {
                Aggregator::aggregate(m)
            }
        })
        .collect();

    // Build markdown options
    let md_options = MarkdownOptions {
        include_stats: args.significance,
        include_charts: args.format == "markdown" || args.format == "html",
        include_raw: false,
    };

    let output = if all_metrics.len() == 2 {
        // Standard two-way comparison
        let baseline_summaries = &aggregated[0];
        let comparison_summaries = &aggregated[1];

        let comparison = if args.significance {
            // Use significance testing
            Comparison::with_significance(
                baseline_summaries,
                comparison_summaries,
                &all_metrics[0].1,
                &all_metrics[1].1,
            )
        } else {
            Comparison::new(baseline_summaries, comparison_summaries)
        };

        // Output in requested format
        match args.format.as_str() {
            "json" => report::json::format_comparison(&comparison)?,
            "csv" => report::csv::format_comparison(&comparison)?,
            "markdown" => {
                report::markdown::format_comparison_with_options(&comparison, &md_options)?
            }
            "html" => report::html::format_comparison(&comparison)?,
            _ => report::terminal::format_comparison(&comparison)?,
        }
    } else {
        // Multi-scenario comparison
        let all_summaries: Vec<_> = aggregated.into_iter().flatten().collect();
        let multi = MultiComparison::new(all_summaries);

        // Output multi-comparison
        match args.format.as_str() {
            "json" => serde_json::to_string_pretty(&multi)?,
            "markdown" => format_multi_comparison_markdown(&multi),
            "html" => format_multi_comparison_html(&multi),
            _ => format_multi_comparison_table(&multi),
        }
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

/// Format multi-comparison as markdown
fn format_multi_comparison_markdown(multi: &MultiComparison) -> String {
    use crate::progress::display::{format_cost, format_tokens};

    let mut output = String::new();
    output.push_str("# Multi-Scenario Comparison\n\n");

    // Best performers
    output.push_str("## Best Performers\n\n");
    output.push_str(&format!(
        "- **Lowest Tokens:** {}\n",
        multi.best.lowest_tokens
    ));
    output.push_str(&format!("- **Lowest Cost:** {}\n", multi.best.lowest_cost));
    output.push_str(&format!(
        "- **Fastest Time:** {}\n",
        multi.best.fastest_time
    ));
    output.push('\n');

    // Summary table
    output.push_str("## Scenarios\n\n");
    output.push_str("| Scenario | Avg Tokens | Avg Cost | Avg Time |\n");
    output.push_str("|----------|------------|----------|----------|\n");

    for s in &multi.scenarios {
        output.push_str(&format!(
            "| {} | {} | {} | {:.1}s |\n",
            s.scenario,
            format_tokens(s.avg_tokens.total()),
            format_cost(s.avg_cost_usd),
            s.avg_wall_time_seconds
        ));
    }
    output.push('\n');

    // Pairwise comparison matrix
    if !multi.comparison_matrix.is_empty() {
        output.push_str("## Pairwise Comparisons\n\n");
        output.push_str("| Baseline | Comparison | Token Δ | Cost Δ | Time Δ |\n");
        output.push_str("|----------|------------|---------|--------|--------|\n");

        for delta in &multi.comparison_matrix {
            output.push_str(&format!(
                "| {} | {} | {:+.1}% | {:+.1}% | {:+.1}% |\n",
                delta.baseline_scenario,
                delta.comparison_scenario,
                delta.token_percent_change,
                delta.cost_percent_change,
                delta.time_percent_change
            ));
        }
    }

    output
}

/// Format multi-comparison as HTML
fn format_multi_comparison_html(multi: &MultiComparison) -> String {
    use crate::progress::display::{format_cost, format_tokens};

    let mut html = String::new();
    html.push_str("<!DOCTYPE html>\n<html><head><title>Multi-Scenario Comparison</title>");
    html.push_str("<style>body{font-family:sans-serif;margin:2rem}table{border-collapse:collapse}th,td{border:1px solid #ccc;padding:8px;text-align:left}th{background:#f4f4f4}.best{color:green;font-weight:bold}</style>");
    html.push_str("</head><body>\n");
    html.push_str("<h1>Multi-Scenario Comparison</h1>\n");

    // Best performers
    html.push_str("<h2>Best Performers</h2>\n<ul>\n");
    html.push_str(&format!(
        "<li><strong>Lowest Tokens:</strong> <span class=\"best\">{}</span></li>\n",
        multi.best.lowest_tokens
    ));
    html.push_str(&format!(
        "<li><strong>Lowest Cost:</strong> <span class=\"best\">{}</span></li>\n",
        multi.best.lowest_cost
    ));
    html.push_str(&format!(
        "<li><strong>Fastest Time:</strong> <span class=\"best\">{}</span></li>\n",
        multi.best.fastest_time
    ));
    html.push_str("</ul>\n");

    // Summary table
    html.push_str("<h2>Scenarios</h2>\n<table>\n");
    html.push_str(
        "<tr><th>Scenario</th><th>Avg Tokens</th><th>Avg Cost</th><th>Avg Time</th></tr>\n",
    );

    for s in &multi.scenarios {
        let token_class = if s.scenario == multi.best.lowest_tokens {
            " class=\"best\""
        } else {
            ""
        };
        let cost_class = if s.scenario == multi.best.lowest_cost {
            " class=\"best\""
        } else {
            ""
        };
        let time_class = if s.scenario == multi.best.fastest_time {
            " class=\"best\""
        } else {
            ""
        };

        html.push_str(&format!(
            "<tr><td>{}</td><td{}>{}</td><td{}>{}</td><td{}>{:.1}s</td></tr>\n",
            s.scenario,
            token_class,
            format_tokens(s.avg_tokens.total()),
            cost_class,
            format_cost(s.avg_cost_usd),
            time_class,
            s.avg_wall_time_seconds
        ));
    }
    html.push_str("</table>\n");

    html.push_str("</body></html>");
    html
}

/// Format multi-comparison as table
fn format_multi_comparison_table(multi: &MultiComparison) -> String {
    use crate::progress::display::{format_cost, format_tokens};

    let mut output = String::new();
    output.push_str("Multi-Scenario Comparison\n");
    output.push_str("========================\n\n");

    output.push_str("Best Performers:\n");
    output.push_str(&format!("  Lowest Tokens: {}\n", multi.best.lowest_tokens));
    output.push_str(&format!("  Lowest Cost:   {}\n", multi.best.lowest_cost));
    output.push_str(&format!("  Fastest Time:  {}\n", multi.best.fastest_time));
    output.push('\n');

    output.push_str("Scenarios:\n");
    output.push_str("  Scenario              Tokens        Cost       Time\n");
    output.push_str("  ──────────────────────────────────────────────────────\n");

    for s in &multi.scenarios {
        output.push_str(&format!(
            "  {:<20} {:>10}  {:>10}  {:>8.1}s\n",
            s.scenario,
            format_tokens(s.avg_tokens.total()),
            format_cost(s.avg_cost_usd),
            s.avg_wall_time_seconds
        ));
    }

    output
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
                    match tokio::fs::read_to_string(&run_path).await {
                        Ok(content) => match serde_json::from_str::<RunMetrics>(&content) {
                            Ok(run_metrics) => metrics.push(run_metrics),
                            Err(e) => {
                                eprintln!(
                                    "{} Failed to parse {:?}: {}",
                                    style("Warning:").yellow(),
                                    run_path,
                                    e
                                );
                            }
                        },
                        Err(e) => {
                            eprintln!(
                                "{} Failed to read {:?}: {}",
                                style("Warning:").yellow(),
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
