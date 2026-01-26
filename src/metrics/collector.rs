//! Metrics collection from Claude Code output.

use anyhow::{Context, Result};
use regex::Regex;
use tracing::debug;

use std::collections::HashMap;

use super::types::{
    ClaudeCodeOutput, ContentBlock, ExtendedRunMetrics, ResultEvent, RunMetrics, StreamEvent,
    TokenMetrics, ToolCall, ToolUseEvent,
};
use crate::config::Scenario;

/// Collector for parsing Claude Code output
pub struct MetricsCollector;

impl MetricsCollector {
    /// Parse Claude Code output into metrics
    /// Supports both stream-json (JSONL) and single JSON formats
    pub fn parse_output(
        raw_output: &str,
        scenario: &Scenario,
        run_number: u32,
    ) -> Result<RunMetrics> {
        // Try to parse as stream-json (JSONL) first - this is the new format
        if let Ok(metrics) = Self::parse_stream_json(raw_output, scenario, run_number) {
            return Ok(metrics);
        }

        // Try to parse as single JSON object (legacy format)
        if let Ok(output) = Self::parse_json_output(raw_output) {
            return Ok(Self::from_claude_output(
                output,
                scenario,
                run_number,
                Vec::new(),
            ));
        }

        // Fall back to regex parsing for text output
        Self::parse_text_output(raw_output, scenario, run_number)
    }

    /// Parse stream-json (JSONL) formatted output
    /// Each line is a separate JSON event with a "type" field
    fn parse_stream_json(
        raw_output: &str,
        scenario: &Scenario,
        run_number: u32,
    ) -> Result<RunMetrics> {
        let mut tool_use_events: Vec<ToolUseEvent> = Vec::new();
        let mut result_event: Option<ResultEvent> = None;
        let mut has_stream_events = false;

        for line in raw_output.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || !trimmed.starts_with('{') {
                continue;
            }

            // Try to parse as a stream event
            if let Ok(event) = serde_json::from_str::<StreamEvent>(trimmed) {
                has_stream_events = true;
                match event {
                    StreamEvent::ToolUse(tool_use) => {
                        // Top-level tool_use event (for compatibility)
                        debug!(tool_name = %tool_use.name, "Captured top-level tool_use event");
                        tool_use_events.push(tool_use);
                    }
                    StreamEvent::Assistant(assistant) => {
                        // Extract tool_use from nested content blocks
                        if let Some(message) = assistant.message {
                            for content in message.content {
                                if let ContentBlock::ToolUse { name, input, .. } = content {
                                    debug!(tool_name = %name, "Captured tool_use from assistant content");
                                    tool_use_events.push(ToolUseEvent { name, input });
                                }
                            }
                        }
                    }
                    StreamEvent::Result(result) => {
                        debug!("Captured result event");
                        result_event = Some(result);
                    }
                    _ => {}
                }
            }
        }

        // If we didn't find any stream events, this isn't stream-json format
        if !has_stream_events {
            anyhow::bail!("No stream events found");
        }

        // Extract the result event (required for metrics)
        let result = result_event.context("No result event found in stream-json output")?;

