//! Metrics aggregation and statistical analysis.

use std::collections::HashMap;

use super::statistics;
use super::types::{ConfidenceIntervalData, RunMetrics, ScenarioSummary, TokenMetrics, ToolCall};

/// Aggregator for combining run metrics into summaries
pub struct Aggregator;

impl Aggregator {
    /// Aggregate run metrics into scenario summaries
    pub fn aggregate(metrics: &[RunMetrics]) -> Vec<ScenarioSummary> {
        Self::aggregate_with_options(metrics, false, 0.95)
    }

    /// Aggregate run metrics with statistical analysis options
    pub fn aggregate_with_options(
        metrics: &[RunMetrics],
        include_stats: bool,
        confidence_level: f64,
    ) -> Vec<ScenarioSummary> {
        // Group by scenario
        let mut by_scenario: HashMap<String, Vec<&RunMetrics>> = HashMap::new();
        for m in metrics {
            by_scenario.entry(m.scenario.clone()).or_default().push(m);
        }

        // Aggregate each scenario
        let mut summaries: Vec<ScenarioSummary> = by_scenario
            .into_iter()
            .map(|(scenario, runs)| {
                Self::aggregate_scenario(&scenario, &runs, include_stats, confidence_level)
            })
            .collect();

        // Sort by scenario name for consistent output
        summaries.sort_by(|a, b| a.scenario.cmp(&b.scenario));

        summaries
    }

    /// Aggregate metrics for a single scenario
    fn aggregate_scenario(
        scenario: &str,
        runs: &[&RunMetrics],
        include_stats: bool,
        confidence_level: f64,
    ) -> ScenarioSummary {
        let n = runs.len() as f64;

        // Calculate averages
        let mut avg_tokens = TokenMetrics::default();
        let mut total_cost = 0.0;
        let mut total_time = 0.0;
        let mut success_count = 0;

        for run in runs {
            avg_tokens.add(&run.tokens);
            total_cost += run.cost_usd;
            total_time += run.wall_time_seconds;
            if run.success {
                success_count += 1;
            }
        }

        avg_tokens.divide(n);
        let avg_cost_usd = total_cost / n;
        let avg_wall_time_seconds = total_time / n;

        // Calculate standard deviations
        // Note: We use population stddev (dividing by n) rather than sample stddev (dividing by n-1)
        // because we're treating the benchmark runs as the complete population of interest,
        // not as a sample drawn from a larger population.
        let avg_total_tokens = avg_tokens.total() as f64;
        let mut variance_tokens = 0.0;
        let mut variance_cost = 0.0;

        for run in runs {
            let diff_tokens = run.tokens.total() as f64 - avg_total_tokens;
            variance_tokens += diff_tokens * diff_tokens;

            let diff_cost = run.cost_usd - avg_cost_usd;
            variance_cost += diff_cost * diff_cost;
        }

        let stddev_total_tokens = (variance_tokens / n).sqrt();
        let stddev_cost_usd = (variance_cost / n).sqrt();

        // Aggregate tool usage
        let tool_usage = Self::aggregate_tool_usage(runs);

        // Aggregate MCP tool usage
        let (mcp_tool_usage, mcp_used_count) = Self::aggregate_mcp_tool_usage(runs);

        // Calculate advanced statistics if requested
        let (ci_tokens, ci_cost, outlier_runs, token_distribution) =
            if include_stats && runs.len() >= 2 {
                let token_values: Vec<f64> = runs.iter().map(|r| r.tokens.total() as f64).collect();
                let cost_values: Vec<f64> = runs.iter().map(|r| r.cost_usd).collect();

                let ci_t = statistics::confidence_interval(&token_values, confidence_level);
                let ci_c = statistics::confidence_interval(&cost_values, confidence_level);
                let outliers = statistics::detect_outliers_iqr(&token_values);
                let distribution = statistics::histogram(&token_values, 10);

                (
                    Some(ConfidenceIntervalData::from(ci_t)),
                    Some(ConfidenceIntervalData::from(ci_c)),
                    outliers.outlier_indices,
                    Some(distribution),
                )
            } else {
                (None, None, Vec::new(), None)
            };

        ScenarioSummary {
            scenario: scenario.to_string(),
            run_count: runs.len(),
            avg_tokens,
            avg_cost_usd,
            avg_wall_time_seconds,
            stddev_total_tokens,
            stddev_cost_usd,
            success_rate: success_count as f64 / n,
            tool_usage,
            mcp_tool_usage,
            mcp_used_count,
            ci_tokens,
            ci_cost,
            outlier_runs,
            token_distribution,
        }
    }

