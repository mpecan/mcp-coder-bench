//! Markdown report generation with optional statistical analysis and charts.

use anyhow::Result;

use crate::metrics::{Comparison, ScenarioSummary};
use crate::progress::display::{format_cost, format_duration, format_tokens};
use crate::report::charts;

/// Options for markdown report generation
#[derive(Default)]
pub struct MarkdownOptions {
    /// Include statistical analysis (confidence intervals, outliers)
    pub include_stats: bool,
    /// Include ASCII charts
    pub include_charts: bool,
    /// Include raw data appendix
    pub include_raw: bool,
}

/// Format summaries as Markdown
pub fn format_summaries(summaries: &[ScenarioSummary]) -> Result<String> {
    format_summaries_with_options(summaries, &MarkdownOptions::default())
}

/// Format summaries as Markdown with options
pub fn format_summaries_with_options(
    summaries: &[ScenarioSummary],
    options: &MarkdownOptions,
) -> Result<String> {
    let mut output = String::new();

    output.push_str("# Benchmark Results\n\n");

    // Executive Summary
    output.push_str(&format_executive_summary(summaries));

    // Charts (if requested)
    if options.include_charts {
        output.push_str(&format_charts_section(summaries));
    }

    // Summary table
    output.push_str("## Summary\n\n");
    output.push_str(
        "| Scenario | Runs | Avg Tokens | Std Dev | Avg Cost | Avg Time | Success Rate |\n",
    );
    output.push_str(
        "|----------|------|------------|---------|----------|----------|-------------|\n",
    );

    for s in summaries {
        output.push_str(&format!(
            "| {} | {} | {} | ±{} | {} | {} | {:.0}% |\n",
            s.scenario,
            s.run_count,
            format_tokens(s.avg_tokens.total()),
            format_tokens(s.stddev_total_tokens as u64),
            format_cost(s.avg_cost_usd),
            format_duration(s.avg_wall_time_seconds),
            s.success_rate * 100.0
        ));
    }

    output.push('\n');

    // Statistical Analysis (if available and requested)
    if options.include_stats && summaries.iter().any(|s| s.ci_tokens.is_some()) {
        output.push_str(&format_statistics_section(summaries));
    }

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

    output.push('\n');

    // Tool Usage
    output.push_str(&format_tool_usage_section(summaries));

    // Distribution histograms (if available)
    if options.include_charts {
        output.push_str(&format_distribution_section(summaries));
    }

    // Raw Data Appendix (if requested)
    if options.include_raw {
        output.push_str(&format_raw_data_appendix(summaries));
    }

    Ok(output)
}

/// Format comparison as Markdown
pub fn format_comparison(comparison: &Comparison) -> Result<String> {
    format_comparison_with_options(comparison, &MarkdownOptions::default())
}

/// Format comparison as Markdown with options
pub fn format_comparison_with_options(
    comparison: &Comparison,
    options: &MarkdownOptions,
) -> Result<String> {
    let mut output = String::new();

    output.push_str("# Benchmark Comparison\n\n");

    // Executive Summary for comparison
    output.push_str(&format_comparison_executive_summary(comparison));

    // Charts
    if options.include_charts {
        output.push_str(&format_comparison_charts(comparison));
    }

    // Delta table
    output.push_str("## Comparison Results\n\n");
    output.push_str(
        "| Baseline | Comparison | Token Δ | Token % | Cost Δ | Cost % | Time Δ | Time % |\n",
    );
    output.push_str(
        "|----------|------------|---------|---------|--------|--------|--------|--------|\n",
    );

    for delta in &comparison.deltas {
        let token_sign = if delta.token_delta >= 0 { "+" } else { "" };
        let cost_sign = if delta.cost_delta >= 0.0 { "+" } else { "" };
        let time_sign = if delta.time_delta >= 0.0 { "+" } else { "" };
        let pct_sign = |v: f64| if v >= 0.0 { "+" } else { "" };

        output.push_str(&format!(
            "| {} | {} | {}{} | {}{:.1}% | {}${:.3} | {}{:.1}% | {}{}s | {}{:.1}% |\n",
            delta.baseline_scenario,
            delta.comparison_scenario,
            token_sign,
            delta.token_delta,
            pct_sign(delta.token_percent_change),
            delta.token_percent_change,
            cost_sign,
            delta.cost_delta.abs(),
            pct_sign(delta.cost_percent_change),
            delta.cost_percent_change,
            time_sign,
            delta.time_delta,
            pct_sign(delta.time_percent_change),
            delta.time_percent_change
        ));
    }

    output.push('\n');

    // Statistical Significance (if available)
    if comparison
        .deltas
        .iter()
        .any(|d| d.token_significance.is_some())
    {
        output.push_str(&format_significance_section(comparison));
    }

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

        let sig_note = if let Some(sig) = &delta.token_significance {
            if sig.is_significant {
                format!(" **(statistically significant, p={:.3})**", sig.p_value)
            } else {
                format!(" (not statistically significant, p={:.3})", sig.p_value)
            }
        } else {
            String::new()
        };

        output.push_str(&format!(
            "- **{} vs {}**: {} ({}){}\n",
            delta.comparison_scenario, delta.baseline_scenario, token_change, cost_change, sig_note
        ));
    }

    Ok(output)
}

