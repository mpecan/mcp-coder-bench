//! Workspace reset functionality.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::process::Command;

/// Strategy for resetting the workspace between runs
#[derive(Debug, Clone, Default, PartialEq)]
pub enum ResetStrategy {
    /// Use git to reset (git checkout . && git clean -fd)
    #[default]
    Git,
    /// Copy from a backup directory
    Copy,
    /// No reset - workspace state persists between runs
    None,
}

impl std::str::FromStr for ResetStrategy {
    type Err = std::convert::Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s.to_lowercase().as_str() {
            "git" => ResetStrategy::Git,
            "copy" => ResetStrategy::Copy,
            "none" => ResetStrategy::None,
            _ => ResetStrategy::Git, // Default to git
        })
    }
}

/// Manages workspace state for benchmark runs
pub struct WorkspaceManager {
    workspace_path: PathBuf,
    strategy: ResetStrategy,
    backup_path: Option<PathBuf>,
}

impl WorkspaceManager {
    /// Create a new workspace manager
    pub async fn new(workspace: &Path, strategy: ResetStrategy) -> Result<Self> {
        let workspace_path = workspace.to_path_buf();

        // Validate workspace exists
        if !workspace_path.exists() {
            anyhow::bail!("Workspace directory does not exist: {:?}", workspace_path);
        }

        // For Copy strategy, create a backup
        let backup_path = if strategy == ResetStrategy::Copy {
            let backup =
                std::env::temp_dir().join(format!("mcp-bench-backup-{}", uuid::Uuid::new_v4()));

            // Create backup using rsync or cp -r
            Self::copy_directory(&workspace_path, &backup).await?;
            Some(backup)
        } else {
            None
        };

        Ok(Self {
            workspace_path,
            strategy,
            backup_path,
        })
    }

    /// Reset the workspace to its initial state
    pub async fn reset(&self) -> Result<()> {
        match self.strategy {
            ResetStrategy::Git => self.reset_git().await,
            ResetStrategy::Copy => self.reset_copy().await,
            ResetStrategy::None => Ok(()),
        }
    }

    /// Reset using git commands
    async fn reset_git(&self) -> Result<()> {
        // Check if this is a git repository
        let git_dir = self.workspace_path.join(".git");
        if !git_dir.exists() {
            anyhow::bail!(
                "Workspace is not a git repository: {:?}. Use reset_strategy: none or copy instead.",
                self.workspace_path
            );
        }

        // git checkout .
        let checkout = Command::new("git")
            .current_dir(&self.workspace_path)
            .args(["checkout", "."])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            .context("Failed to run git checkout")?;

        if !checkout.success() {
            anyhow::bail!("git checkout . failed");
        }

        // git clean -fd
        let clean = Command::new("git")
            .current_dir(&self.workspace_path)
            .args(["clean", "-fd"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await
            .context("Failed to run git clean")?;

        if !clean.success() {
            anyhow::bail!("git clean -fd failed");
        }

        Ok(())
    }

    /// Reset by copying from backup
    async fn reset_copy(&self) -> Result<()> {
        let backup = self
            .backup_path
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("No backup path available for copy reset"))?;

        // Clear workspace
        Self::clear_directory(&self.workspace_path).await?;

        // Copy backup to workspace
        Self::copy_directory(backup, &self.workspace_path).await?;

        Ok(())
    }

    /// Copy a directory using rsync or cp
    async fn copy_directory(src: &Path, dest: &Path) -> Result<()> {
        // Try rsync first (faster, preserves permissions)
        let rsync_result = Command::new("rsync")
            .args(["-a", "--delete"])
            .arg(format!("{}/", src.display()))
            .arg(dest)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;

        match rsync_result {
            Ok(status) if status.success() => return Ok(()),
            _ => {
                // Fall back to cp -r
                let cp_result = Command::new("cp")
                    .args(["-r"])
                    .arg(src)
                    .arg(dest)
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status()
                    .await
                    .context("Failed to copy directory")?;

                if !cp_result.success() {
                    anyhow::bail!("Failed to copy directory from {:?} to {:?}", src, dest);
                }
            }
        }

        Ok(())
    }

    /// Clear a directory's contents
    async fn clear_directory(path: &Path) -> Result<()> {
        let mut entries = tokio::fs::read_dir(path).await?;

        while let Some(entry) = entries.next_entry().await? {
            let entry_path = entry.path();
            if entry_path.is_dir() {
                tokio::fs::remove_dir_all(&entry_path).await?;
            } else {
                tokio::fs::remove_file(&entry_path).await?;
            }
        }

        Ok(())
    }

    /// Cleanup backup directory (call when done with all runs)
    pub async fn cleanup(&self) {
        if let Some(ref backup) = self.backup_path {
            let _ = tokio::fs::remove_dir_all(backup).await;
        }
    }
}

impl Drop for WorkspaceManager {
    fn drop(&mut self) {
        // Note: async cleanup is done via cleanup() method
        // This is a best-effort sync cleanup for the backup directory
        if let Some(ref backup) = self.backup_path {
            let _ = std::fs::remove_dir_all(backup);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    #[test]
    fn test_reset_strategy_from_str() {
        assert_eq!(ResetStrategy::from_str("git").unwrap(), ResetStrategy::Git);
        assert_eq!(ResetStrategy::from_str("GIT").unwrap(), ResetStrategy::Git);
        assert_eq!(
            ResetStrategy::from_str("copy").unwrap(),
            ResetStrategy::Copy
        );
        assert_eq!(
            ResetStrategy::from_str("COPY").unwrap(),
            ResetStrategy::Copy
        );
        assert_eq!(
            ResetStrategy::from_str("none").unwrap(),
            ResetStrategy::None
        );
        assert_eq!(
            ResetStrategy::from_str("NONE").unwrap(),
            ResetStrategy::None
        );
        assert_eq!(
            ResetStrategy::from_str("invalid").unwrap(),
            ResetStrategy::Git
        ); // Default
    }
}
