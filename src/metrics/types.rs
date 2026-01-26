//! Metric data structures.

use serde::{Deserialize, Serialize};

/// Metrics from a single benchmark run
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunMetrics {
    /// Scenario name
    pub scenario: String,

    /// Run number within the scenario
    pub run_number: u32,

    /// Token usage metrics
    pub tokens: TokenMetrics,

    /// Estimated cost in USD
    pub cost_usd: f64,

    /// Wall clock time in seconds
    pub wall_time_seconds: f64,

    /// Tool calls made during the run
    pub tool_calls: Vec<ToolCall>,

    /// MCP tool calls made during the run (tools starting with "mcp__")
    #[serde(default)]
    pub mcp_tool_calls: Vec<ToolCall>,

    /// Whether MCP tools were used at all
    #[serde(default)]
    pub mcp_used: bool,

    /// Whether the task completed successfully
    pub success: bool,

    /// Error message if failed
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Token usage metrics
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TokenMetrics {
    /// Input tokens (prompt)
    pub input_tokens: u64,

    /// Output tokens (completion)
    pub output_tokens: u64,

    /// Tokens used for cache creation
    pub cache_creation_tokens: u64,

    /// Tokens read from cache
    pub cache_read_tokens: u64,
}

impl TokenMetrics {
    /// Total tokens used
    pub fn total(&self) -> u64 {
        self.input_tokens + self.output_tokens + self.cache_creation_tokens
    }

    /// Add another TokenMetrics to this one
    pub fn add(&mut self, other: &TokenMetrics) {
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
        self.cache_creation_tokens += other.cache_creation_tokens;
        self.cache_read_tokens += other.cache_read_tokens;
    }

    /// Divide all values by a divisor
    pub fn divide(&mut self, divisor: f64) {
        self.input_tokens = (self.input_tokens as f64 / divisor) as u64;
        self.output_tokens = (self.output_tokens as f64 / divisor) as u64;
        self.cache_creation_tokens = (self.cache_creation_tokens as f64 / divisor) as u64;
        self.cache_read_tokens = (self.cache_read_tokens as f64 / divisor) as u64;
    }
}

/// A single tool call
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    /// Name of the tool
    pub name: String,

    /// Number of times this tool was called
    pub count: u32,
}

/// Aggregated summary for a scenario
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScenarioSummary {
    /// Scenario name
    pub scenario: String,

    /// Number of runs included
    pub run_count: usize,

    /// Average token usage
    pub avg_tokens: TokenMetrics,

    /// Average cost in USD
    pub avg_cost_usd: f64,

    /// Average wall time in seconds
    pub avg_wall_time_seconds: f64,

    /// Standard deviation of total tokens
    pub stddev_total_tokens: f64,

    /// Standard deviation of cost
    pub stddev_cost_usd: f64,

    /// Success rate (0.0 - 1.0)
    pub success_rate: f64,

    /// Tool usage summary
    pub tool_usage: Vec<ToolCall>,

    /// MCP tool usage summary (tools starting with "mcp__")
    #[serde(default)]
    pub mcp_tool_usage: Vec<ToolCall>,

    /// Number of runs where MCP tools were used
    #[serde(default)]
    pub mcp_used_count: usize,

    // --- Phase 3 additions (optional for backward compatibility) ---
    /// Confidence interval for total tokens
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ci_tokens: Option<ConfidenceIntervalData>,

    /// Confidence interval for cost
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ci_cost: Option<ConfidenceIntervalData>,

    /// Indices of runs detected as outliers
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outlier_runs: Vec<usize>,

    /// Token distribution data for visualization
    #[serde(skip_serializing_if = "Option::is_none")]
    pub token_distribution: Option<crate::metrics::statistics::DistributionData>,
}

/// Confidence interval data for serialization
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfidenceIntervalData {
    /// Lower bound of the interval
    pub lower: f64,
    /// Upper bound of the interval
    pub upper: f64,
    /// Confidence level (e.g., 0.95 for 95%)
    pub confidence_level: f64,
}

impl From<crate::metrics::statistics::ConfidenceInterval> for ConfidenceIntervalData {
    fn from(ci: crate::metrics::statistics::ConfidenceInterval) -> Self {
        Self {
            lower: ci.lower,
            upper: ci.upper,
            confidence_level: ci.confidence_level,
        }
    }
}

/// Extended run metrics with raw output for debugging
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtendedRunMetrics {
    /// Core metrics
    #[serde(flatten)]
    pub metrics: RunMetrics,

    /// Raw output captured from the run (optional, for debugging)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw_output: Option<String>,
}

impl From<RunMetrics> for ExtendedRunMetrics {
    fn from(metrics: RunMetrics) -> Self {
        Self {
            metrics,
            raw_output: None,
        }
    }
}

/// Claude Code JSON output format
#[derive(Debug, Deserialize)]
pub struct ClaudeCodeOutput {
    /// Session ID
    #[serde(default)]
    pub session_id: String,

    /// Result/response
    #[serde(default)]
    pub result: String,

    /// Usage statistics
    #[serde(default)]
    pub usage: Option<ClaudeUsage>,

