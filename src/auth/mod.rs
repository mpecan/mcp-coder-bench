//! Authentication module for OAuth token handling.
//!
//! Provides centralized OAuth token retrieval from multiple sources:
//! - Config file (auth.oauth_token)
//! - Environment variable (CLAUDE_CODE_OAUTH_TOKEN)
//! - macOS Keychain ("Claude Code-credentials")

use anyhow::{Context, Result};
use tracing::{debug, info, warn};

#[cfg(target_os = "macos")]
use std::process::Command;

use crate::config::BenchmarkConfig;

/// OAuth token source for better error messages and logging
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OAuthTokenSource {
    /// Token from config file (auth.oauth_token)
    Config,
    /// Token from CLAUDE_CODE_OAUTH_TOKEN environment variable
    Environment,
    /// Token from macOS Keychain
    Keychain,
}

impl std::fmt::Display for OAuthTokenSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OAuthTokenSource::Config => write!(f, "config file"),
            OAuthTokenSource::Environment => {
                write!(f, "CLAUDE_CODE_OAUTH_TOKEN environment variable")
            }
            OAuthTokenSource::Keychain => write!(f, "macOS Keychain"),
        }
    }
}

/// Result of OAuth token retrieval
#[derive(Debug)]
pub struct OAuthToken {
    /// The validated OAuth token
    pub token: String,
    /// Where the token was retrieved from
    pub source: OAuthTokenSource,
}

/// Validate an OAuth token
///
/// Returns Ok(token) if valid, Err if invalid (empty, whitespace-only, or too long)
pub fn validate_oauth_token(token: &str, source: &str) -> Result<String> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        anyhow::bail!("OAuth token from {} is empty or whitespace-only", source);
    }
    // Sanity check: tokens shouldn't be absurdly long (prevent DOS from malformed input)
    if trimmed.len() > 10000 {
        anyhow::bail!(
            "OAuth token from {} is too long ({} bytes, max 10000)",
            source,
            trimmed.len()
        );
    }
    Ok(trimmed.to_string())
}

/// Get OAuth token for Claude subscription authentication
///
/// Tries in order:
/// 1. Token from config (auth.oauth_token)
/// 2. Environment variable (CLAUDE_CODE_OAUTH_TOKEN)
/// 3. macOS Keychain ("Claude Code-credentials")
///
/// # Returns
/// - `Ok(None)` if `use_claude_subscription` is false
/// - `Ok(Some(OAuthToken))` if a valid token was found
/// - `Err` if subscription enabled but no valid token found
pub fn get_oauth_token(config: &BenchmarkConfig) -> Result<Option<OAuthToken>> {
    if !config.auth.use_claude_subscription {
        return Ok(None);
    }

    // 1. Check config file
    if let Some(token) = &config.auth.oauth_token {
        let validated = validate_oauth_token(token, "config file")?;
        debug!("Using OAuth token from config file");
        return Ok(Some(OAuthToken {
            token: validated,
            source: OAuthTokenSource::Config,
        }));
    }

    // 2. Check environment variable
    if let Ok(token) = std::env::var("CLAUDE_CODE_OAUTH_TOKEN")
        && !token.trim().is_empty()
    {
        let validated = validate_oauth_token(&token, "environment variable")?;
        debug!("Using OAuth token from CLAUDE_CODE_OAUTH_TOKEN environment variable");
        return Ok(Some(OAuthToken {
            token: validated,
            source: OAuthTokenSource::Environment,
        }));
    }

    // 3. Try macOS Keychain
    if cfg!(target_os = "macos") {
        match get_token_from_keychain() {
            Ok(Some(token)) => {
                let validated = validate_oauth_token(&token, "macOS Keychain")?;
                info!("Retrieved OAuth token from macOS Keychain");
                return Ok(Some(OAuthToken {
                    token: validated,
                    source: OAuthTokenSource::Keychain,
                }));
            }
            Ok(None) => {
                debug!("No OAuth token found in macOS Keychain");
            }
            Err(e) => {
                warn!(error = %e, "Failed to read from macOS Keychain");
            }
        }
    }

    // Claude subscription enabled but no token found
    anyhow::bail!(
        "Claude subscription enabled but no OAuth token found.\n\n\
        Provide the token via one of these methods:\n\n\
        1. Add oauth_token in your config file:\n\
        \n\
           auth:\n\
             use_claude_subscription: true\n\
             oauth_token: \"your-token-here\"\n\
        \n\
        2. Set CLAUDE_CODE_OAUTH_TOKEN environment variable:\n\
        \n\
           export CLAUDE_CODE_OAUTH_TOKEN=\"your-token-here\"\n\
        \n\
        3. On macOS: Log in with 'claude' CLI (stores in Keychain):\n\
        \n\
           claude login"
    )
}