fn format_executive_summary(summaries: &[ScenarioSummary]) -> String {
    if summaries.is_empty() {
        return String::new();
    }

    let mut output = String::new();
    output.push_str("## Executive Summary\n\n");

    // Find best performers
    let best_tokens = summaries
        .iter()
        .min_by(|a, b| a.avg_tokens.total().cmp(&b.avg_tokens.total()))
        .unwrap();
    let best_cost = summaries
        .iter()
        .min_by(|a, b| a.avg_cost_usd.partial_cmp(&b.avg_cost_usd).unwrap())
        .unwrap();
    let best_time = summaries
        .iter()
        .min_by(|a, b| {
            a.avg_wall_time_seconds
                .partial_cmp(&b.avg_wall_time_seconds)
                .unwrap()
        })
        .unwrap();

    output.push_str("**Key Findings:**\n\n");
    output.push_str(&format!(
        "- **Lowest Token Usage:** {} ({} tokens)\n",
        best_tokens.scenario,
        format_tokens(best_tokens.avg_tokens.total())
    ));
    output.push_str(&format!(
        "- **Lowest Cost:** {} ({})\n",
        best_cost.scenario,
        format_cost(best_cost.avg_cost_usd)
    ));
    output.push_str(&format!(
        "- **Fastest Execution:** {} ({})\n",
        best_time.scenario,
        format_duration(best_time.avg_wall_time_seconds)
    ));
    output.push_str(&format!("- **Scenarios Tested:** {}\n", summaries.len()));

    let total_runs: usize = summaries.iter().map(|s| s.run_count).sum();
    output.push_str(&format!("- **Total Runs:** {}\n", total_runs));

    output.push('\n');
    output
}

fn format_charts_section(summaries: &[ScenarioSummary]) -> String {
    let mut output = String::new();
    output.push_str("## Token Usage Comparison\n\n");
    output.push_str("```\n");

    let data: Vec<(String, f64)> = summaries
        .iter()
        .map(|s| (s.scenario.clone(), s.avg_tokens.total() as f64))
        .collect();

    output.push_str(&charts::ascii_bar_chart(&data, "Tokens by Scenario", 50));
    output.push_str("```\n\n");

    // Cost chart
    output.push_str("## Cost Comparison\n\n");
    output.push_str("```\n");

    let cost_data: Vec<(String, f64)> = summaries
        .iter()
        .map(|s| (s.scenario.clone(), s.avg_cost_usd * 1000.0)) // Scale to mUSD for better display
        .collect();

    output.push_str(&charts::ascii_bar_chart(
        &cost_data,
        "Cost by Scenario (mUSD)",
        50,
    ));
    output.push_str("```\n\n");

    output
}

fn format_statistics_section(summaries: &[ScenarioSummary]) -> String {
    let mut output = String::new();
    output.push_str("## Statistical Analysis\n\n");

    output.push_str("| Scenario | Token 95% CI | Cost 95% CI | Outlier Runs |\n");
    output.push_str("|----------|--------------|-------------|--------------|\n");

    for s in summaries {
        let token_ci = if let Some(ci) = &s.ci_tokens {
            format!(
                "[{} - {}]",
                format_tokens(ci.lower as u64),
                format_tokens(ci.upper as u64)
            )
        } else {
            "-".to_string()
        };

        let cost_ci = if let Some(ci) = &s.ci_cost {
            format!("[{} - {}]", format_cost(ci.lower), format_cost(ci.upper))
        } else {
            "-".to_string()
        };

        let outliers = if s.outlier_runs.is_empty() {
            "None".to_string()
        } else {
            format!("Runs {:?}", s.outlier_runs)
        };

        output.push_str(&format!(
            "| {} | {} | {} | {} |\n",
            s.scenario, token_ci, cost_ci, outliers
        ));
    }

    output.push('\n');
    output
}

fn format_tool_usage_section(summaries: &[ScenarioSummary]) -> String {
    // Check if any scenario has tool usage data
    if !summaries.iter().any(|s| !s.tool_usage.is_empty()) {
        return String::new();
    }

    let mut output = String::new();
    output.push_str("## Tool Usage\n\n");

    for s in summaries {
        if s.tool_usage.is_empty() {
            continue;
        }

        output.push_str(&format!("### {}\n\n", s.scenario));

        // Show MCP usage status
        if s.mcp_used_count > 0 {
            output.push_str(&format!(
                "**MCP Tools Used:** {}/{} runs\n\n",
                s.mcp_used_count, s.run_count
            ));

            // Show MCP tools specifically
            if !s.mcp_tool_usage.is_empty() {
                output.push_str("#### MCP Tool Calls\n\n");
                output.push_str("| Tool | Count |\n");
                output.push_str("|------|-------|\n");
                for tool in &s.mcp_tool_usage {
                    output.push_str(&format!("| {} | {} |\n", tool.name, tool.count));
                }
                output.push('\n');
            }
        } else {
            output.push_str("**MCP Tools Used:** No\n\n");
        }

        // Show all tools
        output.push_str("#### All Tool Calls\n\n");
        output.push_str("| Tool | Count |\n");
        output.push_str("|------|-------|\n");

        for tool in &s.tool_usage {
            output.push_str(&format!("| {} | {} |\n", tool.name, tool.count));
        }
        output.push('\n');
    }

    output
}

