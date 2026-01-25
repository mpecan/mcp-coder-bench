//! Workspace reset functionality.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::process::Command;

/// Strategy for resetting the workspace between runs
#[derive(Debug, Clone, Default, PartialEq)]
pub enum ResetStrategy {
    /// Use git worktrees for isolated parallel runs
    #[default]
    Git,
    /// Copy from a backup directory
    Copy,
    /// No reset - workspace state persists between runs
    None,
}

/// Represents an isolated workspace for a single run (e.g., a git worktree)
pub struct IsolatedWorkspace {
    /// Path to the isolated workspace
    pub path: PathBuf,
    /// Whether this is a worktree (for potential future cleanup)
    #[allow(dead_code)]
    is_worktree: bool,
    /// Original workspace path
    #[allow(dead_code)]
    original_workspace: PathBuf,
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

impl IsolatedWorkspace {
    // Workspace is kept in the results directory - no cleanup needed
}

/// Manages workspace state for benchmark runs
#[derive(Debug)]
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

    /// Reset the workspace to its initial state (used for non-isolated runs)
    pub async fn reset(&self) -> Result<()> {
        match self.strategy {
            ResetStrategy::Git => self.reset_git().await,
            ResetStrategy::Copy => self.reset_copy().await,
            ResetStrategy::None => Ok(()),
        }
    }

    /// Create an isolated workspace for a single run in the output directory
    /// For git strategy, creates a worktree; for copy, creates a copy
    /// The workspace is kept in the results for inspection after the run
    pub async fn create_isolated_workspace(
        &self,
        scenario_name: &str,
        run_number: u32,
        output_dir: &Path,
    ) -> Result<IsolatedWorkspace> {
        match self.strategy {
            ResetStrategy::Git => {
                self.create_git_worktree(scenario_name, run_number, output_dir)
                    .await
            }
            ResetStrategy::Copy => {
                self.create_copy_workspace(scenario_name, run_number, output_dir)
                    .await
            }
            ResetStrategy::None => {
                // No isolation - just return the original workspace
                Ok(IsolatedWorkspace {
                    path: self.workspace_path.clone(),
                    is_worktree: false,
                    original_workspace: self.workspace_path.clone(),
                })
            }
        }
    }

    /// Create a git worktree for isolated execution in the output directory
    async fn create_git_worktree(
        &self,
        scenario_name: &str,
        run_number: u32,
        output_dir: &Path,
    ) -> Result<IsolatedWorkspace> {
        // Check if this is a git repository
        let git_dir = self.workspace_path.join(".git");
        if !git_dir.exists() {
            anyhow::bail!(
                "Workspace is not a git repository: {:?}. Use reset_strategy: none or copy instead.",
                self.workspace_path
            );
        }

        // Get current HEAD commit/branch
        let head = Command::new("git")
            .current_dir(&self.workspace_path)
            .args(["rev-parse", "HEAD"])
            .output()
            .await
            .context("Failed to get HEAD commit")?;

        let commit = String::from_utf8_lossy(&head.stdout).trim().to_string();

        // Ensure output_dir is absolute (required for Docker volume mounts)
        let absolute_output_dir = std::fs::canonicalize(output_dir)
            .with_context(|| format!("Failed to resolve output directory: {:?}", output_dir))?;

        // Create worktree in the output directory: output_dir/scenario_name/run_N_workspace/
        let scenario_dir = absolute_output_dir.join(scenario_name);
        tokio::fs::create_dir_all(&scenario_dir)
            .await
            .context("Failed to create scenario directory")?;
        let worktree_path = scenario_dir.join(format!("run_{}_workspace", run_number));

        // Remove if exists (from a previous failed run)
        if worktree_path.exists() {
            let _ = Command::new("git")
                .current_dir(&self.workspace_path)
                .args(["worktree", "remove", "--force"])
                .arg(&worktree_path)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await;
            let _ = tokio::fs::remove_dir_all(&worktree_path).await;
        }

        // Create the worktree (detached at current commit)
        let result = Command::new("git")
            .current_dir(&self.workspace_path)
            .args(["worktree", "add", "--detach"])
            .arg(&worktree_path)
            .arg(&commit)
            .output()
            .await
            .context("Failed to create git worktree")?;

        if !result.status.success() {
            let stderr = String::from_utf8_lossy(&result.stderr);
            anyhow::bail!("Failed to create worktree: {}", stderr);
        }

        Ok(IsolatedWorkspace {
            path: worktree_path,
            is_worktree: true,
            original_workspace: self.workspace_path.clone(),
        })
    }

    /// Create a copy of the workspace for isolated execution in the output directory
    async fn create_copy_workspace(
        &self,
        scenario_name: &str,
        run_number: u32,
        output_dir: &Path,
    ) -> Result<IsolatedWorkspace> {
        let backup = self
            .backup_path
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("No backup path available"))?;

