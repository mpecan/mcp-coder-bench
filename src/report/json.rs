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
