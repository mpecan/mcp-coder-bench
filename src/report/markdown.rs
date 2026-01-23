//! Markdown report generation.

use anyhow::Result;

use crate::metrics::{Comparison, ScenarioSummary};
use crate::progress::display::{format_cost, format_duration, format_tokens};

/// Format summaries as Markdown
pub fn format_summaries(summaries: &[ScenarioSummary]) -> Result<String> {
    let mut output = String::new();

    output.push_str("# Benchmark Results\n\n");

    // Summary table
    output.push_str("## Summary\n\n");
    output.push_str("| Scenario | Runs | Avg Tokens | Avg Cost | Avg Time | Success Rate |\n");
    output.push_str("|----------|------|------------|----------|----------|-------------|\n");

    for s in summaries {
        output.push_str(&format!(
            "| {} | {} | {} | {} | {} | {:.0}% |\n",
            s.scenario,
            s.run_count,
            format_tokens(s.avg_tokens.total()),
            format_cost(s.avg_cost_usd),
            format_duration(s.avg_wall_time_seconds),
            s.success_rate * 100.0
        ));
    }

    output.push('\n');

    // Detailed breakdown
    output.push_str("## Detailed Token Breakdown\n\n");
    output.push_str("| Scenario | Input | Output | Cache Create | Cache Read | Total |\n");
    output.push_str("|----------|-------|--------|--------------|------------|-------|\n");

    for s in summaries {
        output.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} |\n",
            s.scenario,
            format_tokens(s.avg_tokens.input_tokens),
            format_tokens(s.avg_tokens.output_tokens),
            format_tokens(s.avg_tokens.cache_creation_tokens),
            format_tokens(s.avg_tokens.cache_read_tokens),
            format_tokens(s.avg_tokens.total())
        ));
    }

    Ok(output)
}

/// Format comparison as Markdown
pub fn format_comparison(comparison: &Comparison) -> Result<String> {
    let mut output = String::new();

    output.push_str("# Benchmark Comparison\n\n");

    // Delta table
    output.push_str("## Comparison Results\n\n");
    output.push_str("| Baseline | Comparison | Token Δ | Token % | Cost Δ | Cost % | Time Δ | Time % |\n");
    output.push_str("|----------|------------|---------|---------|--------|--------|--------|--------|\n");

    for delta in &comparison.deltas {
        let token_sign = if delta.token_delta >= 0 { "+" } else { "" };
        let cost_sign = if delta.cost_delta >= 0.0 { "+" } else { "" };
        let time_sign = if delta.time_delta >= 0.0 { "+" } else { "" };
        let pct_sign = |v: f64| if v >= 0.0 { "+" } else { "" };

        output.push_str(&format!(
            "| {} | {} | {}{} | {}{}% | {}${:.3} | {}{}% | {}{}s | {}{}% |\n",
            delta.baseline_scenario,
            delta.comparison_scenario,
            token_sign,
            delta.token_delta,
            pct_sign(delta.token_percent_change),
            format!("{:.1}", delta.token_percent_change),
            cost_sign,
            delta.cost_delta.abs(),
            pct_sign(delta.cost_percent_change),
            format!("{:.1}", delta.cost_percent_change),
            time_sign,
            delta.time_delta,
            pct_sign(delta.time_percent_change),
            format!("{:.1}", delta.time_percent_change)
        ));
    }

    output.push('\n');

    // Interpretation
    output.push_str("## Interpretation\n\n");

    for delta in &comparison.deltas {
        let token_change = if delta.token_percent_change < 0.0 {
            format!("**{:.1}% fewer tokens**", delta.token_percent_change.abs())
        } else if delta.token_percent_change > 0.0 {
            format!("{:.1}% more tokens", delta.token_percent_change)
        } else {
            "no change in tokens".to_string()
        };

        let cost_change = if delta.cost_percent_change < 0.0 {
            format!("**{:.1}% lower cost**", delta.cost_percent_change.abs())
        } else if delta.cost_percent_change > 0.0 {
            format!("{:.1}% higher cost", delta.cost_percent_change)
        } else {
            "no change in cost".to_string()
        };

        output.push_str(&format!(
            "- **{} vs {}**: {} ({})\n",
            delta.comparison_scenario,
            delta.baseline_scenario,
            token_change,
            cost_change
        ));
    }

    Ok(output)
}