        // Ensure output_dir is absolute (required for Docker volume mounts)
        let absolute_output_dir = std::fs::canonicalize(output_dir)
            .with_context(|| format!("Failed to resolve output directory: {:?}", output_dir))?;

        // Create copy in the output directory: output_dir/scenario_name/run_N_workspace/
        let scenario_dir = absolute_output_dir.join(scenario_name);
        tokio::fs::create_dir_all(&scenario_dir)
            .await
            .context("Failed to create scenario directory")?;
        let copy_path = scenario_dir.join(format!("run_{}_workspace", run_number));

        // Remove if exists
        if copy_path.exists() {
            let _ = tokio::fs::remove_dir_all(&copy_path).await;
        }

        // Copy from backup
        Self::copy_directory(backup, &copy_path).await?;

        Ok(IsolatedWorkspace {
            path: copy_path,
            is_worktree: false,
            original_workspace: self.workspace_path.clone(),
        })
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
    /// Note: worktrees are kept in the results directory for inspection
    pub async fn cleanup(&self) {
        if let Some(ref backup) = self.backup_path {
            let _ = tokio::fs::remove_dir_all(backup).await;
        }

        // Prune any orphaned worktrees from the git index
        if self.strategy == ResetStrategy::Git {
            let _ = Command::new("git")
                .current_dir(&self.workspace_path)
                .args(["worktree", "prune"])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .await;
        }
    }

    /// Get the original workspace path
    pub fn workspace_path(&self) -> &Path {
        &self.workspace_path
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
    use tempfile::TempDir;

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

    #[test]
    fn test_reset_strategy_default() {
        let strategy: ResetStrategy = Default::default();
        assert_eq!(strategy, ResetStrategy::Git);
    }

    #[test]
    fn test_reset_strategy_equality() {
        assert_eq!(ResetStrategy::Git, ResetStrategy::Git);
        assert_eq!(ResetStrategy::Copy, ResetStrategy::Copy);
        assert_eq!(ResetStrategy::None, ResetStrategy::None);
        assert_ne!(ResetStrategy::Git, ResetStrategy::Copy);
        assert_ne!(ResetStrategy::Git, ResetStrategy::None);
    }

    #[tokio::test]
    async fn test_workspace_manager_new_none_strategy() {
        let temp_dir = TempDir::new().unwrap();

        let manager = WorkspaceManager::new(temp_dir.path(), ResetStrategy::None)
            .await
            .unwrap();

        assert_eq!(manager.workspace_path(), temp_dir.path());
        assert!(manager.backup_path.is_none());
    }

    #[tokio::test]
    async fn test_workspace_manager_nonexistent_workspace() {
        let result = WorkspaceManager::new(
            Path::new("/nonexistent/path/to/workspace"),
            ResetStrategy::None,
        )
        .await;

        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.to_string().contains("does not exist"));
    }

    #[tokio::test]
    async fn test_workspace_manager_new_copy_strategy() {
        let temp_dir = TempDir::new().unwrap();

        // Create some files in the workspace
        tokio::fs::write(temp_dir.path().join("test.txt"), "hello")
            .await
            .unwrap();

        let manager = WorkspaceManager::new(temp_dir.path(), ResetStrategy::Copy)
            .await
            .unwrap();

        assert_eq!(manager.workspace_path(), temp_dir.path());
        // Should have created a backup
        assert!(manager.backup_path.is_some());
        let backup_path = manager.backup_path.as_ref().unwrap();
        assert!(backup_path.exists());
        assert!(backup_path.join("test.txt").exists());
    }

    #[tokio::test]
    async fn test_isolated_workspace_none_strategy() {
        let temp_dir = TempDir::new().unwrap();
        let output_dir = TempDir::new().unwrap();

        let manager = WorkspaceManager::new(temp_dir.path(), ResetStrategy::None)
            .await
            .unwrap();

        let isolated = manager
            .create_isolated_workspace("test-scenario", 1, output_dir.path())
            .await
            .unwrap();

        // None strategy returns the original workspace
        assert_eq!(isolated.path, temp_dir.path());
        assert!(!isolated.is_worktree);
    }

    #[tokio::test]
    async fn test_reset_none_strategy() {
        let temp_dir = TempDir::new().unwrap();

        // Create a file
        let file_path = temp_dir.path().join("test.txt");
        tokio::fs::write(&file_path, "original").await.unwrap();

        let manager = WorkspaceManager::new(temp_dir.path(), ResetStrategy::None)
            .await
            .unwrap();

        // Modify the file
        tokio::fs::write(&file_path, "modified").await.unwrap();

        // Reset with None strategy should do nothing
        manager.reset().await.unwrap();

        // File should still be modified
        let content = tokio::fs::read_to_string(&file_path).await.unwrap();
        assert_eq!(content, "modified");
    }