fn format_distribution_section(summaries: &[ScenarioSummary]) -> String {
    let mut output = String::new();

    let has_distributions = summaries.iter().any(|s| s.token_distribution.is_some());
    if !has_distributions {
        return output;
    }

    output.push_str("## Token Distribution\n\n");

    for s in summaries {
        if let Some(dist) = &s.token_distribution {
            output.push_str(&format!("### {}\n\n", s.scenario));
            output.push_str("```\n");
            output.push_str(&charts::ascii_histogram(
                dist,
                &format!("{} Token Distribution", s.scenario),
                40,
                8,
            ));
            output.push_str("```\n\n");

            output.push_str(&format!(
                "- **Min:** {} | **Max:** {} | **Median:** {} | **IQR:** [{} - {}]\n\n",
                format_tokens(dist.min as u64),
                format_tokens(dist.max as u64),
                format_tokens(dist.median as u64),
                format_tokens(dist.p25 as u64),
                format_tokens(dist.p75 as u64)
            ));
        }
    }

    output
}

fn format_raw_data_appendix(summaries: &[ScenarioSummary]) -> String {
    let mut output = String::new();
    output.push_str("## Appendix: Raw Data\n\n");
    output.push_str("<details>\n<summary>Click to expand raw data</summary>\n\n");

    for s in summaries {
        output.push_str(&format!("### {}\n\n", s.scenario));
        output.push_str("```json\n");
        if let Ok(json) = serde_json::to_string_pretty(s) {
            output.push_str(&json);
        }
        output.push_str("\n```\n\n");
    }

    output.push_str("</details>\n\n");
    output
}

fn format_comparison_executive_summary(comparison: &Comparison) -> String {
    if comparison.deltas.is_empty() {
        return String::new();
    }

    let mut output = String::new();
    output.push_str("## Executive Summary\n\n");

    let delta = &comparison.deltas[0];

    let token_verdict = if delta.token_percent_change < -10.0 {
        "significant improvement"
    } else if delta.token_percent_change > 10.0 {
        "significant regression"
    } else {
        "comparable performance"
    };

    output.push_str(&format!(
        "Comparing **{}** against baseline **{}** shows **{}**:\n\n",
        delta.comparison_scenario, delta.baseline_scenario, token_verdict
    ));

    output.push_str(&format!(
        "- Token usage: **{:+.1}%** ({} tokens)\n",
        delta.token_percent_change,
        if delta.token_delta >= 0 {
            format!("+{}", delta.token_delta)
        } else {
            delta.token_delta.to_string()
        }
    ));
    output.push_str(&format!(
        "- Cost: **{:+.1}%** ({})\n",
        delta.cost_percent_change,
        format_cost(delta.cost_delta.abs())
    ));
    output.push_str(&format!(
        "- Execution time: **{:+.1}%** ({:.1}s)\n",
        delta.time_percent_change, delta.time_delta
    ));

    output.push('\n');
    output
}

fn format_comparison_charts(comparison: &Comparison) -> String {
    let mut output = String::new();
    output.push_str("## Comparison Charts\n\n");
    output.push_str("```\n");

    let mut scenarios: Vec<(&str, f64)> = Vec::new();
    for s in &comparison.baseline {
        scenarios.push((s.scenario.as_str(), s.avg_tokens.total() as f64));
    }
    for s in &comparison.comparison {
        scenarios.push((s.scenario.as_str(), s.avg_tokens.total() as f64));
    }

    output.push_str(&charts::ascii_comparison_chart(
        &scenarios,
        "Token Comparison",
        50,
    ));
    output.push_str("```\n\n");

    output
}

fn format_significance_section(comparison: &Comparison) -> String {
    let mut output = String::new();
    output.push_str("## Statistical Significance\n\n");

    output.push_str("| Comparison | Token p-value | Significant? | Effect Size | Effect Label |\n");
    output.push_str("|------------|--------------|--------------|-------------|-------------|\n");

    for delta in &comparison.deltas {
        if let Some(sig) = &delta.token_significance {
            let significant = if sig.is_significant { "**Yes**" } else { "No" };
            output.push_str(&format!(
                "| {} vs {} | {:.4} | {} | {:.2} | {} |\n",
                delta.comparison_scenario,
                delta.baseline_scenario,
                sig.p_value,
                significant,
                sig.effect_size,
                sig.effect_label
            ));
        }
    }

    output.push('\n');
    output
}
