//! Real-time streaming progress tracking for Claude Code output.

use crate::metrics::{ContentBlock, StreamEvent, ToolUseEvent};
use indicatif::ProgressBar;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// Live statistics from streaming output
#[derive(Debug, Clone, Default)]
pub struct StreamingStats {
    /// Total events received (valid JSON events)
    pub event_count: usize,

    /// Total lines processed (including non-JSON)
    pub lines_processed: usize,

    /// Lines that failed to parse as JSON (non-critical, expected for stderr)
    pub non_json_lines: usize,

    /// Number of assistant messages
    pub assistant_messages: usize,

    /// Tool calls by name
    pub tool_calls: HashMap<String, u32>,

    /// MCP tool calls by name (tools starting with "mcp__")
    pub mcp_tool_calls: HashMap<String, u32>,

    /// Number of errors encountered
    pub error_count: usize,

    /// Whether we've received the final result
    pub completed: bool,

    /// Last tool name used (for display)
    pub last_tool: Option<String>,
}

impl StreamingStats {
    /// Total number of tool calls
    pub fn total_tool_calls(&self) -> u32 {
        self.tool_calls.values().sum()
    }

    /// Total number of MCP tool calls
    pub fn total_mcp_calls(&self) -> u32 {
        self.mcp_tool_calls.values().sum()
    }

    /// Format a summary line for display
    pub fn format_summary(&self) -> String {
        let mcp_info = if self.total_mcp_calls() > 0 {
            format!(" | MCP: {}", self.total_mcp_calls())
        } else {
            String::new()
        };

        let last_tool = self.last_tool.as_deref().unwrap_or("");
        let tool_display = if last_tool.len() > 20 {
            format!("{}...", &last_tool[..17])
        } else {
            last_tool.to_string()
        };

        format!(
            "events: {} | tools: {}{} | {}",
            self.event_count,
            self.total_tool_calls(),
            mcp_info,
            tool_display
        )
    }
}

/// Streaming progress tracker that updates a progress bar in real-time
/// Uses synchronous Mutex to work with the callback-based streaming API
pub struct StreamingTracker {
    stats: Arc<Mutex<StreamingStats>>,
    progress_bar: Option<ProgressBar>,
}

impl StreamingTracker {
    /// Create a new streaming tracker
    pub fn new(progress_bar: Option<ProgressBar>) -> Self {
        Self {
            stats: Arc::new(Mutex::new(StreamingStats::default())),
            progress_bar,
        }
    }

    /// Get a clone of the stats Arc for reading
    pub fn stats(&self) -> Arc<Mutex<StreamingStats>> {
        Arc::clone(&self.stats)
    }

    /// Create a callback function for use with stream_logs_with_callback
    pub fn create_callback(self: &Arc<Self>) -> Box<dyn Fn(&str) + Send + Sync> {
        let tracker = Arc::clone(self);
        Box::new(move |line: &str| {
            tracker.process_line_sync(line);
        })
    }

    /// Process a single line of stream-json output (synchronous version)
    /// Handles both valid JSON events and non-JSON lines (stderr, errors, etc.)
    pub fn process_line_sync(&self, line: &str) {
        let line = line.trim();
        if line.is_empty() {
            return;
        }

        let mut stats = match self.stats.lock() {
            Ok(s) => s,
            Err(_) => return, // Mutex poisoned, skip
        };

        stats.lines_processed += 1;

        // Quick check: if it doesn't start with '{', it's not JSON
        if !line.starts_with('{') {
            stats.non_json_lines += 1;
            return;
        }

        // Try to parse as a stream event
        match serde_json::from_str::<StreamEvent>(line) {
            Ok(event) => {
                stats.event_count += 1;

                match event {
                    StreamEvent::Assistant(assistant) => {
                        stats.assistant_messages += 1;
                        // Extract tool_use from nested content blocks
                        if let Some(message) = assistant.message {
                            for content in message.content {
                                if let ContentBlock::ToolUse { name, input, .. } = content {
                                    let tool_event = ToolUseEvent { name, input };
                                    Self::record_tool_use(&mut stats, &tool_event);
                                }
                            }
                        }
                    }
                    StreamEvent::ToolUse(tool_event) => {
                        // Top-level tool_use event (for compatibility)
                        Self::record_tool_use(&mut stats, &tool_event);
                    }
                    StreamEvent::Error(_) => {
                        stats.error_count += 1;
                    }
                    StreamEvent::Result(_) => {
                        stats.completed = true;
                    }
                    _ => {}
                }

                // Update progress bar if available
                if let Some(pb) = &self.progress_bar {
                    pb.set_message(stats.format_summary());
                }
            }
            Err(_) => {
                // Failed to parse - could be malformed JSON, JS error, etc.
                // This is expected for stderr output, npm warnings, etc.
                stats.non_json_lines += 1;
            }
        }
    }

