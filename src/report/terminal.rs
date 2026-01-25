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
            println!(
                "  {} {}",
                style("MCP Used:").dim(),
                style("No").yellow()
            );
        }

        println!();
    }

    Ok(())
}
