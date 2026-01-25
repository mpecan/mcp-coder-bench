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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::{ComparisonDelta, TokenMetrics};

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
            avg_wall_time_seconds: 45.5,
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

    #[test]
    fn test_format_summaries_csv() {
        let summaries = vec![
            make_summary("baseline", 8000, 2000, 0.50),
            make_summary("with-mcp", 6000, 2000, 0.40),
        ];

        let result = format_summaries(&summaries).unwrap();
        let lines: Vec<&str> = result.lines().collect();

        // Should have header + 2 data rows
        assert_eq!(lines.len(), 3);

        // Check header
        assert!(lines[0].starts_with("scenario,run_count,"));
        assert!(lines[0].contains("avg_total_tokens"));

        // Check data - baseline row
        assert!(lines[1].starts_with("baseline,5,8000,2000,10000,"));
        assert!(lines[1].contains("0.50")); // cost

        // Check data - with-mcp row
        assert!(lines[2].starts_with("with-mcp,5,6000,2000,8000,"));
    }

    #[test]
    fn test_format_comparison_csv() {
        let comparison = Comparison {
            baseline: vec![make_summary("baseline", 8000, 2000, 0.50)],
            comparison: vec![make_summary("with-mcp", 6000, 2000, 0.40)],
            deltas: vec![ComparisonDelta {
                baseline_scenario: "baseline".to_string(),
                comparison_scenario: "with-mcp".to_string(),
                token_delta: -2000,
                token_percent_change: -20.0,
                cost_delta: -0.10,
                cost_percent_change: -20.0,
                time_delta: -15.0,
                time_percent_change: -25.0,
                token_significance: None,
                cost_significance: None,
            }],
        };

        let result = format_comparison(&comparison).unwrap();
        let lines: Vec<&str> = result.lines().collect();

        // Should have header + 1 data row
        assert_eq!(lines.len(), 2);

        // Check header
        assert!(lines[0].starts_with("baseline,comparison,"));
        assert!(lines[0].contains("token_delta"));

        // Check data row
        assert!(lines[1].starts_with("baseline,with-mcp,-2000,"));
        assert!(lines[1].contains("-20.00")); // percent change
    }

    #[test]
    fn test_csv_empty_summaries() {
        let summaries: Vec<ScenarioSummary> = Vec::new();

        let result = format_summaries(&summaries).unwrap();
        let lines: Vec<&str> = result.lines().collect();

        // Should only have header
        assert_eq!(lines.len(), 1);
        assert!(lines[0].contains("scenario"));
    }

    #[test]
    fn test_csv_numeric_formatting() {
        let summaries = vec![make_summary("test", 1234, 5678, 0.123456)];

        let result = format_summaries(&summaries).unwrap();

        // Cost should be formatted to 4 decimal places
        assert!(result.contains("0.1235")); // Rounded to 4 places

        // Time should be formatted to 2 decimal places
        assert!(result.contains("45.50"));
    }
}