        // Convert to RunMetrics
        Ok(Self::from_result_event(
            result,
            scenario,
            run_number,
            tool_use_events,
        ))
    }

    /// Convert a ResultEvent and tool_use events to RunMetrics
    fn from_result_event(
        result: ResultEvent,
        scenario: &Scenario,
        run_number: u32,
        tool_use_events: Vec<ToolUseEvent>,
    ) -> RunMetrics {
        let usage = result.usage.unwrap_or_default();

        let tokens = TokenMetrics {
            input_tokens: usage.input_tokens,
            output_tokens: usage.output_tokens,
            cache_creation_tokens: usage.cache_creation_input_tokens,
            cache_read_tokens: usage.cache_read_input_tokens,
        };

        // Get cost from result (try both fields)
        let cost_usd = result
            .total_cost_usd
            .or_else(|| result.cost.as_ref().map(|c| c.total_usd))
            .unwrap_or_else(|| Self::estimate_cost(&tokens));

        let wall_time_seconds = result
            .duration_ms
            .map(|ms| ms as f64 / 1000.0)
            .unwrap_or(0.0);

        // Aggregate tool calls from stream events
        let (tool_calls, mcp_tool_calls) = Self::aggregate_tool_use_events(&tool_use_events);
        let mcp_used = !mcp_tool_calls.is_empty();

        debug!(
            total_tools = tool_calls.len(),
            mcp_tools = mcp_tool_calls.len(),
            mcp_used = mcp_used,
            "Aggregated tool calls"
        );

        RunMetrics {
            scenario: scenario.name.clone(),
            run_number,
            tokens,
            cost_usd,
            wall_time_seconds,
            tool_calls,
            mcp_tool_calls,
            mcp_used,
            success: !result.is_error,
            error: if result.is_error {
                Some("Task failed".to_string())
            } else {
                None
            },
        }
    }

    /// Aggregate tool_use events into tool call counts
    /// Returns (all_tool_calls, mcp_tool_calls)
    fn aggregate_tool_use_events(events: &[ToolUseEvent]) -> (Vec<ToolCall>, Vec<ToolCall>) {
        let mut all_counts: HashMap<String, u32> = HashMap::new();
        let mut mcp_counts: HashMap<String, u32> = HashMap::new();

        for event in events {
            if event.name.is_empty() {
                continue;
            }

            *all_counts.entry(event.name.clone()).or_insert(0) += 1;

            // MCP tools start with "mcp__"
            if event.name.starts_with("mcp__") {
                *mcp_counts.entry(event.name.clone()).or_insert(0) += 1;
            }
        }

        let all_tool_calls = Self::counts_to_sorted_vec(all_counts);
        let mcp_tool_calls = Self::counts_to_sorted_vec(mcp_counts);

        (all_tool_calls, mcp_tool_calls)
    }

    /// Convert a HashMap of counts to a sorted Vec<ToolCall>
    fn counts_to_sorted_vec(counts: HashMap<String, u32>) -> Vec<ToolCall> {
        let mut tool_calls: Vec<ToolCall> = counts
            .into_iter()
            .map(|(name, count)| ToolCall { name, count })
            .collect();

        // Sort by count descending, then by name
        tool_calls.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));

        tool_calls
    }

    /// Parse single JSON formatted output (legacy format)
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

    /// Convert Claude output to RunMetrics (legacy format)
    fn from_claude_output(
        output: ClaudeCodeOutput,
        scenario: &Scenario,
        run_number: u32,
        tool_use_events: Vec<ToolUseEvent>,
    ) -> RunMetrics {
        // Parse tool calls from both the output and any stream events
        let (mut tool_calls, mcp_tool_calls) = if !tool_use_events.is_empty() {
            Self::aggregate_tool_use_events(&tool_use_events)
        } else {
            (Self::parse_tool_calls(&output), Vec::new())
        };

        // If we got tool calls from the output, merge them
        if tool_use_events.is_empty() {
            tool_calls = Self::parse_tool_calls(&output);
        }

        let mcp_used = !mcp_tool_calls.is_empty();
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
            .duration_ms
            .map(|ms| ms as f64 / 1000.0)
            .unwrap_or(0.0);

        RunMetrics {
            scenario: scenario.name.clone(),
            run_number,
            tokens,
            cost_usd,
            wall_time_seconds,
            tool_calls,
            mcp_tool_calls,
            mcp_used,
            success: !output.is_error,
            error: if output.is_error {
                Some("Task failed".to_string())
            } else {
                None
            },
        }
    }

    /// Parse tool calls from Claude Code output (legacy format)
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

        Self::counts_to_sorted_vec(tool_counts)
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
        let (tool_calls, mcp_tool_calls) = Self::parse_tool_calls_from_text(raw_output);
        let mcp_used = !mcp_tool_calls.is_empty();

        Ok(RunMetrics {
            scenario: scenario.name.clone(),
            run_number,
            tokens,
            cost_usd,
            wall_time_seconds,
            tool_calls,
            mcp_tool_calls,
            mcp_used,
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
    /// Returns (all_tool_calls, mcp_tool_calls)
    fn parse_tool_calls_from_text(raw_output: &str) -> (Vec<ToolCall>, Vec<ToolCall>) {
        let mut all_counts: HashMap<String, u32> = HashMap::new();
        let mut mcp_counts: HashMap<String, u32> = HashMap::new();

        // Pattern 1: "Tool: ToolName" or "tool: tool_name"
        let tool_pattern =
            Regex::new(r"(?i)(?:tool|using|called|invoking)[:\s]+([A-Za-z_][A-Za-z0-9_]*)").ok();
        if let Some(re) = tool_pattern {
            for cap in re.captures_iter(raw_output) {
                if let Some(name) = cap.get(1) {
                    let tool_name = name.as_str().to_string();
                    *all_counts.entry(tool_name.clone()).or_insert(0) += 1;
                    if tool_name.starts_with("mcp__") {
                        *mcp_counts.entry(tool_name).or_insert(0) += 1;
                    }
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
                    *all_counts.entry(name.as_str().to_string()).or_insert(0) += 1;
                    // Standard Claude tools don't start with mcp__
                }
            }
        }

        // Pattern 3: MCP tool calls like "mcp__boarder__get_context"
        let mcp_pattern = Regex::new(r"\b(mcp__[a-zA-Z0-9_]+)").ok();
        if let Some(re) = mcp_pattern {
            for cap in re.captures_iter(raw_output) {
                if let Some(name) = cap.get(1) {
                    let tool_name = name.as_str().to_string();
                    *all_counts.entry(tool_name.clone()).or_insert(0) += 1;
                    *mcp_counts.entry(tool_name).or_insert(0) += 1;
                }
            }
        }

        let all_tool_calls = Self::counts_to_sorted_vec(all_counts);
        let mcp_tool_calls = Self::counts_to_sorted_vec(mcp_counts);

        (all_tool_calls, mcp_tool_calls)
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
        let (tool_calls, mcp_tool_calls) = MetricsCollector::parse_tool_calls_from_text(text);

        // Should find Read (3 times), Edit (1 time), Bash (1 time)
        assert!(tool_calls.iter().any(|t| t.name == "Read" && t.count >= 2));
        assert!(tool_calls.iter().any(|t| t.name == "Edit"));
        assert!(tool_calls.iter().any(|t| t.name == "Bash"));
        // No MCP tools in this text
        assert!(mcp_tool_calls.is_empty());
    }

    #[test]
    fn test_parse_mcp_tool_calls() {
        let text = "Tool: mcp__boarder__get_context\nUsing: Read\nmcp__boarder__analyze called";
        let (tool_calls, mcp_tool_calls) = MetricsCollector::parse_tool_calls_from_text(text);

        // Should find MCP tools
        assert!(
            mcp_tool_calls
                .iter()
                .any(|t| t.name.starts_with("mcp__boarder__"))
        );
        // All tools should include both regular and MCP tools
        assert!(tool_calls.len() >= mcp_tool_calls.len());
    }

    #[test]
    fn test_parse_stream_json() {
        // Test the actual Claude Code output format with nested assistant content blocks
        let stream_json = r#"{"type":"system","subtype":"init","session_id":"test-session","tools":["Read","Edit","mcp__boarder__get_context"]}
{"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_01","name":"Read","input":{"file_path":"/workspace/file.rs"}}]}}
{"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_02","name":"mcp__boarder__get_context","input":{}}]}}
{"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_03","name":"Edit","input":{"file_path":"/workspace/file.rs"}}]}}
{"type":"result","usage":{"input_tokens":1000,"output_tokens":500},"total_cost_usd":0.05,"is_error":false}"#;

        let metrics = MetricsCollector::parse_output(stream_json, &test_scenario(), 1).unwrap();

        // Should have parsed tool calls from nested content blocks
        assert!(metrics.tool_calls.iter().any(|t| t.name == "Read"));
        assert!(metrics.tool_calls.iter().any(|t| t.name == "Edit"));

        // Should have detected MCP usage
        assert!(metrics.mcp_used);
        assert!(
            metrics
                .mcp_tool_calls
                .iter()
                .any(|t| t.name == "mcp__boarder__get_context")
        );

        // Should have correct token counts
        assert_eq!(metrics.tokens.input_tokens, 1000);
        assert_eq!(metrics.tokens.output_tokens, 500);
    }

    #[test]
    fn test_parse_stream_json_real_format() {
        // Test with a more realistic format matching actual Claude Code output
        let stream_json = r#"{"type":"system","subtype":"init","cwd":"/workspace","session_id":"test","tools":["Read","Edit","mcp__boarder__cut_from_source"]}
{"type":"assistant","message":{"model":"claude-sonnet-4-5-20250929","type":"message","role":"assistant","content":[{"type":"tool_use","id":"toolu_01MTd","name":"Read","input":{"file_path":"/workspace/src/app.js"}}],"usage":{"input_tokens":1,"output_tokens":8}}}
{"type":"assistant","message":{"model":"claude-sonnet-4-5-20250929","type":"message","role":"assistant","content":[{"type":"tool_use","id":"toolu_019dW","name":"mcp__boarder__cut_from_source","input":{"file_path":"/workspace/src/app.js","start_line":1,"end_line":100}}],"usage":{"input_tokens":4,"output_tokens":32}}}
{"type":"result","session_id":"test","usage":{"input_tokens":100,"output_tokens":200,"cache_creation_input_tokens":50,"cache_read_input_tokens":1000},"total_cost_usd":0.123,"is_error":false}"#;

        let metrics = MetricsCollector::parse_output(stream_json, &test_scenario(), 1).unwrap();

        // Should have parsed tool calls
        assert_eq!(metrics.tool_calls.len(), 2);
        assert!(metrics.tool_calls.iter().any(|t| t.name == "Read"));
        assert!(
            metrics
                .tool_calls
                .iter()
                .any(|t| t.name == "mcp__boarder__cut_from_source")
        );

        // Should have detected MCP usage
        assert!(metrics.mcp_used);
        assert_eq!(metrics.mcp_tool_calls.len(), 1);
        assert_eq!(
            metrics.mcp_tool_calls[0].name,
            "mcp__boarder__cut_from_source"
        );

        // Should have correct token counts from result event
        assert_eq!(metrics.tokens.input_tokens, 100);
        assert_eq!(metrics.tokens.output_tokens, 200);
        assert_eq!(metrics.tokens.cache_creation_tokens, 50);
        assert_eq!(metrics.tokens.cache_read_tokens, 1000);
        assert!((metrics.cost_usd - 0.123).abs() < 0.001);
    }

    #[test]
    fn test_parse_stream_json_with_duration() {
        // Test parsing duration_ms field (actual Claude Code output format)
        let stream_json = r#"{"type":"system","subtype":"init","session_id":"test","tools":["Read"]}
{"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_01","name":"Read","input":{"file_path":"/test.rs"}}]}}
{"type":"result","session_id":"test","usage":{"input_tokens":100,"output_tokens":200,"cache_creation_input_tokens":50,"cache_read_input_tokens":1000},"total_cost_usd":0.123,"is_error":false,"duration_ms":305379,"duration_api_ms":302886,"num_turns":46}"#;

        let metrics = MetricsCollector::parse_output(stream_json, &test_scenario(), 1).unwrap();

        // Should have parsed duration_ms into wall_time_seconds
        assert!((metrics.wall_time_seconds - 305.379).abs() < 0.001);
    }

    #[test]
    fn test_parse_stream_json_with_legacy_total_duration() {
        // Test parsing total_duration_ms field (legacy format, should still work via alias)
        let stream_json = r#"{"type":"system","subtype":"init","session_id":"test","tools":["Read"]}
{"type":"assistant","message":{"content":[{"type":"tool_use","id":"toolu_01","name":"Read","input":{"file_path":"/test.rs"}}]}}
{"type":"result","session_id":"test","usage":{"input_tokens":100,"output_tokens":200},"total_cost_usd":0.05,"is_error":false,"total_duration_ms":120000}"#;

        let metrics = MetricsCollector::parse_output(stream_json, &test_scenario(), 1).unwrap();

        // Should have parsed total_duration_ms via alias into wall_time_seconds
        assert!((metrics.wall_time_seconds - 120.0).abs() < 0.001);
    }
}
