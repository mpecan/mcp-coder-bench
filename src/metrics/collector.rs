//! Metrics collection from Claude Code output.

use anyhow::{Context, Result};
use regex::Regex;

use super::types::{ClaudeCodeOutput, RunMetrics, TokenMetrics};
use crate::config::Scenario;

/// Collector for parsing Claude Code output
pub struct MetricsCollector;

impl MetricsCollector {
    /// Parse Claude Code JSON output into metrics
    pub fn parse_output(raw_output: &str, scenario: &Scenario, run_number: u32) -> Result<RunMetrics> {
        // Try to parse as JSON
        if let Ok(output) = Self::parse_json_output(raw_output) {
            return Ok(Self::from_claude_output(output, scenario, run_number));
        }

        // Fall back to regex parsing for text output
        Self::parse_text_output(raw_output, scenario, run_number)
    }

    /// Parse JSON formatted output
    fn parse_json_output(raw_output: &str) -> Result<ClaudeCodeOutput> {
        // Claude Code may output multiple JSON objects, find the final summary
        let lines: Vec<&str> = raw_output.lines().collect();

        // Look for the final JSON object (usually the summary)
        for line in lines.iter().rev() {
            let trimmed = line.trim();
            if trimmed.starts_with('{') && trimmed.ends_with('}') {
                if let Ok(output) = serde_json::from_str::<ClaudeCodeOutput>(trimmed) {
                    if output.usage.is_some() {
                        return Ok(output);
                    }
                }
            }
        }

        // Try parsing the entire output as a single JSON object
        serde_json::from_str(raw_output).context("Failed to parse JSON output")
    }

    /// Convert Claude output to RunMetrics
    fn from_claude_output(output: ClaudeCodeOutput, scenario: &Scenario, run_number: u32) -> RunMetrics {
        let usage = output.usage.unwrap_or_default();

        let tokens = TokenMetrics {
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
            cache_creation_tokens: usage.cache_creation_input_tokens,
            cache_read_tokens: usage.cache_read_input_tokens,
        };

        let cost_usd = output
            .cost
            .map(|c| c.total_usd)
            .unwrap_or_else(|| Self::estimate_cost(&tokens));

        let wall_time_seconds = output
            .total_duration_ms
            .map(|ms| ms as f64 / 1000.0)
            .unwrap_or(0.0);

        RunMetrics {
            scenario: scenario.name.clone(),
            run_number,
            tokens,
            cost_usd,
            wall_time_seconds,
            tool_calls: Vec::new(), // TODO: Parse tool calls from output
            success: !output.is_error,
            error: if output.is_error {
                Some("Task failed".to_string())
            } else {
                None
            },
        }
    }

    /// Parse text output using regex patterns
    fn parse_text_output(raw_output: &str, scenario: &Scenario, run_number: u32) -> Result<RunMetrics> {
        let mut tokens = TokenMetrics::default();
        let mut cost_usd = 0.0;
        let mut wall_time_seconds = 0.0;
        let mut success = true;

        // Parse token counts
        // Pattern: "Input tokens: 1234" or "input_tokens: 1234"
        let input_re = Regex::new(r"(?i)input[_\s]?tokens[:\s]+(\d+)")?;
        if let Some(cap) = input_re.captures(raw_output) {
            tokens.input_tokens = cap[1].parse().unwrap_or(0);
        }

        let output_re = Regex::new(r"(?i)output[_\s]?tokens[:\s]+(\d+)")?;
        if let Some(cap) = output_re.captures(raw_output) {
            tokens.output_tokens = cap[1].parse().unwrap_or(0);
        }

        let cache_create_re = Regex::new(r"(?i)cache[_\s]?creation[_\s]?(?:input[_\s]?)?tokens[:\s]+(\d+)")?;
        if let Some(cap) = cache_create_re.captures(raw_output) {
            tokens.cache_creation_tokens = cap[1].parse().unwrap_or(0);
        }

        let cache_read_re = Regex::new(r"(?i)cache[_\s]?read[_\s]?(?:input[_\s]?)?tokens[:\s]+(\d+)")?;
        if let Some(cap) = cache_read_re.captures(raw_output) {
            tokens.cache_read_tokens = cap[1].parse().unwrap_or(0);
        }

        // Parse cost
        // Pattern: "$1.23" or "cost: $1.23" or "1.23 USD"
        let cost_re = Regex::new(r"\$(\d+\.?\d*)|(\d+\.?\d*)\s*USD")?;
        if let Some(cap) = cost_re.captures(raw_output) {
            let value = cap.get(1).or_else(|| cap.get(2));
            if let Some(m) = value {
                cost_usd = m.as_str().parse().unwrap_or(0.0);
            }
        }

        // Parse duration
        // Pattern: "Duration: 123.4s" or "123.4 seconds"
        let duration_re = Regex::new(r"(?i)(?:duration|time)[:\s]+(\d+\.?\d*)\s*s|(\d+\.?\d*)\s*seconds")?;
        if let Some(cap) = duration_re.captures(raw_output) {
            let value = cap.get(1).or_else(|| cap.get(2));
            if let Some(m) = value {
                wall_time_seconds = m.as_str().parse().unwrap_or(0.0);
            }
        }

        // Check for error indicators
        let error_re = Regex::new(r"(?i)(error|failed|exception|abort)")?;
        if error_re.is_match(raw_output) {
            // Additional check to avoid false positives
            let success_re = Regex::new(r"(?i)(success|completed|finished)")?;
            if !success_re.is_match(raw_output) {
                success = false;
            }
        }

        // If no cost found, estimate from tokens
        if cost_usd == 0.0 && tokens.total() > 0 {
            cost_usd = Self::estimate_cost(&tokens);
        }

        Ok(RunMetrics {
            scenario: scenario.name.clone(),
            run_number,
            tokens,
            cost_usd,
            wall_time_seconds,
            tool_calls: Vec::new(),
            success,
            error: if success { None } else { Some("Errors detected in output".to_string()) },
        })
    }

