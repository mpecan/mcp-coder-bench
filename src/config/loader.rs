//! Configuration file loading.

use anyhow::{Context, Result};
use std::path::Path;

use super::BenchmarkConfig;

/// Configuration loader with validation
pub struct ConfigLoader;

impl ConfigLoader {
    /// Load and validate configuration from a file
    pub fn load(path: &Path) -> Result<BenchmarkConfig> {
        let content = std::fs::read_to_string(path)
            .with_context(|| format!("Failed to read config file: {:?}", path))?;

        let config: BenchmarkConfig = serde_yaml::from_str(&content)
            .with_context(|| format!("Failed to parse config file: {:?}", path))?;

        Self::validate(&config)?;

        Ok(config)
    }

    /// Validate configuration
    fn validate(config: &BenchmarkConfig) -> Result<()> {
        // Check for at least one scenario
        if config.scenarios.is_empty() {
            anyhow::bail!("Configuration must have at least one scenario");
        }

        // Check for unique scenario names
        let mut names = std::collections::HashSet::new();
        for scenario in &config.scenarios {
            if !names.insert(&scenario.name) {
                anyhow::bail!("Duplicate scenario name: {}", scenario.name);
            }
        }

        // Validate execution settings
        if config.execution.runs_per_scenario == 0 {
            anyhow::bail!("runs_per_scenario must be greater than 0");
        }

        if config.execution.parallelism == 0 {
            anyhow::bail!("parallelism must be greater than 0");
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::NamedTempFile;

    #[test]
    fn test_load_valid_config() {
        let yaml = r#"
name: "Test"
scenarios:
  - name: "baseline"
    mcp_config: {}
task:
  prompt_file: "prompt.md"
  workspace: "test/"
"#;
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(yaml.as_bytes()).unwrap();

        let config = ConfigLoader::load(file.path()).unwrap();
        assert_eq!(config.name, "Test");
    }

    #[test]
    fn test_reject_empty_scenarios() {
        let yaml = r#"
name: "Test"
scenarios: []
task:
  prompt_file: "prompt.md"
  workspace: "test/"
"#;
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(yaml.as_bytes()).unwrap();

        let result = ConfigLoader::load(file.path());
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("at least one scenario")
        );
    }

    #[test]
    fn test_reject_duplicate_scenario_names() {
        let yaml = r#"
name: "Test"
scenarios:
  - name: "same"
    mcp_config: {}
  - name: "same"
    mcp_config: {}
task:
  prompt_file: "prompt.md"
  workspace: "test/"
"#;
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(yaml.as_bytes()).unwrap();

        let result = ConfigLoader::load(file.path());
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("Duplicate scenario name")
        );
    }

    #[test]
    fn test_load_file_not_found() {
        let result = ConfigLoader::load(Path::new("/nonexistent/path/config.yaml"));
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("Failed to read config file")
        );
    }

    #[test]
    fn test_load_invalid_yaml() {
        let invalid_yaml = "this is not: valid: yaml: [[[";

        let mut file = NamedTempFile::new().unwrap();
        file.write_all(invalid_yaml.as_bytes()).unwrap();

        let result = ConfigLoader::load(file.path());
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("Failed to parse config file")
        );
    }

    #[test]
    fn test_validate_zero_runs() {
        let yaml = r#"
name: "Test"
scenarios:
  - name: "baseline"
    mcp_config: {}
task:
  prompt_file: "prompt.md"
  workspace: "test/"
execution:
  runs_per_scenario: 0
"#;
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(yaml.as_bytes()).unwrap();

        let result = ConfigLoader::load(file.path());
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("runs_per_scenario must be greater than 0")
        );
    }

    #[test]
    fn test_validate_zero_parallelism() {
        let yaml = r#"
name: "Test"
scenarios:
  - name: "baseline"
    mcp_config: {}
task:
  prompt_file: "prompt.md"
  workspace: "test/"
execution:
  parallelism: 0
"#;
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(yaml.as_bytes()).unwrap();

        let result = ConfigLoader::load(file.path());
        assert!(result.is_err());
        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("parallelism must be greater than 0")
        );
    }

    #[test]
    fn test_validate_single_scenario() {
        let yaml = r#"
name: "Test"
scenarios:
  - name: "only-one"
    mcp_config: {}
task:
  prompt_file: "prompt.md"
  workspace: "test/"
"#;
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(yaml.as_bytes()).unwrap();

        // Single scenario should be valid
        let config = ConfigLoader::load(file.path()).unwrap();
        assert_eq!(config.scenarios.len(), 1);
    }

    #[test]
    fn test_load_missing_required_field() {
        // Missing task field
        let yaml = r#"
name: "Test"
scenarios:
  - name: "baseline"
    mcp_config: {}
"#;
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(yaml.as_bytes()).unwrap();

        let result = ConfigLoader::load(file.path());
        assert!(result.is_err());
    }

    #[test]
    fn test_load_with_all_optional_fields() {
        let yaml = r#"
name: "Full Test"
scenarios:
  - name: "baseline"
    description: "Test description"
    mcp_config: {}
    env:
      CUSTOM_VAR: "value"
  - name: "with-mcp"
    mcp_config:
      mcpServers:
        test:
          command: "/bin/test"
          args: ["--flag"]
task:
  prompt_file: "prompt.md"
  workspace: "test/"
  timeout_seconds: 300
  reset_strategy: "copy"
container:
  image: "custom:latest"
execution:
  runs_per_scenario: 5
  parallelism: 4
  container_runtime: "docker"
output:
  directory: "results/"
  formats:
    - "json"
    - "csv"
"#;
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(yaml.as_bytes()).unwrap();

        let config = ConfigLoader::load(file.path()).unwrap();
        assert_eq!(config.name, "Full Test");
        assert_eq!(config.scenarios.len(), 2);
        assert_eq!(config.execution.runs_per_scenario, 5);
        assert_eq!(config.execution.parallelism, 4);
        assert_eq!(config.task.timeout_seconds, 300);
        assert_eq!(config.task.reset_strategy, "copy");
        assert_eq!(config.container.image, Some("custom:latest".to_string()));
    }

    #[test]
    fn test_load_empty_file() {
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(b"").unwrap();

        let result = ConfigLoader::load(file.path());
        assert!(result.is_err());
    }

    #[test]
    fn test_defaults_applied() {
        let yaml = r#"
name: "Test"
scenarios:
  - name: "baseline"
    mcp_config: {}
task:
  prompt_file: "prompt.md"
  workspace: "test/"
"#;
        let mut file = NamedTempFile::new().unwrap();
        file.write_all(yaml.as_bytes()).unwrap();

        let config = ConfigLoader::load(file.path()).unwrap();

        // Check defaults
        assert_eq!(config.execution.runs_per_scenario, 3);
        assert_eq!(config.execution.parallelism, 1);
        assert_eq!(config.execution.container_runtime, "auto");
        assert_eq!(config.task.timeout_seconds, 600);
        assert_eq!(config.task.reset_strategy, "git");
        assert_eq!(config.output.directory, "results/");
    }
}
