//! Validation command implementation (dry-run mode).

use anyhow::Result;
use std::path::Path;

use crate::auth::{OAuthTokenSource, check_oauth_token_detailed};
use crate::config::BenchmarkConfig;
use crate::container::ContainerRuntime;

use super::ValidateArgs;

/// Validation result for a single check
#[derive(Debug)]
pub struct ValidationResult {
    pub name: String,
    pub passed: bool,
    pub message: String,
}

impl ValidationResult {
    pub fn pass(name: &str, message: &str) -> Self {
        Self {
            name: name.to_string(),
            passed: true,
            message: message.to_string(),
        }
    }

    pub fn fail(name: &str, message: &str) -> Self {
        Self {
            name: name.to_string(),
            passed: false,
            message: message.to_string(),
        }
    }
}

/// Execute the validate command
pub async fn execute(args: ValidateArgs) -> Result<()> {
    println!("Validating configuration...\n");

    let mut results = Vec::new();

    // Check 1: Config file exists
    results.push(check_config_exists(&args.config));
    if !results.last().unwrap().passed {
        print_results(&results);
        print_summary(&results);
        return Ok(());
    }

    // Check 2: Config file syntax
    let config = match check_config_syntax(&args.config) {
        Ok((result, config)) => {
            results.push(result);
            config
        }
        Err(result) => {
            results.push(result);
            print_results(&results);
            print_summary(&results);
            return Ok(());
        }
    };

    // Check 3: Container runtime
    results.push(check_container_runtime(&args.runtime).await);

    // Check 4: Workspace directory
    results.push(check_workspace(&config.task.workspace));

    // Check 5: Prompt file
    results.push(check_prompt_file(&config.task.prompt_file));

    // Check 6: Git repository (if reset_strategy = git)
    if config.task.reset_strategy == "git" {
        results.push(check_git_repo(&config.task.workspace));
    }

    // Check 7: Authentication (API key or Claude Max credentials)
    results.push(check_authentication(&config));

    // Check 8: Image exists (if --check-image)
    if args.check_image {
        results.push(check_image_exists(&args.runtime).await);
    }

    // Print results and summary
    print_results(&results);
    print_summary(&results);

    Ok(())
}

fn print_results(results: &[ValidationResult]) {
    for result in results {
        let status = if result.passed { "[PASS]" } else { "[FAIL]" };
        let color = if result.passed {
            "\x1b[32m"
        } else {
            "\x1b[31m"
        };
        println!(
            "{}{}\x1b[0m {} - {}",
            color, status, result.name, result.message
        );
    }
}

fn print_summary(results: &[ValidationResult]) {
    let passed = results.iter().filter(|r| r.passed).count();
    let total = results.len();
    let has_errors = results.iter().any(|r| !r.passed);

    println!();
    if has_errors {
        println!("Validation failed: {} of {} checks passed", passed, total);
        std::process::exit(1);
    } else {
        println!("Validation passed: {} of {} checks passed", passed, total);
        println!("\nConfiguration is ready for benchmark execution.");
    }
}

fn check_config_exists(path: &Path) -> ValidationResult {
    if path.exists() {
        ValidationResult::pass("Config file", &format!("Found at {:?}", path))
    } else {
        ValidationResult::fail(
            "Config file",
            &format!(
                "Not found: {:?}\n       Create with: mcp-coder-bench init > {:?}",
                path, path
            ),
        )
    }
}

fn check_config_syntax(
    path: &Path,
) -> std::result::Result<(ValidationResult, BenchmarkConfig), ValidationResult> {
    match BenchmarkConfig::load(path) {
        Ok(config) => Ok((
            ValidationResult::pass("Config syntax", "Valid YAML configuration"),
            config,
        )),
        Err(e) => Err(ValidationResult::fail(
            "Config syntax",
            &format!("Invalid: {}", e),
        )),
    }
}

async fn check_container_runtime(runtime: &str) -> ValidationResult {
    match ContainerRuntime::detect(runtime).await {
        Ok(detected) => ValidationResult::pass(
            "Container runtime",
            &format!("{} is available and responding", detected.name()),
        ),
        Err(e) => ValidationResult::fail("Container runtime", &format!("{}", e)),
    }
}