    /// Aggregate tool usage across runs
    fn aggregate_tool_usage(runs: &[&RunMetrics]) -> Vec<ToolCall> {
        let mut usage: HashMap<String, u32> = HashMap::new();

        for run in runs {
            for tool in &run.tool_calls {
                *usage.entry(tool.name.clone()).or_default() += tool.count;
            }
        }

        let mut tools: Vec<ToolCall> = usage
            .into_iter()
            .map(|(name, count)| ToolCall { name, count })
            .collect();

        // Sort by usage count descending
        tools.sort_by(|a, b| b.count.cmp(&a.count));

        tools
    }

    /// Aggregate MCP tool usage across runs
    /// Returns (mcp_tool_usage, mcp_used_count)
    fn aggregate_mcp_tool_usage(runs: &[&RunMetrics]) -> (Vec<ToolCall>, usize) {
        let mut usage: HashMap<String, u32> = HashMap::new();
        let mut mcp_used_count = 0;

        for run in runs {
            if run.mcp_used {
                mcp_used_count += 1;
            }

            for tool in &run.mcp_tool_calls {
                *usage.entry(tool.name.clone()).or_default() += tool.count;
            }
        }

        let mut tools: Vec<ToolCall> = usage
            .into_iter()
            .map(|(name, count)| ToolCall { name, count })
            .collect();

        // Sort by usage count descending
        tools.sort_by(|a, b| b.count.cmp(&a.count));

        (tools, mcp_used_count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_run(scenario: &str, input: u64, output: u64, cost: f64) -> RunMetrics {
        RunMetrics {
            scenario: scenario.to_string(),
            run_number: 1,
            tokens: TokenMetrics {
                input_tokens: input,
                output_tokens: output,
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
    fn test_aggregate_single_scenario() {
        let runs = vec![
            make_run("test", 1000, 500, 0.05),
            make_run("test", 1200, 600, 0.06),
            make_run("test", 800, 400, 0.04),
        ];

        let summaries = Aggregator::aggregate(&runs);
        assert_eq!(summaries.len(), 1);

        let summary = &summaries[0];
        assert_eq!(summary.scenario, "test");
        assert_eq!(summary.run_count, 3);
        assert_eq!(summary.avg_tokens.input_tokens, 1000); // (1000+1200+800)/3
        assert_eq!(summary.avg_tokens.output_tokens, 500); // (500+600+400)/3
        assert!((summary.avg_cost_usd - 0.05).abs() < 0.001);
    }

    #[test]
    fn test_aggregate_multiple_scenarios() {
        let runs = vec![
            make_run("baseline", 1000, 500, 0.05),
            make_run("baseline", 1000, 500, 0.05),
            make_run("with-mcp", 800, 400, 0.04),
            make_run("with-mcp", 800, 400, 0.04),
        ];

        let summaries = Aggregator::aggregate(&runs);
        assert_eq!(summaries.len(), 2);

        // Summaries are sorted by name
        assert_eq!(summaries[0].scenario, "baseline");
        assert_eq!(summaries[1].scenario, "with-mcp");
    }

    #[test]
    fn test_stddev_calculation() {
        let runs = vec![
            make_run("test", 1000, 0, 0.05),
            make_run("test", 2000, 0, 0.10),
            make_run("test", 3000, 0, 0.15),
        ];

        let summaries = Aggregator::aggregate(&runs);
        let summary = &summaries[0];

        // Mean = 2000, variance = ((1000-2000)^2 + (2000-2000)^2 + (3000-2000)^2) / 3 = 666666.67
        // Stddev = sqrt(666666.67) ≈ 816.5
        assert!(summary.stddev_total_tokens > 800.0 && summary.stddev_total_tokens < 850.0);
    }
}
