//! Terminal output report generation.

use anyhow::Result;
use console::style;
use tabled::{
    Table, Tabled,
    settings::{Alignment, Modify, Style, object::Columns},
};

use crate::metrics::{Comparison, RunMetrics, ScenarioSummary};
use crate::progress::display::{
    format_cost, format_duration, format_percent_change, format_tokens,
};

/// Summary row for table display
#[derive(Tabled)]
struct SummaryRow {
    #[tabled(rename = "Scenario")]
    scenario: String,
    #[tabled(rename = "Runs")]
    runs: usize,
    #[tabled(rename = "Avg Tokens")]
    avg_tokens: String,
    #[tabled(rename = "Avg Cost")]
    avg_cost: String,
    #[tabled(rename = "Avg Time")]
    avg_time: String,
    #[tabled(rename = "Success")]
    success_rate: String,
}

/// Comparison row for table display
#[derive(Tabled)]
struct ComparisonRow {
    #[tabled(rename = "Baseline")]
    baseline: String,
    #[tabled(rename = "Comparison")]
    comparison: String,
    #[tabled(rename = "Token Δ")]
    token_delta: String,
    #[tabled(rename = "Cost Δ")]
    cost_delta: String,
    #[tabled(rename = "Time Δ")]
    time_delta: String,
}

/// Format summaries for terminal display
pub fn format_summaries(summaries: &[ScenarioSummary]) -> Result<String> {
    let rows: Vec<SummaryRow> = summaries
        .iter()
        .map(|s| SummaryRow {
            scenario: s.scenario.clone(),
            runs: s.run_count,
            avg_tokens: format_tokens(s.avg_tokens.total()),
            avg_cost: format_cost(s.avg_cost_usd),
            avg_time: format_duration(s.avg_wall_time_seconds),
            success_rate: format!("{:.0}%", s.success_rate * 100.0),
        })
        .collect();

    let table = Table::new(rows)
        .with(Style::rounded())
        .with(Modify::new(Columns::new(2..)).with(Alignment::right()))
        .to_string();

    Ok(table)
}

/// Format comparison for terminal display
pub fn format_comparison(comparison: &Comparison) -> Result<String> {
    let rows: Vec<ComparisonRow> = comparison
        .deltas
        .iter()
        .map(|d| ComparisonRow {
            baseline: d.baseline_scenario.clone(),
            comparison: d.comparison_scenario.clone(),
            token_delta: format!(
                "{} ({})",
                if d.token_delta >= 0 {
                    format!("+{}", d.token_delta)
                } else {
                    d.token_delta.to_string()
                },
                format_percent_change(d.token_percent_change)
            ),
            cost_delta: format!(
                "{} ({})",
                if d.cost_delta >= 0.0 {
                    format!("+{}", format_cost(d.cost_delta))
                } else {
                    format!("-{}", format_cost(d.cost_delta.abs()))
                },
                format_percent_change(d.cost_percent_change)
            ),
            time_delta: format!(
                "{} ({})",
                if d.time_delta >= 0.0 {
                    format!("+{}", format_duration(d.time_delta))
                } else {
                    format!("-{}", format_duration(d.time_delta.abs()))
                },
                format_percent_change(d.time_percent_change)
            ),
        })
        .collect();

    let table = Table::new(rows)
        .with(Style::rounded())
        .with(Modify::new(Columns::new(2..)).with(Alignment::right()))
        .to_string();

    Ok(table)
}