fn check_workspace(workspace: &Path) -> ValidationResult {
    if workspace.exists() {
        if workspace.is_dir() {
            ValidationResult::pass("Workspace", &format!("Directory exists: {:?}", workspace))
        } else {
            ValidationResult::fail(
                "Workspace",
                &format!("{:?} exists but is not a directory", workspace),
            )
        }
    } else {
        ValidationResult::fail(
            "Workspace",
            &format!(
                "Directory not found: {:?}\n       Create with: mkdir -p {:?}",
                workspace, workspace
            ),
        )
    }
}

fn check_prompt_file(path: &Path) -> ValidationResult {
    if path.exists() {
        if path.is_file() {
            ValidationResult::pass("Prompt file", &format!("Found at {:?}", path))
        } else {
            ValidationResult::fail(
                "Prompt file",
                &format!("{:?} exists but is not a file", path),
            )
        }
    } else {
        ValidationResult::fail("Prompt file", &format!("Not found: {:?}", path))
    }
}

fn check_git_repo(workspace: &Path) -> ValidationResult {
    let git_dir = workspace.join(".git");
    if git_dir.exists() {
        ValidationResult::pass("Git repository", "Workspace is a git repository")
    } else {
        ValidationResult::fail(
            "Git repository",
            &format!(
                "Workspace is not a git repository (required for reset_strategy=git)\n       \
                Initialize with: cd {:?} && git init && git add . && git commit -m 'initial'\n       \
                Or change reset_strategy to 'copy' or 'none'",
                workspace
            ),
        )
    }
}

fn check_authentication(config: &BenchmarkConfig) -> ValidationResult {
    // Check for API key
    let api_key_set = match std::env::var("ANTHROPIC_API_KEY") {
        Ok(key) if !key.is_empty() => Some(key),
        _ => None,
    };

    // Check for Claude subscription auth using shared auth module
    let oauth_result = check_oauth_token_detailed(config);

    match (api_key_set, oauth_result.source) {
        (Some(key), _) => {
            // API key is set (preferred)
            let masked: String = if key.len() > 8 {
                format!("{}...{}", &key[..4], &key[key.len() - 4..])
            } else {
                "****".to_string()
            };
            ValidationResult::pass("Authentication", &format!("Using API key ({})", masked))
        }
        (None, Some(source)) => {
            // Claude subscription enabled and token found
            let source_desc = match source {
                OAuthTokenSource::Config => "token from config",
                OAuthTokenSource::Environment => "token from CLAUDE_CODE_OAUTH_TOKEN",
                OAuthTokenSource::Keychain => "token from macOS Keychain",
            };
            ValidationResult::pass(
                "Authentication",
                &format!("Using Claude Max/Pro subscription ({})", source_desc),
            )
        }
        (None, None) if oauth_result.subscription_enabled => {
            // Claude subscription enabled but no token found
            // Build a helpful message based on what was checked
            let mut msg = "Claude subscription enabled but no OAuth token found".to_string();

            if let Some(warning) = &oauth_result.keychain_warning {
                msg.push_str(&format!("\n       Note: {}", warning));
            }

            msg.push_str(
                "\n       \
                Provide token via:\n       \
                1. oauth_token in config auth section\n       \
                2. CLAUDE_CODE_OAUTH_TOKEN environment variable",
            );

            if cfg!(target_os = "macos") {
                msg.push_str("\n       3. Run 'claude login' (stores in macOS Keychain)");
            }

            ValidationResult::fail("Authentication", &msg)
        }
        (None, None) => {
            // No authentication configured
            ValidationResult::fail(
                "Authentication",
                "No authentication configured\n       \
                Either:\n       \
                1. Set API key: export ANTHROPIC_API_KEY=sk-ant-...\n       \
                2. Or enable Claude subscription: auth.use_claude_subscription: true",
            )
        }
    }
}

