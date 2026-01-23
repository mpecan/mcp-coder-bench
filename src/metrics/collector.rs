//! Metrics collection from Claude Code output.

use anyhow::{Context, Result};
use regex::Regex;

use std::collections::HashMap;

use super::types::{ClaudeCodeOutput, ExtendedRunMetrics, RunMetrics, TokenMetrics, ToolCall};
use crate::config::Scenario;

/// Collector for parsing Claude Code output
pub struct MetricsCollector;

impl MetricsCollector {
    /// Parse Claude Code JSON output into metrics
    pub fn parse_output(
        raw_output: &str,
        scenario: &Scenario,
        run_number: u32,
    ) -> Result<RunMetrics> {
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
            if trimmed.starts_with('{')
                && trimmed.ends_with('}')
                && let Ok(output) = serde_json::from_str::<ClaudeCodeOutput>(trimmed)
                && output.usage.is_some()
            {
                return Ok(output);
            }
        }

        // Try parsing the entire output as a single JSON object
        serde_json::from_str(raw_output).context("Failed to parse JSON output")
    }

    /// Convert Claude output to RunMetrics
    fn from_claude_output(
        output: ClaudeCodeOutput,
        scenario: &Scenario,
        run_number: u32,
    ) -> RunMetrics {
        // Parse tool calls first while output is still borrowed
        let tool_calls = Self::parse_tool_calls(&output);

        let usage = output.usage.unwrap_or_default();

        let tokens = TokenMetrics {
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
            cache_creation_tokens: usage.cache_creation_input_tokens,
            cache_read_tokens: usage.cache_read_input_tokens,
        };

        let cost_usd = output
            .cost
            .as_ref()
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
            tool_calls,
            success: !output.is_error,
            error: if output.is_error {
                Some("Task failed".to_string())
            } else {
                None
            },
        }
    }

    /// Parse tool calls from Claude Code output
    fn parse_tool_calls(output: &ClaudeCodeOutput) -> Vec<ToolCall> {
        // Try to get tool calls from either field
        let raw_calls = output.tool_calls.as_ref().or(output.tools_used.as_ref());

        let Some(calls) = raw_calls else {
            return Vec::new();
        };

        // Aggregate tool calls by name
        let mut tool_counts: HashMap<String, u32> = HashMap::new();
        for call in calls {
            *tool_counts.entry(call.name.clone()).or_insert(0) += call.count;
        }

        // Convert to sorted Vec<ToolCall>
        let mut tool_calls: Vec<ToolCall> = tool_counts
            .into_iter()
            .map(|(name, count)| ToolCall { name, count })
            .collect();

        // Sort by count descending, then by name
        tool_calls.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));

        tool_calls
    }

    /// Parse text output using regex patterns
    fn parse_text_output(
        raw_output: &str,
        scenario: &Scenario,
        run_number: u32,
    ) -> Result<RunMetrics> {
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

        let cache_create_re =
            Regex::new(r"(?i)cache[_\s]?creation[_\s]?(?:input[_\s]?)?tokens[:\s]+(\d+)")?;
        if let Some(cap) = cache_create_re.captures(raw_output) {
            tokens.cache_creation_tokens = cap[1].parse().unwrap_or(0);
        }

        let cache_read_re =
            Regex::new(r"(?i)cache[_\s]?read[_\s]?(?:input[_\s]?)?tokens[:\s]+(\d+)")?;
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
        let duration_re =
            Regex::new(r"(?i)(?:duration|time)[:\s]+(\d+\.?\d*)\s*s|(\d+\.?\d*)\s*seconds")?;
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

        // Parse tool calls from text output
        let tool_calls = Self::parse_tool_calls_from_text(raw_output);

        Ok(RunMetrics {
            scenario: scenario.name.clone(),
            run_number,
            tokens,
            cost_usd,
            wall_time_seconds,
            tool_calls,
            success,
            error: if success {
                None
            } else {
                Some("Errors detected in output".to_string())
            },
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

    /// Parse tool calls from text output using regex patterns
    fn parse_tool_calls_from_text(raw_output: &str) -> Vec<ToolCall> {
        let mut tool_counts: HashMap<String, u32> = HashMap::new();

        // Pattern 1: "Tool: ToolName" or "tool: tool_name"
        let tool_pattern =
            Regex::new(r"(?i)(?:tool|using|called|invoking)[:\s]+([A-Za-z_][A-Za-z0-9_]*)").ok();
        if let Some(re) = tool_pattern {
            for cap in re.captures_iter(raw_output) {
                if let Some(name) = cap.get(1) {
                    *tool_counts.entry(name.as_str().to_string()).or_insert(0) += 1;
                }
            }
        }

        // Pattern 2: "Read(file)" or "Edit(file)" style tool calls
        let fn_pattern = Regex::new(
            r"\b(Read|Write|Edit|Bash|Glob|Grep|Task|WebFetch|WebSearch|LSP|NotebookEdit)\s*\(",
        )
        .ok();
        if let Some(re) = fn_pattern {
            for cap in re.captures_iter(raw_output) {
                if let Some(name) = cap.get(1) {
                    *tool_counts.entry(name.as_str().to_string()).or_insert(0) += 1;
                }
            }
        }

        // Convert to sorted Vec<ToolCall>
        let mut tool_calls: Vec<ToolCall> = tool_counts
            .into_iter()
            .map(|(name, count)| ToolCall { name, count })
            .collect();

        // Sort by count descending, then by name
        tool_calls.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));

        tool_calls
    }

    /// Parse output and return extended metrics with raw output
    pub fn parse_output_extended(
        raw_output: &str,
        scenario: &Scenario,
        run_number: u32,
        include_raw: bool,
    ) -> Result<ExtendedRunMetrics> {
        let metrics = Self::parse_output(raw_output, scenario, run_number)?;
        Ok(ExtendedRunMetrics {
            metrics,
            raw_output: if include_raw {
                Some(raw_output.to_string())
            } else {
                None
            },
        })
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

    #[test]
    fn test_parse_tool_calls_from_json() {
        let json = r#"{"usage": {"input_tokens": 1000, "output_tokens": 500}, "tool_calls": [{"name": "Read", "count": 5}, {"name": "Edit", "count": 3}], "is_error": false}"#;
        let metrics = MetricsCollector::parse_output(json, &test_scenario(), 1).unwrap();

        assert_eq!(metrics.tool_calls.len(), 2);
        // Should be sorted by count descending
        assert_eq!(metrics.tool_calls[0].name, "Read");
        assert_eq!(metrics.tool_calls[0].count, 5);
        assert_eq!(metrics.tool_calls[1].name, "Edit");
        assert_eq!(metrics.tool_calls[1].count, 3);
    }

    #[test]
    fn test_parse_tool_calls_from_text() {
        let text = "Using: Read\nTool: Edit\nRead(file.rs)\nRead(other.rs)\nBash(ls)";
        let tool_calls = MetricsCollector::parse_tool_calls_from_text(text);

        // Should find Read (3 times), Edit (1 time), Bash (1 time)
        assert!(tool_calls.iter().any(|t| t.name == "Read" && t.count >= 2));
        assert!(tool_calls.iter().any(|t| t.name == "Edit"));
        assert!(tool_calls.iter().any(|t| t.name == "Bash"));
    }
}
