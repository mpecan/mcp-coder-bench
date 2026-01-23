//! Comparison between benchmark results.

use serde::{Deserialize, Serialize};

use super::types::ScenarioSummary;

/// Comparison between two sets of benchmark results
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Comparison {
    /// Baseline results
    pub baseline: Vec<ScenarioSummary>,

    /// Comparison results
    pub comparison: Vec<ScenarioSummary>,

    /// Detailed comparison metrics
    pub deltas: Vec<ComparisonDelta>,
}

/// Delta between baseline and comparison for a metric
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComparisonDelta {
    /// Baseline scenario name
    pub baseline_scenario: String,

    /// Comparison scenario name
    pub comparison_scenario: String,

    /// Difference in total tokens (comparison - baseline)
    pub token_delta: i64,

    /// Percentage change in tokens
    pub token_percent_change: f64,

    /// Difference in cost (comparison - baseline)
    pub cost_delta: f64,

    /// Percentage change in cost
    pub cost_percent_change: f64,

    /// Difference in wall time
    pub time_delta: f64,

    /// Percentage change in wall time
    pub time_percent_change: f64,
}

impl Comparison {
    /// Create a comparison between two sets of summaries
    pub fn new(baseline: &[ScenarioSummary], comparison: &[ScenarioSummary]) -> Self {
        let mut deltas = Vec::new();

        // Compare each baseline scenario against each comparison scenario
        // In practice, we usually have one baseline and one comparison
        for b in baseline {
            for c in comparison {
                let delta = Self::compute_delta(b, c);
                deltas.push(delta);
            }
        }

        Self {
            baseline: baseline.to_vec(),
            comparison: comparison.to_vec(),
            deltas,
        }
    }

    /// Compute delta between two scenarios
    fn compute_delta(baseline: &ScenarioSummary, comparison: &ScenarioSummary) -> ComparisonDelta {
        let baseline_tokens = baseline.avg_tokens.total() as i64;
        let comparison_tokens = comparison.avg_tokens.total() as i64;
        let token_delta = comparison_tokens - baseline_tokens;
        let token_percent_change = if baseline_tokens > 0 {
            (token_delta as f64 / baseline_tokens as f64) * 100.0
        } else {
            0.0
        };

        let cost_delta = comparison.avg_cost_usd - baseline.avg_cost_usd;
        let cost_percent_change = if baseline.avg_cost_usd > 0.0 {
            (cost_delta / baseline.avg_cost_usd) * 100.0
        } else {
            0.0
        };

        let time_delta = comparison.avg_wall_time_seconds - baseline.avg_wall_time_seconds;
        let time_percent_change = if baseline.avg_wall_time_seconds > 0.0 {
            (time_delta / baseline.avg_wall_time_seconds) * 100.0
        } else {
            0.0
        };

        ComparisonDelta {
            baseline_scenario: baseline.scenario.clone(),
            comparison_scenario: comparison.scenario.clone(),
            token_delta,
            token_percent_change,
            cost_delta,
            cost_percent_change,
            time_delta,
            time_percent_change,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::TokenMetrics;

    fn make_summary(scenario: &str, total_tokens: u64, cost: f64, time: f64) -> ScenarioSummary {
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
            avg_wall_time_seconds: time,
            stddev_total_tokens: 0.0,
            stddev_cost_usd: 0.0,
            success_rate: 1.0,
            tool_usage: Vec::new(),
        }
    }

    #[test]
    fn test_comparison_improvement() {
        let baseline = vec![make_summary("baseline", 10000, 0.50, 60.0)];
        let comparison = vec![make_summary("with-mcp", 8000, 0.40, 45.0)];

        let result = Comparison::new(&baseline, &comparison);
        assert_eq!(result.deltas.len(), 1);

        let delta = &result.deltas[0];
        assert_eq!(delta.token_delta, -2000); // 8000 - 10000
        assert!((delta.token_percent_change - (-20.0)).abs() < 0.1);
        assert!((delta.cost_delta - (-0.10)).abs() < 0.01);
        assert!((delta.cost_percent_change - (-20.0)).abs() < 0.1);
    }

    #[test]
    fn test_comparison_regression() {
        let baseline = vec![make_summary("baseline", 10000, 0.50, 60.0)];
        let comparison = vec![make_summary("with-mcp", 12000, 0.60, 90.0)];

        let result = Comparison::new(&baseline, &comparison);
        let delta = &result.deltas[0];

        assert_eq!(delta.token_delta, 2000); // Regression
        assert!(delta.token_percent_change > 0.0);
        assert!(delta.cost_delta > 0.0);
    }
}