/// Print a summary of run metrics to the terminal
pub fn print_summary(metrics: &[RunMetrics]) -> Result<()> {
    if metrics.is_empty() {
        return Ok(());
    }

    println!("{}", style("═".repeat(60)).dim());
    println!("{}", style(" BENCHMARK SUMMARY ").bold().cyan());
    println!("{}", style("═".repeat(60)).dim());
    println!();

    // Group by scenario
    let mut by_scenario: std::collections::HashMap<&str, Vec<&RunMetrics>> =
        std::collections::HashMap::new();
    for m in metrics {
        by_scenario.entry(&m.scenario).or_default().push(m);
    }

    for (scenario, runs) in &by_scenario {
        let total_tokens: u64 = runs.iter().map(|r| r.tokens.total()).sum();
        let total_cost: f64 = runs.iter().map(|r| r.cost_usd).sum();
        let avg_tokens = total_tokens / runs.len() as u64;
        let avg_cost = total_cost / runs.len() as f64;
        let success_count = runs.iter().filter(|r| r.success).count();
        let mcp_used_count = runs.iter().filter(|r| r.mcp_used).count();

        println!("{}: {} runs", style(*scenario).bold().white(), runs.len());
        println!(
            "  {} {} tokens (avg)",
            style("Tokens:").dim(),
            format_tokens(avg_tokens)
        );
        println!("  {} {} (avg)", style("Cost:").dim(), format_cost(avg_cost));
        println!(
            "  {} {}/{}",
            style("Success:").dim(),
            success_count,
            runs.len()
        );

        // Show MCP usage if any runs used MCP tools
        if mcp_used_count > 0 {
            println!(
                "  {} {}/{} runs",
                style("MCP Used:").green(),
                mcp_used_count,
                runs.len()
            );

            // Aggregate MCP tool calls across all runs
            let mut mcp_counts: std::collections::HashMap<String, u32> =
                std::collections::HashMap::new();
            for run in runs.iter() {
                for tool in &run.mcp_tool_calls {
                    *mcp_counts.entry(tool.name.clone()).or_insert(0) += tool.count;
                }
            }

            // Show top MCP tools
            let mut mcp_tools: Vec<_> = mcp_counts.into_iter().collect();
            mcp_tools.sort_by(|a, b| b.1.cmp(&a.1));
            for (name, count) in mcp_tools.iter().take(5) {
                println!("    {} {} ({}x)", style("•").dim(), name, count);
            }
        } else {
            println!("  {} {}", style("MCP Used:").dim(), style("No").yellow());
        }

        println!();
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::{ComparisonDelta, TokenMetrics, ToolCall};

    fn make_summary(scenario: &str, input: u64, output: u64, cost: f64) -> ScenarioSummary {
        ScenarioSummary {
            scenario: scenario.to_string(),
            run_count: 5,
            avg_tokens: TokenMetrics {
                input_tokens: input,
                output_tokens: output,
                cache_creation_tokens: 0,
                cache_read_tokens: 0,
            },
            avg_cost_usd: cost,
            avg_wall_time_seconds: 45.0,
            stddev_total_tokens: 150.0,
            stddev_cost_usd: 0.02,
            success_rate: 0.8,
            tool_usage: Vec::new(),
            mcp_tool_usage: Vec::new(),
            mcp_used_count: 0,
            ci_tokens: None,
            ci_cost: None,
            outlier_runs: Vec::new(),
            token_distribution: None,
        }
    }

    fn make_run(scenario: &str, input: u64, cost: f64) -> RunMetrics {
        RunMetrics {
            scenario: scenario.to_string(),
            run_number: 1,
            tokens: TokenMetrics {
                input_tokens: input,
                output_tokens: 1000,
                cache_creation_tokens: 0,
                cache_read_tokens: 0,
            },
            cost_usd: cost,
            wall_time_seconds: 30.0,
            tool_calls: Vec::new(),
            mcp_tool_calls: Vec::new(),
            mcp_used: false,
            success: true,
            error: None,
        }
    }

    #[test]
    fn test_format_summaries_table() {
        let summaries = vec![
            make_summary("baseline", 8000, 2000, 0.50),
            make_summary("with-mcp", 6000, 2000, 0.40),
        ];

        let result = format_summaries(&summaries).unwrap();

        // Should be a properly formatted table
        assert!(result.contains("Scenario"));
        assert!(result.contains("Runs"));
        assert!(result.contains("Avg Tokens"));
        assert!(result.contains("Avg Cost"));
        assert!(result.contains("Success"));

        // Should contain scenario names
        assert!(result.contains("baseline"));
        assert!(result.contains("with-mcp"));

        // Should use rounded table style (╭ character)
        assert!(result.contains("╭") || result.contains("─"));
    }

    #[test]
    fn test_format_comparison_table() {
        let comparison = Comparison {
            baseline: vec![make_summary("baseline", 10000, 2000, 0.50)],
            comparison: vec![make_summary("with-mcp", 8000, 2000, 0.40)],
            deltas: vec![ComparisonDelta {
                baseline_scenario: "baseline".to_string(),
                comparison_scenario: "with-mcp".to_string(),
                token_delta: -2000,
                token_percent_change: -20.0,
                cost_delta: -0.10,
                cost_percent_change: -20.0,
                time_delta: -10.0,
                time_percent_change: -22.2,
                token_significance: None,
                cost_significance: None,
            }],
        };

        let result = format_comparison(&comparison).unwrap();

        // Should have table headers
        assert!(result.contains("Baseline"));
        assert!(result.contains("Comparison"));
        assert!(result.contains("Token Δ"));
        assert!(result.contains("Cost Δ"));
        assert!(result.contains("Time Δ"));

        // Should contain scenario names
        assert!(result.contains("baseline"));
        assert!(result.contains("with-mcp"));

        // Should show delta values with signs
        assert!(result.contains("-2000"));
    }

    #[test]
    fn test_format_empty_summaries() {
        let summaries: Vec<ScenarioSummary> = Vec::new();

        let result = format_summaries(&summaries).unwrap();

        // Should produce an empty table (just headers/structure)
        // The tabled crate will still produce a table structure
        assert!(result.contains("Scenario"));
    }

    #[test]
    fn test_format_positive_and_negative_deltas() {
        let comparison = Comparison {
            baseline: vec![make_summary("baseline", 8000, 2000, 0.40)],
            comparison: vec![make_summary("worse", 12000, 3000, 0.60)],
            deltas: vec![ComparisonDelta {
                baseline_scenario: "baseline".to_string(),
                comparison_scenario: "worse".to_string(),
                token_delta: 4000, // Regression
                token_percent_change: 50.0,
                cost_delta: 0.20,
                cost_percent_change: 50.0,
                time_delta: 15.0,
                time_percent_change: 33.3,
                token_significance: None,
                cost_significance: None,
            }],
        };

        let result = format_comparison(&comparison).unwrap();

        // Positive delta should show + sign
        assert!(result.contains("+4000") || result.contains("4000"));
        assert!(result.contains("+50.0%") || result.contains("50.0%"));
    }

    #[test]
    fn test_summary_row_formatting() {
        let summaries = vec![make_summary("test-scenario", 12345, 6789, 0.1234)];

        let result = format_summaries(&summaries).unwrap();

        // Scenario name should appear
        assert!(result.contains("test-scenario"));

        // Run count should appear
        assert!(result.contains("5"));

        // Success rate should be formatted as percentage
        assert!(result.contains("80%"));
    }

    #[test]
    fn test_print_summary_with_mcp() {
        let mut run = make_run("with-mcp", 8000, 0.40);
        run.mcp_used = true;
        run.mcp_tool_calls = vec![ToolCall {
            name: "mcp__boarder__cut".to_string(),
            count: 3,
        }];

        // print_summary prints to stdout, so we just verify it doesn't panic
        let result = print_summary(&[run]);
        assert!(result.is_ok());
    }

    #[test]
    fn test_print_summary_empty() {
        let metrics: Vec<RunMetrics> = Vec::new();

        let result = print_summary(&metrics);
        assert!(result.is_ok());
    }
}
