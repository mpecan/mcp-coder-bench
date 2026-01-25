//! Container image building.

use anyhow::{Context, Result};
use bollard::Docker;
use std::path::Path;
use std::process::Command;
use tracing::{debug, info};

use crate::config::{ContainerConfig, Scenario};

/// Entrypoint script that conditionally adds --mcp-config
const ENTRYPOINT_SCRIPT: &str = r#"#!/bin/bash
echo "=== MCP Config Debug ===" >&2
if [ -f /home/claude/.mcp.json ]; then
  echo "MCP config file exists: /home/claude/.mcp.json" >&2
  echo "MCP config size: $(wc -c < /home/claude/.mcp.json) bytes" >&2
  echo "MCP config content:" >&2
  cat /home/claude/.mcp.json >&2
  echo "" >&2
else
  echo "MCP config file NOT found" >&2
fi
echo "========================" >&2

if [ -f /home/claude/.mcp.json ] && [ -s /home/claude/.mcp.json ] && [ "$(cat /home/claude/.mcp.json)" != "{}" ]; then
  echo "Running WITH --mcp-config" >&2
  exec claude --print --verbose --output-format stream-json --dangerously-skip-permissions --mcp-config /home/claude/.mcp.json -p "$@"
else
  echo "Running WITHOUT --mcp-config" >&2
  exec claude --print --verbose --output-format stream-json --dangerously-skip-permissions -p "$@"
