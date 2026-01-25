//! Comparison between benchmark results.

use serde::{Deserialize, Serialize};

use super::statistics::{self, SignificanceResult};
use super::types::{RunMetrics, ScenarioSummary};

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

    // --- Phase 3 additions (optional for backward compatibility) ---
    /// Statistical significance of token difference
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_significance: Option<SignificanceData>,

    /// Statistical significance of cost difference
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cost_significance: Option<SignificanceData>,
}

/// Serializable significance test result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignificanceData {
    /// The p-value of the test
    pub p_value: f64,
    /// Whether the result is statistically significant (p < 0.05)
    pub is_significant: bool,
    /// Cohen's d effect size
    pub effect_size: f64,
    /// Human-readable label for effect size
    pub effect_label: String,
}

impl From<SignificanceResult> for SignificanceData {
    fn from(r: SignificanceResult) -> Self {
        Self {
            p_value: r.p_value,
            is_significant: r.is_significant,
            effect_size: r.effect_size,
            effect_label: r.effect_label,
        }
    }
}

/// Multiple scenario comparison result
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MultiComparison {
    /// All scenarios being compared
    pub scenarios: Vec<ScenarioSummary>,

    /// Pairwise comparison matrix (flattened)
    pub comparison_matrix: Vec<ComparisonDelta>,

    /// Best performers
    pub best: BestPerformers,
}

/// Best performing scenarios
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BestPerformers {
    /// Scenario with lowest token usage
    pub lowest_tokens: String,
    /// Scenario with lowest cost
    pub lowest_cost: String,
    /// Scenario with fastest time
    pub fastest_time: String,
}

impl Comparison {
    /// Create a comparison between two sets of summaries
    pub fn new(baseline: &[ScenarioSummary], comparison: &[ScenarioSummary]) -> Self {
        let mut deltas = Vec::new();

        // Compare each baseline scenario against each comparison scenario
        // In practice, we usually have one baseline and one comparison
        for b in baseline {
            for c in comparison {
                let delta = Self::compute_delta(b, c, None, None);
                deltas.push(delta);
            }
        }

        Self {
            baseline: baseline.to_vec(),
            comparison: comparison.to_vec(),
            deltas,
        }
    }

    /// Create a comparison with statistical significance testing
    pub fn with_significance(
        baseline_summaries: &[ScenarioSummary],
        comparison_summaries: &[ScenarioSummary],
        baseline_metrics: &[RunMetrics],
        comparison_metrics: &[RunMetrics],
    ) -> Self {
        let mut deltas = Vec::new();

        for b in baseline_summaries {
            for c in comparison_summaries {
                // Get raw metrics for each scenario
                let b_runs: Vec<&RunMetrics> = baseline_metrics
                    .iter()
                    .filter(|r| r.scenario == b.scenario)
                    .collect();
                let c_runs: Vec<&RunMetrics> = comparison_metrics
                    .iter()
                    .filter(|r| r.scenario == c.scenario)
                    .collect();

                let delta = Self::compute_delta(b, c, Some(&b_runs), Some(&c_runs));
                deltas.push(delta);
            }
        }

        Self {
            baseline: baseline_summaries.to_vec(),
            comparison: comparison_summaries.to_vec(),
            deltas,
        }
    }

    /// Compute delta between two scenarios
    fn compute_delta(
        baseline: &ScenarioSummary,
        comparison: &ScenarioSummary,
        baseline_runs: Option<&[&RunMetrics]>,
        comparison_runs: Option<&[&RunMetrics]>,
    ) -> ComparisonDelta {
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

        // Calculate significance if we have raw metrics
        let (token_significance, cost_significance) = if let (Some(b_runs), Some(c_runs)) =
            (baseline_runs, comparison_runs)
        {
            if b_runs.len() >= 2 && c_runs.len() >= 2 {
                let b_tokens: Vec<f64> = b_runs.iter().map(|r| r.tokens.total() as f64).collect();
                let c_tokens: Vec<f64> = c_runs.iter().map(|r| r.tokens.total() as f64).collect();
                let b_costs: Vec<f64> = b_runs.iter().map(|r| r.cost_usd).collect();
                let c_costs: Vec<f64> = c_runs.iter().map(|r| r.cost_usd).collect();

                let token_sig = statistics::welch_t_test(&b_tokens, &c_tokens);
                let cost_sig = statistics::welch_t_test(&b_costs, &c_costs);

                (
                    Some(SignificanceData::from(token_sig)),
                    Some(SignificanceData::from(cost_sig)),
                )
            } else {
                (None, None)
            }
        } else {
            (None, None)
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
            token_significance,
            cost_significance,
        }
    }
}