    /// Record a tool use event
    fn record_tool_use(stats: &mut StreamingStats, tool: &ToolUseEvent) {
        let name = &tool.name;
        stats.last_tool = Some(name.clone());

        // Track all tool calls
        *stats.tool_calls.entry(name.clone()).or_insert(0) += 1;

        // Track MCP tool calls separately
        if name.starts_with("mcp__") {
            *stats.mcp_tool_calls.entry(name.clone()).or_insert(0) += 1;
        }
    }

    /// Get final stats (synchronous)
    pub fn finalize(&self) -> StreamingStats {
        self.stats.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

/// Parse streaming output and track stats, returning the full output
pub fn track_streaming_output(
    output: &str,
    progress_bar: Option<ProgressBar>,
) -> (String, StreamingStats) {
    let tracker = StreamingTracker::new(progress_bar);

    for line in output.lines() {
        tracker.process_line_sync(line);
    }

    let stats = tracker.finalize();
    (output.to_string(), stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_streaming_stats_tool_tracking() {
        let tracker = StreamingTracker::new(None);

        // Simulate tool_use events
        let events = vec![
            r#"{"type": "tool_use", "name": "Read", "input": {}}"#,
            r#"{"type": "tool_use", "name": "Edit", "input": {}}"#,
            r#"{"type": "tool_use", "name": "Read", "input": {}}"#,
            r#"{"type": "tool_use", "name": "mcp__boarder__get_context", "input": {}}"#,
        ];

        for event in events {
            tracker.process_line_sync(event);
        }

        let stats = tracker.finalize();
        assert_eq!(stats.total_tool_calls(), 4);
        assert_eq!(stats.total_mcp_calls(), 1);
        assert_eq!(*stats.tool_calls.get("Read").unwrap(), 2);
        assert_eq!(*stats.tool_calls.get("Edit").unwrap(), 1);
    }

    #[test]
    #[allow(clippy::field_reassign_with_default)]
    fn test_streaming_stats_format_summary() {
        let mut stats = StreamingStats::default();
        stats.event_count = 10;
        stats.tool_calls.insert("Read".to_string(), 3);
        stats.tool_calls.insert("Edit".to_string(), 2);
        stats.last_tool = Some("Edit".to_string());

        let summary = stats.format_summary();
        assert!(summary.contains("events: 10"));
        assert!(summary.contains("tools: 5"));
        assert!(summary.contains("Edit"));
    }

    #[test]
    #[allow(clippy::field_reassign_with_default)]
    fn test_streaming_stats_mcp_display() {
        let mut stats = StreamingStats::default();
        stats.event_count = 5;
        stats.tool_calls.insert("Read".to_string(), 2);
        stats
            .tool_calls
            .insert("mcp__boarder__get_context".to_string(), 1);
        stats
            .mcp_tool_calls
            .insert("mcp__boarder__get_context".to_string(), 1);
        stats.last_tool = Some("mcp__boarder__get_context".to_string());

        let summary = stats.format_summary();
        assert!(summary.contains("MCP: 1"));
    }

    #[test]
    fn test_non_json_lines_handled() {
        let tracker = StreamingTracker::new(None);

        // Mix of valid JSON, invalid JSON, and non-JSON lines
        // Using the actual Claude Code output format with nested content blocks
        let lines = vec![
            "npm WARN deprecated package@1.0.0",
            r#"{"type": "assistant", "message": {"content": [{"type": "tool_use", "id": "toolu_01", "name": "Read", "input": {}}]}}"#,
            "Error: Something went wrong",
            r#"{"type": "system", "subtype": "init", "session_id": "test"}"#,
            "{invalid json}",
        ];

        for line in lines {
            tracker.process_line_sync(line);
        }

        let stats = tracker.finalize();
        assert_eq!(stats.lines_processed, 5);
        assert_eq!(stats.event_count, 2); // assistant and system events
        assert_eq!(stats.non_json_lines, 3); // npm warning, Error, and invalid json
        assert_eq!(stats.total_tool_calls(), 1); // tool_use extracted from assistant content
        assert_eq!(stats.assistant_messages, 1);
    }
}