    #[tokio::test]
    async fn test_reset_copy_restores_backup() {
        let temp_dir = TempDir::new().unwrap();

        // Create initial files
        tokio::fs::write(temp_dir.path().join("file1.txt"), "original1")
            .await
            .unwrap();
        tokio::fs::write(temp_dir.path().join("file2.txt"), "original2")
            .await
            .unwrap();

        let manager = WorkspaceManager::new(temp_dir.path(), ResetStrategy::Copy)
            .await
            .unwrap();

        // Modify files
        tokio::fs::write(temp_dir.path().join("file1.txt"), "modified1")
            .await
            .unwrap();
        tokio::fs::remove_file(temp_dir.path().join("file2.txt"))
            .await
            .unwrap();
        tokio::fs::write(temp_dir.path().join("newfile.txt"), "new")
            .await
            .unwrap();

        // Reset should restore from backup
        manager.reset().await.unwrap();

        // Original files should be restored
        let content1 = tokio::fs::read_to_string(temp_dir.path().join("file1.txt"))
            .await
            .unwrap();
        assert_eq!(content1, "original1");

        let content2 = tokio::fs::read_to_string(temp_dir.path().join("file2.txt"))
            .await
            .unwrap();
        assert_eq!(content2, "original2");

        // New file might or might not exist depending on cp vs rsync behavior
        // We're just testing the basic restore functionality
    }

    #[tokio::test]
    async fn test_copy_directory_basic() {
        let src = TempDir::new().unwrap();
        let dest = TempDir::new().unwrap();

        // Create source content
        tokio::fs::write(src.path().join("file.txt"), "content")
            .await
            .unwrap();
        tokio::fs::create_dir(src.path().join("subdir"))
            .await
            .unwrap();
        tokio::fs::write(src.path().join("subdir/nested.txt"), "nested")
            .await
            .unwrap();

        // Copy
        let dest_path = dest.path().join("copied");
        WorkspaceManager::copy_directory(src.path(), &dest_path)
            .await
            .unwrap();

        // Verify
        assert!(dest_path.join("file.txt").exists());
        assert!(dest_path.join("subdir/nested.txt").exists());

        let content = tokio::fs::read_to_string(dest_path.join("file.txt"))
            .await
            .unwrap();
        assert_eq!(content, "content");
    }

    #[tokio::test]
    async fn test_clear_directory() {
        let temp_dir = TempDir::new().unwrap();

        // Create files and directories
        tokio::fs::write(temp_dir.path().join("file.txt"), "content")
            .await
            .unwrap();
        tokio::fs::create_dir(temp_dir.path().join("subdir"))
            .await
            .unwrap();
        tokio::fs::write(temp_dir.path().join("subdir/nested.txt"), "nested")
            .await
            .unwrap();

        // Clear
        WorkspaceManager::clear_directory(temp_dir.path())
            .await
            .unwrap();

        // Directory should be empty but still exist
        assert!(temp_dir.path().exists());
        let mut entries = tokio::fs::read_dir(temp_dir.path()).await.unwrap();
        assert!(entries.next_entry().await.unwrap().is_none());
    }

    #[tokio::test]
    async fn test_workspace_path_accessor() {
        let temp_dir = TempDir::new().unwrap();

        let manager = WorkspaceManager::new(temp_dir.path(), ResetStrategy::None)
            .await
            .unwrap();

        assert_eq!(manager.workspace_path(), temp_dir.path());
    }

    #[tokio::test]
    async fn test_workspace_manager_cleanup() {
        let temp_dir = TempDir::new().unwrap();
        tokio::fs::write(temp_dir.path().join("test.txt"), "content")
            .await
            .unwrap();

        let manager = WorkspaceManager::new(temp_dir.path(), ResetStrategy::Copy)
            .await
            .unwrap();

        let backup_path = manager.backup_path.clone().unwrap();
        assert!(backup_path.exists());

        // Cleanup should remove backup
        manager.cleanup().await;

        assert!(!backup_path.exists());
    }

    #[tokio::test]
    async fn test_create_copy_workspace() {
        let temp_dir = TempDir::new().unwrap();
        let output_dir = TempDir::new().unwrap();

        // Create source content
        tokio::fs::write(temp_dir.path().join("source.txt"), "source content")
            .await
            .unwrap();

        let manager = WorkspaceManager::new(temp_dir.path(), ResetStrategy::Copy)
            .await
            .unwrap();

        let isolated = manager
            .create_isolated_workspace("test-scenario", 1, output_dir.path())
            .await
            .unwrap();

        // Should create copy in output directory
        assert!(isolated.path.exists());
        assert!(isolated.path.join("source.txt").exists());
        assert!(!isolated.is_worktree);

        // Path should be in the expected location
        assert!(isolated.path.to_string_lossy().contains("test-scenario"));
        assert!(isolated.path.to_string_lossy().contains("run_1_workspace"));
    }
}
