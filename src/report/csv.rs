//! CSV report generation.

use anyhow::Result;

use crate::metrics::{Comparison, ScenarioSummary};

/// Format summaries as CSV
pub fn format_summaries(summaries: &[ScenarioSummary]) -> Result<String> {
    let mut output = String::new();

    // Header
    output.push_str("scenario,run_count,avg_input_tokens,avg_output_tokens,avg_total_tokens,");
    output.push_str("avg_cost_usd,avg_wall_time_seconds,stddev_total_tokens,success_rate\n");

    // Data rows
    for s in summaries {
        output.push_str(&format!(
            "{},{},{},{},{},{:.4},{:.2},{:.2},{:.2}\n",
            s.scenario,
            s.run_count,
            s.avg_tokens.input_tokens,
            s.avg_tokens.output_tokens,
            s.avg_tokens.total(),
            s.avg_cost_usd,
            s.avg_wall_time_seconds,
            s.stddev_total_tokens,
            s.success_rate
        ));
    }

    Ok(output)
}

/// Format comparison as CSV
pub fn format_comparison(comparison: &Comparison) -> Result<String> {
    let mut output = String::new();

    // Header
    output.push_str("baseline,comparison,token_delta,token_percent_change,");
    output.push_str("cost_delta,cost_percent_change,time_delta,time_percent_change\n");

    // Data rows
    for delta in &comparison.deltas {
        output.push_str(&format!(
            "{},{},{},{:.2},{:.4},{:.2},{:.2},{:.2}\n",
            delta.baseline_scenario,
            delta.comparison_scenario,
            delta.token_delta,
            delta.token_percent_change,
            delta.cost_delta,
            delta.cost_percent_change,
            delta.time_delta,
            delta.time_percent_change
        ));
    }

    Ok(output)
}