    /// Estimate cost based on token counts (Claude pricing)
    fn estimate_cost(tokens: &TokenMetrics) -> f64 {
        // Claude 3.5 Sonnet pricing (as of 2024)
        // Input: $3 per 1M tokens
        // Output: $15 per 1M tokens
        // Cache creation: $3.75 per 1M tokens
        // Cache read: $0.30 per 1M tokens
        const INPUT_RATE: f64 = 3.0 / 1_000_000.0;
        const OUTPUT_RATE: f64 = 15.0 / 1_000_000.0;
        const CACHE_CREATE_RATE: f64 = 3.75 / 1_000_000.0;
        const CACHE_READ_RATE: f64 = 0.30 / 1_000_000.0;

        (tokens.input_tokens as f64 * INPUT_RATE)
            + (tokens.output_tokens as f64 * OUTPUT_RATE)
            + (tokens.cache_creation_tokens as f64 * CACHE_CREATE_RATE)
            + (tokens.cache_read_tokens as f64 * CACHE_READ_RATE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_scenario() -> Scenario {
        Scenario {
            name: "test".to_string(),
            description: "Test scenario".to_string(),
            mcp_config: Default::default(),
            env: Default::default(),
        }
    }

    #[test]
    fn test_parse_json_output() {
        let json = r#"{"usage": {"input_tokens": 1000, "output_tokens": 500}, "cost": {"total_usd": 0.05}, "is_error": false}"#;
        let metrics = MetricsCollector::parse_output(json, &test_scenario(), 1).unwrap();

        assert_eq!(metrics.tokens.input_tokens, 1000);
        assert_eq!(metrics.tokens.output_tokens, 500);
        assert!((metrics.cost_usd - 0.05).abs() < 0.001);
        assert!(metrics.success);
    }

    #[test]
    fn test_parse_text_output() {
        let text = "Input tokens: 2000\nOutput tokens: 800\nCost: $0.10\nDuration: 45.5s";
        let metrics = MetricsCollector::parse_output(text, &test_scenario(), 1).unwrap();

        assert_eq!(metrics.tokens.input_tokens, 2000);
        assert_eq!(metrics.tokens.output_tokens, 800);
        assert!((metrics.cost_usd - 0.10).abs() < 0.001);
        assert!((metrics.wall_time_seconds - 45.5).abs() < 0.1);
    }

    #[test]
    fn test_estimate_cost() {
        let tokens = TokenMetrics {
            input_tokens: 1_000_000,
            output_tokens: 100_000,
            cache_creation_tokens: 0,
            cache_read_tokens: 0,
        };

        let cost = MetricsCollector::estimate_cost(&tokens);
        // Expected: $3 (input) + $1.50 (output) = $4.50
        assert!((cost - 4.5).abs() < 0.01);
    }
}
