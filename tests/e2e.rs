//! End-to-end tests for the benchmark tool.
//!
//! These tests require a working Docker or Podman runtime and are marked as `#[ignore]`.
//! Run them with: `cargo test --test e2e -- --ignored`

use std::path::PathBuf;
use std::process::Command;
use tempfile::TempDir;

/// Check if a container runtime is available
fn available_runtime() -> Option<&'static str> {
    // Try Docker first
    if Command::new("docker")
        .args(["ps"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        return Some("docker");
    }

    // Try Podman
    if Command::new("podman")
        .args(["ps"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        return Some("podman");
    }

    None
}

/// Get the path to the benchmark binary
fn bench_binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_mcp-coder-bench"))
}

/// Create a minimal valid configuration file
fn create_minimal_config(dir: &TempDir) -> PathBuf {
    let config_content = format!(
        r#"name: "E2E Test"
scenarios:
  - name: "test"
    mcp_config: {{}}
task:
  prompt_file: "{}/prompt.md"
  workspace: "{}/workspace"
  timeout_seconds: 60
  reset_strategy: "none"
execution:
  runs_per_scenario: 1
  parallelism: 1
output:
  directory: "{}/results"
  formats: ["json"]
"#,
        dir.path().display(),
        dir.path().display(),
        dir.path().display()
    );

    let config_path = dir.path().join("config.yaml");
    std::fs::write(&config_path, config_content).unwrap();
    config_path
}

/// Create a minimal prompt file
fn create_prompt(dir: &TempDir) -> PathBuf {
    let prompt_path = dir.path().join("prompt.md");
    std::fs::write(&prompt_path, "Echo 'hello world' and exit").unwrap();
    prompt_path
}

/// Create a workspace directory
fn create_workspace(dir: &TempDir) -> PathBuf {
    let workspace = dir.path().join("workspace");
    std::fs::create_dir_all(&workspace).unwrap();

    // Create a dummy file
    std::fs::write(workspace.join("README.md"), "# Test Workspace").unwrap();

    workspace
}

/// E2E test: Validate command succeeds with valid config
#[test]
#[ignore]
fn test_e2e_validate_command() {
    let runtime = match available_runtime() {
        Some(r) => r,
        None => {
            eprintln!("Skipping E2E test: no container runtime available");
            return;
        }
    };

    let temp_dir = TempDir::new().unwrap();
    let _config_path = create_minimal_config(&temp_dir);
    create_prompt(&temp_dir);
    create_workspace(&temp_dir);

    // Run validate command
    let output = Command::new(bench_binary())
        .args([
            "validate",
            "-c",
            temp_dir.path().join("config.yaml").to_str().unwrap(),
            "--runtime",
            runtime,
        ])
        .env("ANTHROPIC_API_KEY", "test-key-for-validation")
        .output()
        .expect("Failed to execute validate command");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    println!("stdout: {}", stdout);
    println!("stderr: {}", stderr);

    // Should pass validation (at least config parsing)
    assert!(
        stdout.contains("[PASS]") || stdout.contains("Validation"),
        "Expected validation output, got: {}",
        stdout
    );
}

/// E2E test: Init command generates valid config
#[test]
fn test_e2e_init_command() {
    let output = Command::new(bench_binary())
        .args(["init"])
        .output()
        .expect("Failed to execute init command");

    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(output.status.success(), "Init command failed");
    assert!(
        stdout.contains("name:"),
        "Init should output YAML config with name"
    );
    assert!(
        stdout.contains("scenarios:"),
        "Init should output YAML config with scenarios"
    );
    assert!(
        stdout.contains("task:"),
        "Init should output YAML config with task"
    );
}

