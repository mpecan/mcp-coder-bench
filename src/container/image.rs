//! Container image building.

use anyhow::{Context, Result};
use bollard::image::BuildImageOptions;
use bollard::Docker;
use futures::StreamExt;

use crate::config::Scenario;

/// Image builder for benchmark containers
pub struct ImageBuilder {
    docker: Docker,
}

impl ImageBuilder {
    /// Create a new image builder
    pub fn new(docker: Docker) -> Self {
        Self { docker }
    }

    /// Build a container image for a scenario
    pub async fn build_image(&self, scenario: &Scenario, tag: &str) -> Result<String> {
        let dockerfile = self.generate_dockerfile(scenario)?;

        // Create tar archive with Dockerfile
        let tar_bytes = self.create_build_context(&dockerfile)?;

        let options = BuildImageOptions {
            dockerfile: "Dockerfile",
            t: tag,
            rm: true,
            ..Default::default()
        };

        let mut stream = self.docker.build_image(options, None, Some(tar_bytes.into()));

        while let Some(result) = stream.next().await {
            match result {
                Ok(output) => {
                    if let Some(error) = output.error {
                        anyhow::bail!("Build error: {}", error);
                    }
                }
                Err(e) => {
                    anyhow::bail!("Build failed: {}", e);
                }
            }
        }

        Ok(tag.to_string())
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
    fn create_build_context(&self, dockerfile: &str) -> Result<Vec<u8>> {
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

    /// Check if an image exists
    pub async fn image_exists(&self, tag: &str) -> bool {
        self.docker.inspect_image(tag).await.is_ok()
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