async fn check_image_exists(runtime: &str) -> ValidationResult {
    let image_tag = "mcp-coder-bench:latest";

    match ContainerRuntime::detect(runtime).await {
        Ok(detected) => match detected.connect().await {
            Ok(client) => match client.image_exists(image_tag).await {
                Ok(true) => ValidationResult::pass(
                    "Container image",
                    &format!("Image {} exists", image_tag),
                ),
                Ok(false) => ValidationResult::fail(
                    "Container image",
                    &format!(
                        "Image {} not found\n       It will be built automatically on first run",
                        image_tag
                    ),
                ),
                Err(e) => ValidationResult::fail(
                    "Container image",
                    &format!("Failed to check image: {}", e),
                ),
            },
            Err(e) => ValidationResult::fail(
                "Container image",
                &format!("Failed to connect to runtime: {}", e),
            ),
        },
        Err(e) => ValidationResult::fail(
            "Container image",
            &format!("Cannot check image (no runtime): {}", e),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serial_test::serial;
    use tempfile::TempDir;

    #[test]
    fn test_check_config_exists() {
        let temp_dir = TempDir::new().unwrap();
        let config_path = temp_dir.path().join("config.yaml");

        // File doesn't exist
        let result = check_config_exists(&config_path);
        assert!(!result.passed);

        // Create file
        std::fs::write(&config_path, "test").unwrap();
        let result = check_config_exists(&config_path);
        assert!(result.passed);
    }

    #[test]
    fn test_check_workspace() {
        let temp_dir = TempDir::new().unwrap();

        // Directory exists
        let result = check_workspace(temp_dir.path());
        assert!(result.passed);

        // Directory doesn't exist
        let nonexistent = temp_dir.path().join("nonexistent");
        let result = check_workspace(&nonexistent);
        assert!(!result.passed);
    }

    #[test]
    fn test_check_git_repo() {
        let temp_dir = TempDir::new().unwrap();

        // Not a git repo
        let result = check_git_repo(temp_dir.path());
        assert!(!result.passed);

        // Create .git directory
        std::fs::create_dir(temp_dir.path().join(".git")).unwrap();
        let result = check_git_repo(temp_dir.path());
        assert!(result.passed);
    }

    #[test]
    fn test_check_prompt_file_exists() {
        let temp_dir = TempDir::new().unwrap();
        let prompt_path = temp_dir.path().join("prompt.md");

        // File doesn't exist
        let result = check_prompt_file(&prompt_path);
        assert!(!result.passed);
        assert!(result.message.contains("Not found"));

        // Create file
        std::fs::write(&prompt_path, "# Task prompt").unwrap();
        let result = check_prompt_file(&prompt_path);
        assert!(result.passed);
        assert!(result.message.contains("Found at"));
    }

    #[test]
    fn test_check_prompt_file_is_directory() {
        let temp_dir = TempDir::new().unwrap();
        let dir_path = temp_dir.path().join("prompt_dir");

        // Create directory instead of file
        std::fs::create_dir(&dir_path).unwrap();

        let result = check_prompt_file(&dir_path);
        assert!(!result.passed);
        assert!(result.message.contains("not a file"));
    }

    #[test]
    fn test_check_workspace_is_file() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("workspace_file");

        // Create file instead of directory
        std::fs::write(&file_path, "content").unwrap();

        let result = check_workspace(&file_path);
        assert!(!result.passed);
        assert!(result.message.contains("not a directory"));
    }

    fn make_test_config(use_claude_subscription: bool) -> BenchmarkConfig {
        use crate::config::{
            AuthConfig, ContainerConfig, ExecutionConfig, OutputConfig, TaskConfig,
        };
        use std::path::PathBuf;

        BenchmarkConfig {
            name: "Test".to_string(),
            scenarios: vec![],
            task: TaskConfig {
                prompt_file: PathBuf::from("prompt.md"),
                workspace: PathBuf::from("workspace"),
                timeout_seconds: 60,
                reset_strategy: "none".to_string(),
            },
            container: ContainerConfig::default(),
            execution: ExecutionConfig::default(),
            output: OutputConfig::default(),
            auth: AuthConfig {
                use_claude_subscription,
                oauth_token: None,
            },
        }
    }

    // Note: These auth tests modify ANTHROPIC_API_KEY environment variable.
    // They use #[serial] to prevent interference with other tests.

    #[test]
    #[serial]
    fn test_check_authentication_with_api_key() {
        // Temporarily set a valid API key
        let original = std::env::var("ANTHROPIC_API_KEY").ok();
        // SAFETY: Environment variable operations are unsafe in multi-threaded tests
        unsafe {
            std::env::set_var("ANTHROPIC_API_KEY", "sk-ant-test123456789");
        }

        let config = make_test_config(false);
        let result = check_authentication(&config);
        assert!(result.passed);
        // Should mask the key
        assert!(result.message.contains("..."));
        assert!(result.message.contains("API key"));

        // Restore original
        // SAFETY: Restoring original state
        unsafe {
            if let Some(key) = original {
                std::env::set_var("ANTHROPIC_API_KEY", key);
            } else {
                std::env::remove_var("ANTHROPIC_API_KEY");
            }
        }
    }

    #[test]
    fn test_check_authentication_claude_subscription_with_token() {
        // This test verifies that Claude subscription can be used with an OAuth token

        let mut config = make_test_config(true);
        config.auth.oauth_token = Some("test-oauth-token".to_string());

        let result = check_authentication(&config);

        // Should pass (either via API key or Claude subscription)
        assert!(result.passed);

        // The message should indicate which auth method is being used
        // Either "API key" (if env var set) or "Claude Max" (if using subscription)
        assert!(
            result.message.contains("API key") || result.message.contains("Claude Max"),
            "Expected message to indicate authentication method, got: {}",
            result.message
        );
    }

    #[test]
    fn test_check_authentication_returns_validation_result() {
        // Basic test that the function returns a valid ValidationResult
        let config = make_test_config(false);
        let result = check_authentication(&config);

        // Just verify we get a proper result with a name and message
        assert_eq!(result.name, "Authentication");
        assert!(!result.message.is_empty());
    }

    #[test]
    #[serial]
    fn test_check_authentication_api_key_priority() {
        // API key should take priority over Claude Max auth
        let original = std::env::var("ANTHROPIC_API_KEY").ok();
        // SAFETY: Environment variable operations are unsafe in multi-threaded tests
        unsafe {
            std::env::set_var("ANTHROPIC_API_KEY", "sk-ant-priority-test");
        }

        // Even with Claude Max enabled, API key should be used
        let config = make_test_config(true);
        let result = check_authentication(&config);
        assert!(result.passed);
        assert!(result.message.contains("API key"));

        // Restore original
        // SAFETY: Restoring original state
        unsafe {
            if let Some(key) = original {
                std::env::set_var("ANTHROPIC_API_KEY", key);
            } else {
                std::env::remove_var("ANTHROPIC_API_KEY");
            }
        }
    }

    #[test]
    #[serial]
    fn test_check_authentication_masks_api_key() {
        let original = std::env::var("ANTHROPIC_API_KEY").ok();
        // SAFETY: Environment variable operations are unsafe in multi-threaded tests
        unsafe {
            std::env::set_var("ANTHROPIC_API_KEY", "sk-ant-secret-key-12345");
        }

        let config = make_test_config(false);
        let result = check_authentication(&config);

        // Should not contain the full key
        assert!(!result.message.contains("sk-ant-secret-key-12345"));
        // Should contain masked version
        assert!(result.message.contains("..."));

        // Restore original
        // SAFETY: Restoring original state
        unsafe {
            if let Some(key) = original {
                std::env::set_var("ANTHROPIC_API_KEY", key);
            } else {
                std::env::remove_var("ANTHROPIC_API_KEY");
            }
        }
    }

    #[test]
    fn test_validation_result_pass() {
        let result = ValidationResult::pass("Test", "Success message");
        assert!(result.passed);
        assert_eq!(result.name, "Test");
        assert_eq!(result.message, "Success message");
    }

    #[test]
    fn test_validation_result_fail() {
        let result = ValidationResult::fail("Test", "Failure message");
        assert!(!result.passed);
        assert_eq!(result.name, "Test");
        assert_eq!(result.message, "Failure message");
    }

    #[test]
    fn test_check_config_syntax_valid() {
        let temp_dir = TempDir::new().unwrap();
        let config_path = temp_dir.path().join("config.yaml");

        // Create valid config
        let valid_config = r#"
name: "Test"
scenarios:
  - name: "baseline"
    mcp_config: {}
task:
  prompt_file: "prompt.md"
  workspace: "test/"
"#;
        std::fs::write(&config_path, valid_config).unwrap();

        let result = check_config_syntax(&config_path);
        assert!(result.is_ok());
        let (validation, config) = result.unwrap();
        assert!(validation.passed);
        assert_eq!(config.name, "Test");
    }

    #[test]
    fn test_check_config_syntax_invalid() {
        let temp_dir = TempDir::new().unwrap();
        let config_path = temp_dir.path().join("config.yaml");

        // Create invalid config (missing required fields)
        let invalid_config = r#"
name: "Test"
# Missing scenarios and task
"#;
        std::fs::write(&config_path, invalid_config).unwrap();

        let result = check_config_syntax(&config_path);
        assert!(result.is_err());
        let validation = result.unwrap_err();
        assert!(!validation.passed);
        assert!(validation.message.contains("Invalid"));
    }
}
