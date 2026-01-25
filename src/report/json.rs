//! JSON report generation.

use anyhow::Result;

use crate::metrics::{Comparison, ScenarioSummary};

/// Format summaries as JSON
pub fn format_summaries(summaries: &[ScenarioSummary]) -> Result<String> {
    Ok(serde_json::to_string_pretty(summaries)?)
}

/// Format comparison as JSON
pub fn format_comparison(comparison: &Comparison) -> Result<String> {
    Ok(serde_json::to_string_pretty(comparison)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::{ComparisonDelta, TokenMetrics};

    fn make_summary(scenario: &str, total_tokens: u64, cost: f64) -> ScenarioSummary {
        ScenarioSummary {
            scenario: scenario.to_string(),
            run_count: 3,
            avg_tokens: TokenMetrics {
                input_tokens: total_tokens,
                output_tokens: 0,
                cache_creation_tokens: 0,
                cache_read_tokens: 0,
            },
            avg_cost_usd: cost,
            avg_wall_time_seconds: 60.0,
            stddev_total_tokens: 100.0,
            stddev_cost_usd: 0.01,
            success_rate: 1.0,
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
    fn test_format_summaries_json() {
        let summaries = vec![
            make_summary("baseline", 10000, 0.50),
            make_summary("with-mcp", 8000, 0.40),
        ];

        let result = format_summaries(&summaries).unwrap();

        // Verify it's valid JSON
        let parsed: Vec<ScenarioSummary> = serde_json::from_str(&result).unwrap();
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].scenario, "baseline");
        assert_eq!(parsed[1].scenario, "with-mcp");
        assert_eq!(parsed[0].avg_tokens.total(), 10000);
        assert_eq!(parsed[1].avg_cost_usd, 0.40);
    }

    #[test]
    fn test_format_comparison_json() {
        let comparison = Comparison {
            baseline: vec![make_summary("baseline", 10000, 0.50)],
            comparison: vec![make_summary("with-mcp", 8000, 0.40)],
            deltas: vec![ComparisonDelta {
                baseline_scenario: "baseline".to_string(),
                comparison_scenario: "with-mcp".to_string(),
                token_delta: -2000,
                token_percent_change: -20.0,
                cost_delta: -0.10,
                cost_percent_change: -20.0,
                time_delta: 0.0,
                time_percent_change: 0.0,
                token_significance: None,
                cost_significance: None,
            }],
        };

        let result = format_comparison(&comparison).unwrap();

        // Verify it's valid JSON
        let parsed: Comparison = serde_json::from_str(&result).unwrap();
        assert_eq!(parsed.deltas.len(), 1);
        assert_eq!(parsed.deltas[0].token_delta, -2000);
        assert_eq!(parsed.baseline.len(), 1);
        assert_eq!(parsed.comparison.len(), 1);
    }

    #[test]
    fn test_format_empty_summaries() {
        let summaries: Vec<ScenarioSummary> = Vec::new();

        let result = format_summaries(&summaries).unwrap();

        // Should be a valid empty JSON array
        assert_eq!(result, "[]");

        let parsed: Vec<ScenarioSummary> = serde_json::from_str(&result).unwrap();
        assert!(parsed.is_empty());
    }
}
