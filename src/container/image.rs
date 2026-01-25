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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{ArtifactConfig, McpConfig, McpServerConfig, Scenario};
    use std::collections::HashMap;
    use tempfile::TempDir;

    fn make_scenario(name: &str) -> Scenario {
        Scenario {
            name: name.to_string(),
            description: String::new(),
            mcp_config: McpConfig::default(),
            env: HashMap::new(),
        }
    }

    fn make_scenario_with_mcp(name: &str) -> Scenario {
        let mut mcp_servers = HashMap::new();
        mcp_servers.insert(
            "boarder".to_string(),
            McpServerConfig {
                command: "/usr/local/bin/boarder".to_string(),
                args: vec!["--stdio".to_string()],
                env: HashMap::new(),
            },
        );

        Scenario {
            name: name.to_string(),
            description: "With MCP server".to_string(),
            mcp_config: McpConfig { mcp_servers },
            env: HashMap::new(),
        }
    }

    #[test]
    fn test_generate_mcp_config_empty() {
        let scenario = make_scenario("baseline");
        let result = generate_mcp_config(&scenario).unwrap();

        assert_eq!(result, "{}");
    }

    #[test]
    fn test_generate_mcp_config_with_servers() {
        let scenario = make_scenario_with_mcp("with-mcp");
        let result = generate_mcp_config(&scenario).unwrap();

        // Verify it's valid JSON
        let parsed: serde_json::Value = serde_json::from_str(&result).unwrap();
        assert!(parsed.is_object());

        // Check the server is present
        assert!(result.contains("boarder"));
        assert!(result.contains("/usr/local/bin/boarder"));
        assert!(result.contains("--stdio"));
    }

    #[test]
    fn test_generate_runtime_dockerfile() {
        let dockerfile = ImageBuilder::generate_runtime_dockerfile(&[]);

        // Check essential components
        assert!(dockerfile.contains("FROM node:lts-slim"));
        assert!(dockerfile.contains("npm install -g @anthropic-ai/claude-code"));
        assert!(dockerfile.contains("useradd -m -s /bin/bash claude"));
        assert!(dockerfile.contains("WORKDIR /workspace"));
        assert!(dockerfile.contains("USER claude"));
        assert!(dockerfile.contains("ENTRYPOINT"));
    }

    #[test]
    fn test_generate_runtime_dockerfile_with_copies() {
        let artifacts = vec![
            ArtifactConfig {
                from: "/app/target/release/server".to_string(),
                to: "/usr/local/bin/server".to_string(),
            },
            ArtifactConfig {
                from: "/app/config.json".to_string(),
                to: "/etc/server/config.json".to_string(),
            },
        ];

        let dockerfile =
            ImageBuilder::generate_runtime_dockerfile_with_copies("builder", &artifacts);

        // Should have COPY instructions for each artifact
        assert!(
            dockerfile
                .contains("COPY --from=builder /app/target/release/server /usr/local/bin/server")
        );
        assert!(
            dockerfile.contains("COPY --from=builder /app/config.json /etc/server/config.json")
        );
    }

    #[test]
    fn test_extract_last_stage_name_found() {
        let dockerfile = r#"
FROM rust:1.70 AS builder
RUN cargo build

FROM debian:slim AS runtime
COPY --from=builder /app/target/release/myapp /usr/local/bin/

FROM node:lts AS final
RUN npm install
"#;

        let result = ImageBuilder::extract_last_stage_name(dockerfile);
        assert_eq!(result, Some("final".to_string()));
    }

    #[test]
    fn test_extract_last_stage_name_single_stage() {
        let dockerfile = r#"
FROM rust:1.70 AS builder
RUN cargo build
"#;

        let result = ImageBuilder::extract_last_stage_name(dockerfile);
        assert_eq!(result, Some("builder".to_string()));
    }

    #[test]
    fn test_extract_last_stage_name_not_found() {
        let dockerfile = r#"
FROM rust:1.70
RUN cargo build
"#;

        let result = ImageBuilder::extract_last_stage_name(dockerfile);
        assert_eq!(result, None);
    }

    #[test]
    fn test_add_stage_name_to_dockerfile() {
        let dockerfile = r#"FROM rust:1.70
RUN cargo build
COPY . /app
"#;

        let result = ImageBuilder::add_stage_name_to_dockerfile(dockerfile, "my-builder");

        assert!(result.contains("FROM rust:1.70 AS my-builder"));
        assert!(result.contains("RUN cargo build"));
        assert!(result.contains("COPY . /app"));
    }

    #[test]
    fn test_add_stage_name_preserves_existing_from() {
        let dockerfile = r#"# Comment
FROM rust:1.70
RUN cargo build
"#;

        let result = ImageBuilder::add_stage_name_to_dockerfile(dockerfile, "builder");

        // Should only modify the first FROM
        let from_count = result.matches("AS builder").count();
        assert_eq!(from_count, 1);
    }

    #[test]
    fn test_generate_combined_dockerfile_single_stage() {
        let user_dockerfile = r#"FROM rust:1.70
WORKDIR /app
COPY . .
RUN cargo build --release
"#;

        let artifacts = vec![ArtifactConfig {
            from: "/app/target/release/myapp".to_string(),
            to: "/usr/local/bin/myapp".to_string(),
        }];

        let result =
            ImageBuilder::generate_combined_dockerfile_static(user_dockerfile, None, &artifacts)
                .unwrap();

        // Should add stage name to user's Dockerfile
        assert!(result.contains("FROM rust:1.70 AS mcp-builder"));
        // Should have runtime stage
        assert!(result.contains("FROM node:lts-slim AS runtime"));
        // Should copy artifacts from the builder
        assert!(
            result
                .contains("COPY --from=mcp-builder /app/target/release/myapp /usr/local/bin/myapp")
        );
    }

    #[test]
    fn test_generate_combined_dockerfile_multi_stage() {
        let user_dockerfile = r#"FROM rust:1.70 AS builder
WORKDIR /app
COPY . .
RUN cargo build --release

FROM debian:slim AS final
COPY --from=builder /app/target/release/myapp /usr/local/bin/
"#;

        let artifacts = vec![ArtifactConfig {
            from: "/usr/local/bin/myapp".to_string(),
            to: "/usr/local/bin/myapp".to_string(),
        }];

        let result =
            ImageBuilder::generate_combined_dockerfile_static(user_dockerfile, None, &artifacts)
                .unwrap();

        // Should use the last stage name from user's Dockerfile
        assert!(result.contains("COPY --from=final /usr/local/bin/myapp"));
    }

    #[test]
    fn test_generate_combined_dockerfile_explicit_stage() {
        let user_dockerfile = r#"FROM rust:1.70 AS builder
RUN cargo build

FROM debian:slim AS runtime
COPY --from=builder /app /app
"#;

        let artifacts = vec![ArtifactConfig {
            from: "/app".to_string(),
            to: "/workspace/app".to_string(),
        }];

        // Explicitly specify which stage to use
        let result = ImageBuilder::generate_combined_dockerfile_static(
            user_dockerfile,
            Some("builder"),
            &artifacts,
        )
        .unwrap();

        // Should use the explicitly specified stage
        assert!(result.contains("COPY --from=builder /app /workspace/app"));
    }

    #[test]
    fn test_create_tar_archive_with_dockerfile() {
        let builder = ImageBuilder::new_dummy();
        let dockerfile = "FROM node:lts\nRUN npm install";

        let tar_bytes = builder
            .create_tar_archive_with_dockerfile(dockerfile)
            .unwrap();

        // Should produce non-empty tar
        assert!(!tar_bytes.is_empty());

        // Verify the tar contains the Dockerfile
        let mut archive = tar::Archive::new(tar_bytes.as_slice());
        let entries: Vec<_> = archive.entries().unwrap().collect();
        assert_eq!(entries.len(), 1);

        let entry = entries.into_iter().next().unwrap().unwrap();
        assert_eq!(entry.path().unwrap().to_string_lossy(), "Dockerfile");
    }

    #[test]
    fn test_excluded_dirs_constant() {
        // Verify common build artifact directories are excluded
        assert!(ImageBuilder::EXCLUDED_DIRS.contains(&"target"));
        assert!(ImageBuilder::EXCLUDED_DIRS.contains(&"node_modules"));
        assert!(ImageBuilder::EXCLUDED_DIRS.contains(&"__pycache__"));
    }

    #[test]
    fn test_add_directory_to_tar_excludes_hidden() {
        let temp_dir = TempDir::new().unwrap();

        // Create regular file
        std::fs::write(temp_dir.path().join("regular.txt"), "content").unwrap();

        // Create hidden directory
        std::fs::create_dir(temp_dir.path().join(".hidden")).unwrap();
        std::fs::write(temp_dir.path().join(".hidden/secret.txt"), "secret").unwrap();

        // Build tar
        let mut builder = tar::Builder::new(Vec::new());
        ImageBuilder::add_directory_to_tar(&mut builder, temp_dir.path(), Path::new("")).unwrap();
        let tar_bytes = builder.into_inner().unwrap();

        // Verify hidden dir is excluded
        let mut archive = tar::Archive::new(tar_bytes.as_slice());
        let paths: Vec<String> = archive
            .entries()
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path().unwrap().to_string_lossy().to_string())
            .collect();

        assert!(paths.iter().any(|p| p.contains("regular.txt")));
        assert!(!paths.iter().any(|p| p.contains(".hidden")));
        assert!(!paths.iter().any(|p| p.contains("secret.txt")));
    }

    #[test]
    fn test_add_directory_to_tar_skips_excluded_dirs() {
        let temp_dir = TempDir::new().unwrap();

        // Create regular file
        std::fs::write(temp_dir.path().join("src.rs"), "fn main() {}").unwrap();

        // Create excluded directory
        std::fs::create_dir(temp_dir.path().join("target")).unwrap();
        std::fs::write(temp_dir.path().join("target/binary"), "binary").unwrap();

        // Build tar
        let mut builder = tar::Builder::new(Vec::new());
        ImageBuilder::add_directory_to_tar(&mut builder, temp_dir.path(), Path::new("")).unwrap();
        let tar_bytes = builder.into_inner().unwrap();

        // Verify excluded dir is not included
        let mut archive = tar::Archive::new(tar_bytes.as_slice());
        let paths: Vec<String> = archive
            .entries()
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.path().unwrap().to_string_lossy().to_string())
            .collect();

        assert!(paths.iter().any(|p| p.contains("src.rs")));
        assert!(!paths.iter().any(|p| p.contains("target")));
    }

    #[test]
    fn test_image_builder_new_dummy() {
        let builder = ImageBuilder::new_dummy();
        // Dummy builder should have no Docker connection
        assert!(builder.docker.is_none());
    }
}