/// E2E test: Help command works
#[test]
fn test_e2e_help_command() {
    let output = Command::new(bench_binary())
        .args(["--help"])
        .output()
        .expect("Failed to execute help command");

    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(output.status.success(), "Help command failed");
    assert!(
        stdout.contains("mcp-coder-bench"),
        "Help should mention program name"
    );
    assert!(stdout.contains("run"), "Help should list run command");
    assert!(
        stdout.contains("analyze"),
        "Help should list analyze command"
    );
    assert!(
        stdout.contains("compare"),
        "Help should list compare command"
    );
    assert!(
        stdout.contains("validate"),
        "Help should list validate command"
    );
}

/// E2E test: Validate fails gracefully with missing config
#[test]
fn test_e2e_validate_missing_config() {
    let output = Command::new(bench_binary())
        .args(["validate", "-c", "/nonexistent/config.yaml"])
        .output()
        .expect("Failed to execute validate command");

    let stdout = String::from_utf8_lossy(&output.stdout);

    // Should show failure
    assert!(
        stdout.contains("[FAIL]") || stdout.contains("not found"),
        "Expected failure message for missing config"
    );
}

/// E2E test: Runtime connection and build context creation work
#[tokio::test]
#[ignore]
async fn test_e2e_runtime_and_build_context() {
    use mcp_coder_bench::config::{ContainerConfig, Scenario};
    use mcp_coder_bench::container::{ContainerRuntime, ImageBuilder};

    let runtime_name = match available_runtime() {
        Some(r) => r,
        None => {
            eprintln!("Skipping E2E test: no container runtime available");
            return;
        }
    };

    // Detect and connect to runtime
    let runtime = ContainerRuntime::detect(runtime_name)
        .await
        .expect("Failed to detect runtime");

    println!("Using runtime: {}", runtime.name());

    let client = runtime
        .connect()
        .await
        .expect("Failed to connect to runtime");

    // Verify we can ping the runtime
    client.ping().await.expect("Failed to ping runtime");
    println!("Runtime ping successful");

    // Create a test scenario
    let scenario = Scenario {
        name: "test-build".to_string(),
        description: "Test scenario for image building".to_string(),
        mcp_config: Default::default(),
        env: Default::default(),
    };

    // Verify we can create a build context
    let image_builder = ImageBuilder::new_dummy();
    let container_config = ContainerConfig::default();
    let context = image_builder
        .create_build_context(&scenario, &container_config)
        .expect("Failed to create build context");

    // Verify the context contains a Dockerfile
    assert!(!context.is_empty(), "Build context should not be empty");
    println!("Build context created: {} bytes", context.len());

    // Check if the benchmark image already exists
    let image_tag = "mcp-coder-bench:latest";
    let exists = client
        .image_exists(image_tag)
        .await
        .expect("Failed to check image");
    println!(
        "Image {} exists: {}",
        image_tag,
        if exists { "yes" } else { "no" }
    );
}

/// E2E test: Dry-run flag works
#[test]
#[ignore]
fn test_e2e_dry_run_flag() {
    let runtime = match available_runtime() {
        Some(r) => r,
        None => {
            eprintln!("Skipping E2E test: no container runtime available");
            return;
        }
    };

    let temp_dir = TempDir::new().unwrap();
    let _config_path = create_minimal_config(&temp_dir);
    create_prompt(&temp_dir);
    create_workspace(&temp_dir);

    // Run with --dry-run flag
    let output = Command::new(bench_binary())
        .args([
            "run",
            "-c",
            temp_dir.path().join("config.yaml").to_str().unwrap(),
            "--runtime",
            runtime,
            "--dry-run",
        ])
        .env("ANTHROPIC_API_KEY", "test-key-for-validation")
        .output()
        .expect("Failed to execute run --dry-run command");

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    println!("stdout: {}", stdout);
    println!("stderr: {}", stderr);

    // Should run validation, not actual benchmarks
    assert!(
        stdout.contains("Validation") || stdout.contains("[PASS]") || stdout.contains("[FAIL]"),
        "Expected validation output for --dry-run"
    );
}
