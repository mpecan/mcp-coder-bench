//! Container image building.

use anyhow::{Context, Result};
use bollard::Docker;

use crate::config::Scenario;

/// Image builder for benchmark containers
pub struct ImageBuilder {
    #[allow(dead_code)]
    docker: Option<Docker>,
}

impl ImageBuilder {
    /// Create a new image builder
    pub fn new(docker: Docker) -> Self {
        Self {
            docker: Some(docker),
        }
    }

    /// Create a dummy image builder for testing (no actual Docker connection)
    pub fn new_dummy() -> Self {
        Self { docker: None }
    }

    /// Create build context (tar archive with Dockerfile)
    pub fn create_build_context(&self, scenario: &Scenario) -> Result<Vec<u8>> {
        let dockerfile = self.generate_dockerfile(scenario)?;
        self.create_tar_archive(&dockerfile)
    }

    /// Generate Dockerfile for a scenario
    fn generate_dockerfile(&self, scenario: &Scenario) -> Result<String> {
        let mcp_config_json = if scenario.mcp_config.is_empty() {
            "{}".to_string()
        } else {
            serde_json::to_string(&scenario.mcp_config)?
        };

        let dockerfile = format!(
            r#"FROM ubuntu:22.04

# Install dependencies
RUN apt-get update && apt-get install -y \
    curl \
    git \
    nodejs \
    npm \
    && rm -rf /var/lib/apt/lists/*

# Install Claude Code CLI
RUN npm install -g @anthropic-ai/claude-code

# Set up workspace
WORKDIR /workspace

# Configure MCP servers
RUN mkdir -p /root/.config/claude
RUN echo '{}' > /root/.config/claude/claude_code_config.json

# Set environment
ENV ANTHROPIC_API_KEY=""
ENV CLAUDE_CODE_OUTPUT_FORMAT="json"

# Entry point
ENTRYPOINT ["claude"]
"#,
            mcp_config_json
        );

        Ok(dockerfile)
    }

    /// Create a tar archive containing the build context
    fn create_tar_archive(&self, dockerfile: &str) -> Result<Vec<u8>> {
        let mut builder = tar::Builder::new(Vec::new());

        // Add Dockerfile
        let mut header = tar::Header::new_gnu();
        header.set_path("Dockerfile")?;
        header.set_size(dockerfile.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();

        builder.append(&header, dockerfile.as_bytes())?;

        builder.into_inner().context("Failed to create tar archive")
    }
}

/// Generate MCP configuration file content
pub fn generate_mcp_config(scenario: &Scenario) -> Result<String> {
    if scenario.mcp_config.is_empty() {
        Ok("{}".to_string())
    } else {
        serde_json::to_string_pretty(&scenario.mcp_config).context("Failed to serialize MCP config")
    }
}