fi
"#;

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

    /// Build image using Docker/Podman CLI directly
    /// This respects .dockerignore files in the build context
    pub fn build_with_cli(
        runtime: &str,
        image_tag: &str,
        container_config: &ContainerConfig,
    ) -> Result<()> {
        if let Some(builder) = &container_config.builder {
            // Build with custom builder context
            Self::build_combined_image_cli(runtime, image_tag, builder, &container_config.artifacts)
        } else {
            // Build default image (no MCP server)
            Self::build_default_image_cli(runtime, image_tag)
        }
    }

    /// Build combined image using CLI (builder + runtime)
    fn build_combined_image_cli(
        runtime: &str,
        image_tag: &str,
        builder: &crate::config::BuilderConfig,
        artifacts: &[crate::config::ArtifactConfig],
    ) -> Result<()> {
        let build_context = &builder.context;

        // Read user's Dockerfile
        let user_dockerfile_path = builder
            .dockerfile
            .as_ref()
            .map(|p| build_context.join(p))
            .unwrap_or_else(|| build_context.join("Dockerfile"));

        let user_dockerfile =
            std::fs::read_to_string(&user_dockerfile_path).with_context(|| {
                format!(
                    "Failed to read builder Dockerfile: {:?}",
                    user_dockerfile_path
                )
            })?;

        // Generate combined Dockerfile
        let combined = Self::generate_combined_dockerfile_static(
            &user_dockerfile,
            builder.stage.as_deref(),
            artifacts,
        )?;

        // Write combined Dockerfile to temp file
        let temp_dockerfile = build_context.join(".mcp-coder-bench.Dockerfile");
        std::fs::write(&temp_dockerfile, &combined)
            .with_context(|| format!("Failed to write temp Dockerfile: {:?}", temp_dockerfile))?;

        // Write entrypoint script to build context
        let script_path = build_context.join("claude-bench.sh");
        std::fs::write(&script_path, ENTRYPOINT_SCRIPT)
            .with_context(|| format!("Failed to write entrypoint script: {:?}", script_path))?;

        info!(
            context = ?build_context,
            dockerfile = ?temp_dockerfile,
            image_tag = image_tag,
            "Building image with {} CLI",
            runtime
        );

        // Run docker/podman build
        let output = Command::new(runtime)
            .args([
                "build",
                "-f",
                &temp_dockerfile.to_string_lossy(),
                "-t",
                image_tag,
                &build_context.to_string_lossy(),
            ])
            .output()
            .with_context(|| format!("Failed to run {} build", runtime))?;

        // Clean up temp files
        let _ = std::fs::remove_file(&temp_dockerfile);
        let _ = std::fs::remove_file(&script_path);

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!("{} build failed:\n{}", runtime, stderr);
        }

        Ok(())
    }

    /// Build default image using CLI (no MCP server)
    fn build_default_image_cli(runtime: &str, image_tag: &str) -> Result<()> {
        let dockerfile = Self::generate_runtime_dockerfile(&[]);

        // Write Dockerfile and script to temp directory
        let temp_dir = std::env::temp_dir();
        let temp_dockerfile = temp_dir.join("mcp-coder-bench.Dockerfile");
        let script_path = temp_dir.join("claude-bench.sh");

        std::fs::write(&temp_dockerfile, &dockerfile)?;
        std::fs::write(&script_path, ENTRYPOINT_SCRIPT)?;

        info!(
            image_tag = image_tag,
            "Building default image with {} CLI", runtime
        );

        let output = Command::new(runtime)
            .args([
                "build",
                "-f",
                &temp_dockerfile.to_string_lossy(),
                "-t",
                image_tag,
                &temp_dir.to_string_lossy(),
            ])
            .output()
            .with_context(|| format!("Failed to run {} build", runtime))?;

        // Clean up
        let _ = std::fs::remove_file(&temp_dockerfile);
        let _ = std::fs::remove_file(&script_path);

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            anyhow::bail!("{} build failed:\n{}", runtime, stderr);
        }

        Ok(())
    }

    /// Generate combined Dockerfile (static version for CLI build)
    fn generate_combined_dockerfile_static(
        user_dockerfile: &str,
        stage_name: Option<&str>,
        artifacts: &[crate::config::ArtifactConfig],
    ) -> Result<String> {
        let mut combined = String::new();

        // Determine builder stage name
        let builder_stage = if let Some(stage) = stage_name {
            combined.push_str(user_dockerfile);
            combined.push_str("\n\n");
            stage.to_string()
        } else if user_dockerfile.to_lowercase().contains(" as ") {
            combined.push_str(user_dockerfile);
            combined.push_str("\n\n");
            Self::extract_last_stage_name(user_dockerfile).unwrap_or_else(|| "builder".to_string())
        } else {
            let modified = Self::add_stage_name_to_dockerfile(user_dockerfile, "mcp-builder");
            combined.push_str(&modified);
            combined.push_str("\n\n");
            "mcp-builder".to_string()
        };

        combined.push_str(&Self::generate_runtime_dockerfile_with_copies(
            &builder_stage,
            artifacts,
        ));

        Ok(combined)
    }

    /// Create build context (tar archive with Dockerfile) - legacy method for bollard API
    /// Uses custom builder if specified in config, otherwise generates default
    pub fn create_build_context(
        &self,
        _scenario: &Scenario,
        container_config: &ContainerConfig,
    ) -> Result<Vec<u8>> {
        // If builder is specified, create combined Dockerfile
        if let Some(builder) = &container_config.builder {
            debug!(context = ?builder.context, "Using custom builder");
            return self.create_combined_build_context(builder, &container_config.artifacts);
        }

        // Default: generate built-in Dockerfile (no MCP server)
        let dockerfile = Self::generate_runtime_dockerfile(&[]);
        self.create_tar_archive_with_dockerfile(&dockerfile)
    }

    /// Create build context that combines user's builder with our runtime
    fn create_combined_build_context(
        &self,
        builder: &crate::config::BuilderConfig,
        artifacts: &[crate::config::ArtifactConfig],
    ) -> Result<Vec<u8>> {
        let build_context = &builder.context;

        // Read user's Dockerfile
        let user_dockerfile_path = builder
            .dockerfile
            .as_ref()
            .map(|p| build_context.join(p))
            .unwrap_or_else(|| build_context.join("Dockerfile"));

        let user_dockerfile =
            std::fs::read_to_string(&user_dockerfile_path).with_context(|| {
                format!(
                    "Failed to read builder Dockerfile: {:?}",
                    user_dockerfile_path
                )
            })?;

        // Generate combined Dockerfile
        let combined_dockerfile = self.generate_combined_dockerfile(
            &user_dockerfile,
            builder.stage.as_deref(),
            artifacts,
        )?;

        debug!(
            user_dockerfile_len = user_dockerfile.len(),
            combined_dockerfile_len = combined_dockerfile.len(),
            artifacts = artifacts.len(),
            "Generated combined Dockerfile"
        );

        // Create tar with combined Dockerfile + all files from build context
        self.create_tar_with_context(&combined_dockerfile, build_context)
    }

    /// Generate a combined Dockerfile with user's builder and our runtime
    fn generate_combined_dockerfile(
        &self,
        user_dockerfile: &str,
        stage_name: Option<&str>,
        artifacts: &[crate::config::ArtifactConfig],
    ) -> Result<String> {
        let mut combined = String::new();

        // Determine builder stage name
        let builder_stage = if let Some(stage) = stage_name {
            // User specified a stage name, use their Dockerfile as-is
            // but reference that specific stage
            combined.push_str(user_dockerfile);
            combined.push_str("\n\n");
            stage.to_string()
        } else {
            // Wrap user's Dockerfile in a named stage
            // First, check if it already has a FROM with AS
            if user_dockerfile.to_lowercase().contains(" as ") {
                // Multi-stage Dockerfile, use the last stage or first one
                combined.push_str(user_dockerfile);
                combined.push_str("\n\n");
                // Try to extract the last stage name
                Self::extract_last_stage_name(user_dockerfile)
                    .unwrap_or_else(|| "builder".to_string())
            } else {
                // Single-stage Dockerfile, wrap it with AS builder
                let modified = Self::add_stage_name_to_dockerfile(user_dockerfile, "mcp-builder");
                combined.push_str(&modified);
                combined.push_str("\n\n");
                "mcp-builder".to_string()
            }
        };

        // Add our runtime stage with artifact copies
        combined.push_str(&Self::generate_runtime_dockerfile_with_copies(
            &builder_stage,
            artifacts,
        ));

        Ok(combined)
    }

    /// Extract the last stage name from a multi-stage Dockerfile
    fn extract_last_stage_name(dockerfile: &str) -> Option<String> {
        let mut last_stage = None;
        for line in dockerfile.lines() {
            let line_lower = line.to_lowercase();
            if line_lower.starts_with("from ") && line_lower.contains(" as ") {
                // Extract stage name after "AS"
                if let Some(as_pos) = line_lower.find(" as ") {
                    let after_as = &line[as_pos + 4..];
                    let stage_name = after_as.split_whitespace().next();
                    if let Some(name) = stage_name {
                        last_stage = Some(name.to_string());
                    }
                }
            }
        }
        last_stage
    }

    /// Add "AS stage_name" to the first FROM instruction
    fn add_stage_name_to_dockerfile(dockerfile: &str, stage_name: &str) -> String {
        let mut result = String::new();
        let mut modified_from = false;

        for line in dockerfile.lines() {
            if !modified_from && line.to_lowercase().starts_with("from ") {
                // Add AS clause to FROM
                result.push_str(line);
                result.push_str(" AS ");
                result.push_str(stage_name);
                result.push('\n');
                modified_from = true;
            } else {
                result.push_str(line);
                result.push('\n');
            }
        }

        result
    }

    /// Generate runtime Dockerfile with COPY instructions from builder
    fn generate_runtime_dockerfile_with_copies(
        builder_stage: &str,
        artifacts: &[crate::config::ArtifactConfig],
    ) -> String {
        let copy_instructions: String = artifacts
            .iter()
            .map(|a| format!("COPY --from={} {} {}\n", builder_stage, a.from, a.to))
            .collect();

        format!(
            r#"# Runtime stage with Claude Code
FROM node:lts-slim AS runtime

# Install dependencies
RUN apt-get update && apt-get install -y \
    curl \
    git \
    ca-certificates \
    jq \
    && rm -rf /var/lib/apt/lists/*

# Install Claude Code CLI
RUN npm install -g @anthropic-ai/claude-code

# Copy artifacts from builder
{copy_instructions}
# Create non-root user for running claude
RUN useradd -m -s /bin/bash claude

# Set up workspace with proper permissions
RUN mkdir -p /workspace && chown claude:claude /workspace
WORKDIR /workspace

# Configure Claude for the non-root user
RUN mkdir -p /home/claude/.config/claude && \
    echo '{{}}' > /home/claude/.config/claude/claude_code_config.json && \
    chown -R claude:claude /home/claude/.config

# Ensure copied binaries are executable
RUN chmod +x /usr/local/bin/* 2>/dev/null || true

# Copy entrypoint script (before switching to non-root user)
COPY claude-bench.sh /usr/local/bin/claude-bench
RUN chmod +x /usr/local/bin/claude-bench

# Set environment
ENV ANTHROPIC_API_KEY=""
ENV CLAUDE_CODE_OUTPUT_FORMAT="stream-json"
ENV HOME="/home/claude"

# Switch to non-root user
USER claude

ENTRYPOINT ["/usr/local/bin/claude-bench"]
"#,
            copy_instructions = copy_instructions
        )
    }

    /// Generate runtime Dockerfile without any builder copies
    fn generate_runtime_dockerfile(_artifacts: &[crate::config::ArtifactConfig]) -> String {
        r#"FROM node:lts-slim

# Install dependencies
RUN apt-get update && apt-get install -y \
    curl \
    git \
    ca-certificates \
    jq \
    && rm -rf /var/lib/apt/lists/*

# Install Claude Code CLI
RUN npm install -g @anthropic-ai/claude-code

# Create non-root user for running claude
RUN useradd -m -s /bin/bash claude

# Set up workspace with proper permissions
RUN mkdir -p /workspace && chown claude:claude /workspace
WORKDIR /workspace

# Configure Claude for the non-root user
RUN mkdir -p /home/claude/.config/claude && \
    echo '{}' > /home/claude/.config/claude/claude_code_config.json && \
    chown -R claude:claude /home/claude/.config

# Copy entrypoint script (before switching to non-root user)
COPY claude-bench.sh /usr/local/bin/claude-bench
RUN chmod +x /usr/local/bin/claude-bench

# Set environment
ENV ANTHROPIC_API_KEY=""
ENV CLAUDE_CODE_OUTPUT_FORMAT="stream-json"
ENV HOME="/home/claude"

# Switch to non-root user
USER claude

ENTRYPOINT ["/usr/local/bin/claude-bench"]
"#
        .to_string()
    }

    /// Create a tar archive containing just a Dockerfile
    fn create_tar_archive_with_dockerfile(&self, dockerfile: &str) -> Result<Vec<u8>> {
        let mut builder = tar::Builder::new(Vec::new());

        let mut header = tar::Header::new_gnu();
        header.set_path("Dockerfile")?;
        header.set_size(dockerfile.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();

        builder.append(&header, dockerfile.as_bytes())?;

        builder.into_inner().context("Failed to create tar archive")
    }

    /// Create tar archive with Dockerfile and all files from build context
    fn create_tar_with_context(&self, dockerfile: &str, context_dir: &Path) -> Result<Vec<u8>> {
        let mut builder = tar::Builder::new(Vec::new());

        // Add our generated Dockerfile (overwrites any existing one)
        let mut header = tar::Header::new_gnu();
        header.set_path("Dockerfile")?;
        header.set_size(dockerfile.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder.append(&header, dockerfile.as_bytes())?;

        // Add all files from context directory
        Self::add_directory_to_tar(&mut builder, context_dir, Path::new(""))?;

        builder.into_inner().context("Failed to create tar archive")
    }

    /// Directories to exclude from build context
    const EXCLUDED_DIRS: &'static [&'static str] = &[
        "target",       // Rust build artifacts
        "node_modules", // Node.js dependencies
        "results",      // Benchmark results
        "dist",         // Build output
        "build",        // Build output
        "__pycache__",  // Python cache
        ".venv",        // Python virtual env
        "venv",         // Python virtual env
    ];

    /// Recursively add directory contents to tar archive
    fn add_directory_to_tar(
        builder: &mut tar::Builder<Vec<u8>>,
        source_dir: &Path,
        tar_prefix: &Path,
    ) -> Result<()> {
        for entry in std::fs::read_dir(source_dir)
            .with_context(|| format!("Failed to read directory: {:?}", source_dir))?
        {
            let entry = entry?;
            let path = entry.path();
            let file_name = entry.file_name();
            let file_name_str = file_name.to_string_lossy();
            let tar_path = tar_prefix.join(&file_name);

            // Skip Dockerfile (we add our generated one)
            if file_name == "Dockerfile" {
                continue;
            }

            if path.is_dir() {
                // Skip hidden directories (.git, .idea, etc.)
                if file_name_str.starts_with('.') {
                    continue;
                }
                // Skip excluded directories
                if Self::EXCLUDED_DIRS.iter().any(|&d| file_name_str == d) {
                    debug!(dir = %file_name_str, "Skipping excluded directory");
                    continue;
                }
                // Recursively add subdirectory
                Self::add_directory_to_tar(builder, &path, &tar_path)?;
            } else {
                // Skip files that are too large (>50MB) or have very long paths
                let tar_path_str = tar_path.to_string_lossy();
                if tar_path_str.len() > 200 {
                    debug!(path = %tar_path_str, "Skipping file with long path");
                    continue;
                }

                // Add file to tar
                let contents = match std::fs::read(&path) {
                    Ok(c) => c,
                    Err(e) => {
                        debug!(path = ?path, error = %e, "Skipping unreadable file");
                        continue;
                    }
                };

                // Skip very large files
                if contents.len() > 50 * 1024 * 1024 {
                    debug!(path = ?path, size = contents.len(), "Skipping large file");
                    continue;
                }

                let mut header = tar::Header::new_gnu();
                header.set_path(&tar_path)?;
                header.set_size(contents.len() as u64);
                header.set_mode(0o644);
                header.set_cksum();

                builder.append(&header, contents.as_slice())?;
            }
        }
        Ok(())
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