/// Result of checking OAuth token availability
#[derive(Debug)]
pub struct OAuthCheckResult {
    /// The source where the token was found, if any
    pub source: Option<OAuthTokenSource>,
    /// Whether subscription mode is enabled
    pub subscription_enabled: bool,
    /// Whether Keychain was checked (only true on macOS)
    pub keychain_checked: bool,
    /// Warning message if Keychain check had issues
    pub keychain_warning: Option<String>,
}

/// Check if a valid OAuth token is available without retrieving it
///
/// Used by validation to report token source without exposing the token.
/// Returns detailed information about the check including warnings.
pub fn check_oauth_token_available(config: &BenchmarkConfig) -> Option<OAuthTokenSource> {
    check_oauth_token_detailed(config).source
}

/// Check if a valid OAuth token is available with detailed results
///
/// Returns detailed information about what was checked and any warnings.
pub fn check_oauth_token_detailed(config: &BenchmarkConfig) -> OAuthCheckResult {
    if !config.auth.use_claude_subscription {
        return OAuthCheckResult {
            source: None,
            subscription_enabled: false,
            keychain_checked: false,
            keychain_warning: None,
        };
    }

    // 1. Check config file
    if config.auth.oauth_token.is_some() {
        return OAuthCheckResult {
            source: Some(OAuthTokenSource::Config),
            subscription_enabled: true,
            keychain_checked: false,
            keychain_warning: None,
        };
    }

    // 2. Check environment variable
    if let Ok(token) = std::env::var("CLAUDE_CODE_OAUTH_TOKEN")
        && !token.trim().is_empty()
    {
        return OAuthCheckResult {
            source: Some(OAuthTokenSource::Environment),
            subscription_enabled: true,
            keychain_checked: false,
            keychain_warning: None,
        };
    }

    // 3. Check macOS Keychain (without extracting the full token)
    #[cfg(target_os = "macos")]
    {
        let keychain_result = check_keychain_has_token();
        if keychain_result {
            return OAuthCheckResult {
                source: Some(OAuthTokenSource::Keychain),
                subscription_enabled: true,
                keychain_checked: true,
                keychain_warning: None,
            };
        }
        // Keychain was checked but no token found
        OAuthCheckResult {
            source: None,
            subscription_enabled: true,
            keychain_checked: true,
            keychain_warning: Some(
                "Keychain entry 'Claude Code-credentials' not found. \
                Run 'claude login' to authenticate."
                    .to_string(),
            ),
        }
    }

    #[cfg(not(target_os = "macos"))]
    OAuthCheckResult {
        source: None,
        subscription_enabled: true,
        keychain_checked: false,
        keychain_warning: Some(
            "Keychain authentication is only available on macOS. \
            Use oauth_token or CLAUDE_CODE_OAUTH_TOKEN instead."
                .to_string(),
        ),
    }
}

/// Parse OAuth token from Keychain JSON credentials
///
/// Extracts the `claudeAiOauth.accessToken` field from the JSON.
/// Returns Ok(Some(token)) if found, Ok(None) if the field is missing,
/// or Err if the JSON is invalid.
pub fn parse_keychain_credentials(json_str: &str) -> Result<Option<String>> {
    if json_str.trim().is_empty() {
        return Ok(None);
    }

    let creds: serde_json::Value =
        serde_json::from_str(json_str).context("Failed to parse keychain credentials as JSON")?;

    // Extract claudeAiOauth.accessToken
    let token = creds
        .get("claudeAiOauth")
        .and_then(|oauth| oauth.get("accessToken"))
        .and_then(|t| t.as_str())
        .map(|s| s.to_string());

    Ok(token)
}

/// Timeout for keychain security command (5 seconds)
#[cfg(target_os = "macos")]
const KEYCHAIN_TIMEOUT_SECS: u64 = 5;