    /// Cost breakdown
    #[serde(default)]
    pub cost: Option<ClaudeCost>,

    /// Whether completed successfully
    #[serde(default)]
    pub is_error: bool,

    /// Total duration in ms (Claude Code outputs "duration_ms")
    #[serde(default, alias = "total_duration_ms")]
    pub duration_ms: Option<u64>,

    /// Number of turns
    #[serde(default)]
    pub num_turns: Option<u32>,

    /// Tool calls made during the session
    #[serde(default)]
    pub tool_calls: Option<Vec<ClaudeToolCall>>,

    /// Alternative field name for tool calls
    #[serde(default)]
    pub tools_used: Option<Vec<ClaudeToolCall>>,
}

/// A tool call from Claude Code output
#[derive(Debug, Clone, Deserialize)]
pub struct ClaudeToolCall {
    /// Name of the tool
    #[serde(alias = "tool", alias = "tool_name")]
    pub name: String,

    /// Number of times called (if aggregated)
    #[serde(default = "default_count")]
    pub count: u32,
}

fn default_count() -> u32 {
    1
}

/// Claude usage statistics
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ClaudeUsage {
    #[serde(default)]
    pub input_tokens: u64,

    #[serde(default)]
    pub output_tokens: u64,

    #[serde(default)]
    pub cache_creation_input_tokens: u64,

    #[serde(default)]
    pub cache_read_input_tokens: u64,
}

/// Claude cost breakdown
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ClaudeCost {
    #[serde(default)]
    pub total_usd: f64,
}

// ============================================================================
// Stream-JSON (JSONL) event types for parsing Claude Code output
// ============================================================================

/// A stream-json event from Claude Code output
/// Each line in stream-json format is a separate JSON object with a "type" field
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    /// System message
    System(SystemEvent),

    /// Assistant message (contains tool_use in content array)
    Assistant(AssistantEvent),

    /// Tool use event - when Claude calls a tool (may appear at top level in some formats)
    ToolUse(ToolUseEvent),

    /// Tool result event - result from a tool call
    ToolResult(ToolResultEvent),

    /// Final result with usage stats
    Result(ResultEvent),

    /// Error event
    Error(ErrorEvent),

    /// Unknown event type - catch-all for forward compatibility
    #[serde(other)]
    Unknown,
}

/// System event
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SystemEvent {
    #[serde(default)]
    pub message: String,
}

/// Assistant message event - contains tool_use in nested content array
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AssistantEvent {
    /// The nested message object containing content blocks
    #[serde(default)]
    pub message: Option<AssistantMessage>,
}

/// The message object inside an assistant event
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AssistantMessage {
    /// Content blocks - may include text and tool_use
    #[serde(default)]
    pub content: Vec<ContentBlock>,
}

/// A content block in an assistant message
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ContentBlock {
    /// Text content
    Text {
        #[serde(default)]
        text: String,
    },
    /// Tool use content - when Claude calls a tool
    ToolUse {
        #[serde(default)]
        id: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        input: Option<serde_json::Value>,
    },
    /// Unknown content type - catch-all
    #[serde(other)]
    Unknown,
}

/// Tool use event - emitted when Claude calls a tool
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ToolUseEvent {
    /// Tool name (e.g., "Read", "Edit", "mcp__boarder__get_project_context")
    #[serde(default, alias = "tool_name")]
    pub name: String,

    /// Tool input (parameters)
    #[serde(default)]
    pub input: Option<serde_json::Value>,
}

/// Tool result event
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ToolResultEvent {
    /// Tool name
    #[serde(default, alias = "tool_name")]
    pub name: String,

    /// Whether the tool succeeded
    #[serde(default)]
    pub success: bool,
}

/// Final result event with usage statistics
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ResultEvent {
    /// Session ID
    #[serde(default)]
    pub session_id: String,

    /// Result/response text
    #[serde(default)]
    pub result: String,

    /// Usage statistics
    #[serde(default)]
    pub usage: Option<ClaudeUsage>,

    /// Cost breakdown
    #[serde(default)]
    pub cost: Option<ClaudeCost>,

    /// Alternative field for cost
    #[serde(default)]
    pub total_cost_usd: Option<f64>,

    /// Whether completed successfully
    #[serde(default)]
    pub is_error: bool,

    /// Total duration in ms (Claude Code outputs "duration_ms")
    #[serde(default, alias = "total_duration_ms")]
    pub duration_ms: Option<u64>,

    /// API duration in ms (time spent waiting for API responses)
    #[serde(default)]
    pub duration_api_ms: Option<u64>,

    /// Number of turns
    #[serde(default)]
    pub num_turns: Option<u32>,

    /// Aggregated tool calls (may be provided in result)
    #[serde(default)]
    pub tool_calls: Option<Vec<ClaudeToolCall>>,

    /// Alternative field name for tool calls
    #[serde(default)]
    pub tools_used: Option<Vec<ClaudeToolCall>>,
}

/// Error event
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ErrorEvent {
    #[serde(default)]
    pub message: String,
}