impl MultiComparison {
    /// Create a multi-scenario comparison
    pub fn new(scenarios: Vec<ScenarioSummary>) -> Self {
        // Generate pairwise comparison matrix
        let mut comparison_matrix = Vec::new();
        for (i, baseline) in scenarios.iter().enumerate() {
            for comparison in scenarios.iter().skip(i + 1) {
                let delta = Comparison::compute_delta(baseline, comparison, None, None);
                comparison_matrix.push(delta);
            }
        }

        // Find best performers
        let best = Self::find_best_performers(&scenarios);

        Self {
            scenarios,
            comparison_matrix,
            best,
        }
    }

    fn find_best_performers(scenarios: &[ScenarioSummary]) -> BestPerformers {
        let lowest_tokens = scenarios
            .iter()
            .min_by(|a, b| {
                a.avg_tokens
                    .total()
                    .partial_cmp(&b.avg_tokens.total())
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|s| s.scenario.clone())
            .unwrap_or_default();

        let lowest_cost = scenarios
            .iter()
            .min_by(|a, b| {
                a.avg_cost_usd
                    .partial_cmp(&b.avg_cost_usd)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|s| s.scenario.clone())
            .unwrap_or_default();

        let fastest_time = scenarios
            .iter()
            .min_by(|a, b| {
                a.avg_wall_time_seconds
                    .partial_cmp(&b.avg_wall_time_seconds)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .map(|s| s.scenario.clone())
            .unwrap_or_default();

        BestPerformers {
            lowest_tokens,
            lowest_cost,
            fastest_time,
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
                output_tokens: 0,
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
        assert!(delta.token_significance.is_none()); // No raw metrics provided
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

    #[test]
    fn test_comparison_with_significance() {
        let baseline_summaries = vec![make_summary("baseline", 10000, 0.50, 60.0)];
        let comparison_summaries = vec![make_summary("with-mcp", 8000, 0.40, 45.0)];

        // Create some raw metrics for significance testing
        let baseline_metrics = vec![
            make_run("baseline", 9500, 0.48),
            make_run("baseline", 10000, 0.50),
            make_run("baseline", 10500, 0.52),
        ];
        let comparison_metrics = vec![
            make_run("with-mcp", 7500, 0.38),
            make_run("with-mcp", 8000, 0.40),
            make_run("with-mcp", 8500, 0.42),
        ];

        let result = Comparison::with_significance(
            &baseline_summaries,
            &comparison_summaries,
            &baseline_metrics,
            &comparison_metrics,
        );

        let delta = &result.deltas[0];
        assert!(delta.token_significance.is_some());
        assert!(delta.cost_significance.is_some());

        // The difference should be significant given these clear differences
        let sig = delta.token_significance.as_ref().unwrap();
        assert!(sig.is_significant);
    }

    #[test]
    fn test_multi_comparison() {
        let scenarios = vec![
            make_summary("baseline", 10000, 0.50, 60.0),
            make_summary("with-mcp", 8000, 0.40, 45.0),
            make_summary("no-cache", 12000, 0.60, 90.0),
        ];

        let result = MultiComparison::new(scenarios);

        // Should have 3 pairwise comparisons (3 choose 2)
        assert_eq!(result.comparison_matrix.len(), 3);

        // Best performers
        assert_eq!(result.best.lowest_tokens, "with-mcp");
        assert_eq!(result.best.lowest_cost, "with-mcp");
        assert_eq!(result.best.fastest_time, "with-mcp");
    }
}