/// Extract OAuth access token from macOS Keychain
#[cfg(target_os = "macos")]
pub fn get_token_from_keychain() -> Result<Option<String>> {
    use std::time::Duration;

    let mut child = Command::new("security")
        .args([
            "find-generic-password",
            "-s",
            "Claude Code-credentials",
            "-w",
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .context("Failed to spawn 'security' command")?;

    // Wait for the command with a timeout
    let timeout = Duration::from_secs(KEYCHAIN_TIMEOUT_SECS);
    let start = std::time::Instant::now();

    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                // Process exited
                if !status.success() {
                    // Keychain entry not found or access denied
                    return Ok(None);
                }

                let output = child
                    .wait_with_output()
                    .context("Failed to read command output")?;

                let json_str = String::from_utf8(output.stdout)
                    .context("Invalid UTF-8 in keychain output")?
                    .trim()
                    .to_string();

                return parse_keychain_credentials(&json_str);
            }
            Ok(None) => {
                // Still running, check timeout
                if start.elapsed() > timeout {
                    // Kill the process and return error
                    let _ = child.kill();
                    anyhow::bail!(
                        "Keychain access timed out after {} seconds. \
                        This may happen if a permission dialog was shown.",
                        KEYCHAIN_TIMEOUT_SECS
                    );
                }
                // Sleep briefly before checking again
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                return Err(e).context("Failed to wait for 'security' command");
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
pub fn get_token_from_keychain() -> Result<Option<String>> {
    // Keychain extraction only supported on macOS
    Ok(None)
}

/// Check if macOS Keychain has a token (without extracting it)
#[cfg(target_os = "macos")]
fn check_keychain_has_token() -> bool {
    use std::time::Duration;

    let child = Command::new("security")
        .args(["find-generic-password", "-s", "Claude Code-credentials"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();

    let mut child = match child {
        Ok(c) => c,
        Err(_) => return false,
    };

    // Wait with timeout
    let timeout = Duration::from_secs(KEYCHAIN_TIMEOUT_SECS);
    let start = std::time::Instant::now();

    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    return false;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => return false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AuthConfig, ContainerConfig, ExecutionConfig, OutputConfig, TaskConfig};
    use tempfile::TempDir;

    fn make_auth_test_config(
        workspace: &std::path::Path,
        prompt: &std::path::Path,
        use_claude_subscription: bool,
        oauth_token: Option<String>,
    ) -> BenchmarkConfig {
        BenchmarkConfig {
            name: "Test".to_string(),
            scenarios: vec![],
            task: TaskConfig {
                prompt_file: prompt.to_path_buf(),
                workspace: workspace.to_path_buf(),
                timeout_seconds: 60,
                reset_strategy: "none".to_string(),
            },
            container: ContainerConfig::default(),
            execution: ExecutionConfig::default(),
            output: OutputConfig::default(),
            auth: AuthConfig {
                use_claude_subscription,
                oauth_token,
            },
        }
    }

    #[test]
    fn test_oauth_token_source_display() {
        assert_eq!(format!("{}", OAuthTokenSource::Config), "config file");
        assert_eq!(
            format!("{}", OAuthTokenSource::Environment),
            "CLAUDE_CODE_OAUTH_TOKEN environment variable"
        );
        assert_eq!(format!("{}", OAuthTokenSource::Keychain), "macOS Keychain");
    }

    #[test]
    fn test_validate_oauth_token_valid() {
        let result = validate_oauth_token("valid-token-123", "test");
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "valid-token-123");
    }

    #[test]
    fn test_validate_oauth_token_trims_whitespace() {
        let result = validate_oauth_token("  valid-token  ", "test");
        assert!(result.is_ok());
        assert_eq!(result.unwrap(), "valid-token");
    }

    #[test]
    fn test_validate_oauth_token_rejects_empty() {
        let result = validate_oauth_token("", "test");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("empty"));
    }

    #[test]
    fn test_validate_oauth_token_rejects_whitespace_only() {
        let result = validate_oauth_token("   \n\t  ", "test");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("empty"));
    }

    #[test]
    fn test_validate_oauth_token_rejects_too_long() {
        let long_token = "x".repeat(10001);
        let result = validate_oauth_token(&long_token, "test");
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("too long"));
    }

    #[test]
    fn test_get_oauth_token_disabled_returns_none() {
        let temp_dir = TempDir::new().unwrap();
        let workspace = temp_dir.path().join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let prompt = temp_dir.path().join("prompt.md");
        std::fs::write(&prompt, "test").unwrap();

        let config = make_auth_test_config(&workspace, &prompt, false, None);
        let result = get_oauth_token(&config).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_get_oauth_token_from_config() {
        let temp_dir = TempDir::new().unwrap();
        let workspace = temp_dir.path().join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let prompt = temp_dir.path().join("prompt.md");
        std::fs::write(&prompt, "test").unwrap();

        let config = make_auth_test_config(
            &workspace,
            &prompt,
            true,
            Some("config-token-123".to_string()),
        );

        let result = get_oauth_token(&config).unwrap();
        assert!(result.is_some());
        let oauth = result.unwrap();
        assert_eq!(oauth.token, "config-token-123");
        assert_eq!(oauth.source, OAuthTokenSource::Config);
    }

    #[test]
    fn test_get_oauth_token_rejects_empty_config_token() {
        let temp_dir = TempDir::new().unwrap();
        let workspace = temp_dir.path().join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let prompt = temp_dir.path().join("prompt.md");
        std::fs::write(&prompt, "test").unwrap();

        let config = make_auth_test_config(&workspace, &prompt, true, Some("".to_string()));

        let result = get_oauth_token(&config);
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("empty"));
    }

    #[test]
    fn test_get_oauth_token_trims_config_token() {
        let temp_dir = TempDir::new().unwrap();
        let workspace = temp_dir.path().join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let prompt = temp_dir.path().join("prompt.md");
        std::fs::write(&prompt, "test").unwrap();

        let config = make_auth_test_config(
            &workspace,
            &prompt,
            true,
            Some("  valid-token  ".to_string()),
        );

        let result = get_oauth_token(&config).unwrap();
        assert!(result.is_some());
        let oauth = result.unwrap();
        assert_eq!(oauth.token, "valid-token");
    }

    #[test]
    fn test_check_oauth_token_available_disabled() {
        let temp_dir = TempDir::new().unwrap();
        let workspace = temp_dir.path().join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let prompt = temp_dir.path().join("prompt.md");
        std::fs::write(&prompt, "test").unwrap();

        let config = make_auth_test_config(&workspace, &prompt, false, None);
        let result = check_oauth_token_available(&config);
        assert!(result.is_none());
    }

    #[test]
    fn test_check_oauth_token_available_from_config() {
        let temp_dir = TempDir::new().unwrap();
        let workspace = temp_dir.path().join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let prompt = temp_dir.path().join("prompt.md");
        std::fs::write(&prompt, "test").unwrap();

        let config = make_auth_test_config(&workspace, &prompt, true, Some("token".to_string()));

        let result = check_oauth_token_available(&config);
        assert_eq!(result, Some(OAuthTokenSource::Config));
    }

    #[test]
    fn test_oauth_token_debug() {
        let token = OAuthToken {
            token: "test-token".to_string(),
            source: OAuthTokenSource::Config,
        };
        let debug_str = format!("{:?}", token);
        assert!(debug_str.contains("test-token"));
        assert!(debug_str.contains("Config"));
    }

    // Tests for parse_keychain_credentials

    #[test]
    fn test_parse_keychain_credentials_valid() {
        let json = r#"{
            "claudeAiOauth": {
                "accessToken": "test-oauth-token-123"
            }
        }"#;

        let result = super::parse_keychain_credentials(json).unwrap();
        assert_eq!(result, Some("test-oauth-token-123".to_string()));
    }

    #[test]
    fn test_parse_keychain_credentials_invalid_json() {
        let invalid_json = "not valid json {";

        let result = super::parse_keychain_credentials(invalid_json);
        assert!(result.is_err());
        let err = result.unwrap_err().to_string();
        assert!(err.contains("Failed to parse keychain credentials"));
    }

    #[test]
    fn test_parse_keychain_credentials_missing_claude_ai_oauth() {
        let json = r#"{
            "someOtherKey": {
                "accessToken": "should-not-be-found"
            }
        }"#;

        let result = super::parse_keychain_credentials(json).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_parse_keychain_credentials_missing_access_token() {
        let json = r#"{
            "claudeAiOauth": {
                "refreshToken": "some-refresh-token"
            }
        }"#;

        let result = super::parse_keychain_credentials(json).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_parse_keychain_credentials_null_access_token() {
        let json = r#"{
            "claudeAiOauth": {
                "accessToken": null
            }
        }"#;

        let result = super::parse_keychain_credentials(json).unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_parse_keychain_credentials_empty_string() {
        let result = super::parse_keychain_credentials("").unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_parse_keychain_credentials_whitespace_only() {
        let result = super::parse_keychain_credentials("   \n\t  ").unwrap();
        assert!(result.is_none());
    }

    #[test]
    fn test_parse_keychain_credentials_access_token_not_string() {
        let json = r#"{
            "claudeAiOauth": {
                "accessToken": 12345
            }
        }"#;

        let result = super::parse_keychain_credentials(json).unwrap();
        // accessToken is not a string, so it should return None
        assert!(result.is_none());
    }

    #[test]
    fn test_parse_keychain_credentials_nested_structure() {
        // Test the actual structure from Claude Code keychain
        let json = r#"{
            "claudeAiOauth": {
                "accessToken": "actual-oauth-token",
                "refreshToken": "some-refresh-token",
                "expiresAt": "2025-12-31T00:00:00Z"
            },
            "someOtherData": {
                "key": "value"
            }
        }"#;

        let result = super::parse_keychain_credentials(json).unwrap();
        assert_eq!(result, Some("actual-oauth-token".to_string()));
    }
}
