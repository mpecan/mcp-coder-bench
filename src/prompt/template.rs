//! Prompt template with variable substitution.

use anyhow::{Context, Result};
use regex::Regex;
use std::collections::HashMap;
use std::path::Path;

/// A prompt template that supports variable substitution
#[derive(Debug, Clone)]
pub struct PromptTemplate {
    content: String,
}

impl PromptTemplate {
    /// Load a prompt template from a file
    pub async fn load(path: &Path) -> Result<Self> {
        let content = tokio::fs::read_to_string(path)
            .await
            .with_context(|| format!("Failed to read prompt file: {:?}", path))?;
        Ok(Self { content })
    }

    /// Create a prompt template from a string
    pub fn from_string(content: String) -> Self {
        Self { content }
    }

    /// Render the template by replacing {{variable}} placeholders with values
    pub fn render(&self, vars: &HashMap<String, String>) -> String {
        let mut result = self.content.clone();

        // Replace {{variable}} patterns with their values
        let re = Regex::new(r"\{\{(\w+)\}\}").expect("Invalid regex");

        result = re
            .replace_all(&result, |caps: &regex::Captures| {
                let var_name = &caps[1];
                vars.get(var_name)
                    .cloned()
                    .unwrap_or_else(|| format!("{{{{{}}}}}", var_name))
            })
            .to_string();

        result
    }

    /// Build standard variables for a benchmark run
    pub fn build_variables(
        scenario_name: &str,
        run_number: u32,
        workspace: &Path,
    ) -> HashMap<String, String> {
        let mut vars = HashMap::new();
        vars.insert("scenario_name".to_string(), scenario_name.to_string());
        vars.insert("run_number".to_string(), run_number.to_string());
        vars.insert("workspace".to_string(), workspace.display().to_string());
        vars
    }

    /// Get the raw content without substitution
    pub fn raw_content(&self) -> &str {
        &self.content
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_render_with_variables() {
        let template = PromptTemplate::from_string(
            "Running scenario {{scenario_name}}, run #{{run_number}} in {{workspace}}".to_string(),
        );

        let mut vars = HashMap::new();
        vars.insert("scenario_name".to_string(), "baseline".to_string());
        vars.insert("run_number".to_string(), "3".to_string());
        vars.insert("workspace".to_string(), "/tmp/test".to_string());

        let result = template.render(&vars);
        assert_eq!(result, "Running scenario baseline, run #3 in /tmp/test");
    }

    #[test]
    fn test_render_missing_variable() {
        let template =
            PromptTemplate::from_string("Hello {{name}}, your value is {{unknown}}".to_string());

        let mut vars = HashMap::new();
        vars.insert("name".to_string(), "world".to_string());

        let result = template.render(&vars);
        assert_eq!(result, "Hello world, your value is {{unknown}}");
    }

    #[test]
    fn test_render_no_variables() {
        let template = PromptTemplate::from_string("No variables here".to_string());

        let vars = HashMap::new();
        let result = template.render(&vars);
        assert_eq!(result, "No variables here");
    }

    #[test]
    fn test_build_variables() {
        let vars = PromptTemplate::build_variables("test-scenario", 5, Path::new("/workspace"));
        assert_eq!(
            vars.get("scenario_name"),
            Some(&"test-scenario".to_string())
        );
        assert_eq!(vars.get("run_number"), Some(&"5".to_string()));
        assert_eq!(vars.get("workspace"), Some(&"/workspace".to_string()));
    }
}
