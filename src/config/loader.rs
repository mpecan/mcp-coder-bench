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
    use tempfile::NamedTempFile;
    use std::io::Write;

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
    }
}
