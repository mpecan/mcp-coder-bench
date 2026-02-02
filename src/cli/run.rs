//! Implementation of the `run` command.

use anyhow::{Context, Result};
use console::style;
use indicatif::{MultiProgress, ProgressBar};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, warn};

use crate::config::{BenchmarkConfig, Scenario};
use crate::container::{ContainerExecutor, ContainerRuntime};
use crate::metrics::{MetricsCollector, RunMetrics};
use crate::progress::ProgressDisplay;
use crate::report;
use crate::workspace::{IsolatedWorkspace, ResetStrategy, WorkspaceManager};

use super::RunArgs;

/// A work item for the worker pool
struct WorkItem {
    scenario: Scenario,
    run_number: u32,
    scenario_progress: ProgressBar,
}

/// Execute the benchmark run command
pub async fn execute(args: RunArgs, cancel_token: CancellationToken) -> Result<()> {
    // Load configuration first so we can check auth settings
    let config = BenchmarkConfig::load(&args.config)
        .with_context(|| format!("Failed to load config from {:?}", args.config))?;

    // Check for API key or Claude subscription auth
    let api_key_set = !std::env::var("ANTHROPIC_API_KEY")
        .unwrap_or_default()
        .is_empty();

    if !api_key_set && !config.auth.use_claude_subscription {
        anyhow::bail!(
            "Authentication not configured.\n\n\
            Claude Code requires authentication via one of these methods:\n\n\
            Option 1: API Key (pay-per-use)\n\
            \n\
              export ANTHROPIC_API_KEY=sk-ant-api03-...\n\
            \n\
            Option 2: Claude Max/Pro subscription (no API costs)\n\
            \n\
              Add to your config file:\n\
            \n\
              auth:\n\
                use_claude_subscription: true\n\
                oauth_token: \"your-oauth-token\"  # Optional if using Keychain\n\
            \n\
              Or set environment variable:\n\
            \n\
              export CLAUDE_CODE_OAUTH_TOKEN=\"your-oauth-token\"\n\
            \n\
              Or log in with claude CLI (macOS only, stores token in Keychain):\n\
            \n\
              claude login\n\
            \n\
            Run 'mcp-coder-bench validate' to check your configuration."
        );
    }

    println!(
        "{} {}",
        style("Benchmark:").bold().cyan(),
        style(&config.name).white()
    );

    // Detect container runtime
    let runtime = ContainerRuntime::detect(&args.runtime).await?;
    println!(
        "{} {}",
        style("Runtime:").bold().cyan(),
        style(runtime.name()).green()
    );

    // Filter scenarios if specified
    let scenarios: Vec<&Scenario> = if let Some(ref scenario_name) = args.scenario {
        config
            .scenarios
            .iter()
            .filter(|s| s.name == *scenario_name)
            .collect()
    } else {
        config.scenarios.iter().collect()
    };

    if scenarios.is_empty() {
        anyhow::bail!("No matching scenarios found");
    }

    println!(
        "{} {}",
        style("Scenarios:").bold().cyan(),
        scenarios
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    );

    // Determine number of runs and parallelism (CLI overrides config)
    let runs_per_scenario = args.runs.unwrap_or(config.execution.runs_per_scenario);
    let parallelism = args.parallelism.unwrap_or(config.execution.parallelism);

    println!(
        "{} {} runs per scenario, {} parallel",
        style("Execution:").bold().cyan(),
        runs_per_scenario,
        parallelism
    );

    // Create output directory
    let output_dir = args.output.unwrap_or_else(|| {
        let timestamp = chrono::Utc::now().format("%Y%m%d_%H%M%S");
        PathBuf::from(&config.output.directory).join(timestamp.to_string())
    });
    tokio::fs::create_dir_all(&output_dir).await?;

    println!("{} {:?}", style("Output:").bold().cyan(), output_dir);
    println!();

    // Create executor
    let executor =
        ContainerExecutor::new_with_options(runtime, &config, args.rebuild_image).await?;
    let executor = Arc::new(executor);

    // Create workspace manager for resetting between runs
    // Note: WorkspaceManager is stateless for create_isolated_workspace, no mutex needed
    let reset_strategy = ResetStrategy::from_str(&config.task.reset_strategy).unwrap();
    let workspace_manager = WorkspaceManager::new(&config.task.workspace, reset_strategy).await?;
    let workspace_manager = Arc::new(workspace_manager);

    // Create progress display
    let multi_progress = MultiProgress::new();
    let progress_display = ProgressDisplay::new(&multi_progress);

    // Calculate total runs
    let total_runs = scenarios.len() * runs_per_scenario;
    let overall_progress = progress_display.create_overall_progress(total_runs as u64);

    // Build list of all work items
    let mut work_items: Vec<WorkItem> = Vec::new();
    for scenario in &scenarios {
        let scenario_progress =
            progress_display.create_scenario_progress(&scenario.name, runs_per_scenario as u64);
        for run_number in 1..=runs_per_scenario {
            work_items.push(WorkItem {
                scenario: (*scenario).clone(),
                run_number: run_number as u32,
                scenario_progress: scenario_progress.clone(),
            });
        }
    }

    // Create channel for work distribution
    let (work_tx, work_rx) = tokio::sync::mpsc::channel::<WorkItem>(work_items.len());
    let work_rx = Arc::new(Mutex::new(work_rx));

    // Create channel for results
    let (result_tx, mut result_rx) =
        tokio::sync::mpsc::channel::<Result<RunMetrics>>(work_items.len());

    // Spawn worker tasks
    let mut worker_handles = Vec::new();
    for worker_id in 0..parallelism {
        let work_rx = work_rx.clone();
        let result_tx = result_tx.clone();
        let executor = executor.clone();
        let workspace_manager = workspace_manager.clone();
        let output_dir = output_dir.clone();
        let overall_progress = overall_progress.clone();
        let cancel_token = cancel_token.clone();

        let handle = tokio::spawn(async move {
            loop {
                // Try to get work from channel
                let work = {
                    let mut rx = work_rx.lock().await;
                    rx.recv().await
                };

                let work_item = match work {
                    Some(item) => item,
                    None => break, // Channel closed, no more work
                };

                debug!(
                    worker_id = worker_id,
                    scenario = %work_item.scenario.name,
                    run_number = work_item.run_number,
                    "Worker processing"
                );

                // Create isolated workspace (no locking needed - operations are independent)
                let isolated_ws = match workspace_manager
                    .create_isolated_workspace(
                        &work_item.scenario.name,
                        work_item.run_number,
                        &output_dir,
                    )
                    .await
                {
                    Ok(ws) => ws,
                    Err(e) => {
                        warn!(
                            scenario = %work_item.scenario.name,
                            run_number = work_item.run_number,
                            error = %e,
                            "Failed to create isolated workspace"
                        );
                        work_item.scenario_progress.inc(1);
                        overall_progress.inc(1);
                        let _ = result_tx.send(Err(e)).await;
                        continue;
                    }
                };

                // Execute the run (pass progress bar for live streaming updates)
                let result = execute_single_run(
                    &executor,
                    &work_item.scenario,
                    work_item.run_number,
                    &output_dir,
                    cancel_token.clone(),
                    &isolated_ws,
                    work_item.scenario_progress.clone(),
                )
                .await;

                work_item.scenario_progress.inc(1);
                overall_progress.inc(1);

                let _ = result_tx.send(result).await;
            }
        });
        worker_handles.push(handle);
    }

    // Drop our sender so workers know when to stop after processing all items
    drop(result_tx);

    // Send all work items to workers
    for item in work_items {
        if cancel_token.is_cancelled() {
            break;
        }
        work_tx.send(item).await?;
    }
    // Close work channel to signal workers to finish
    drop(work_tx);

    // Collect results
    let mut all_metrics: Vec<RunMetrics> = Vec::new();
    let mut cancelled = false;

    while let Some(result) = result_rx.recv().await {
        match result {
            Ok(metrics) => all_metrics.push(metrics),
            Err(e) => {
                let err_str = e.to_string();
                if err_str.contains("cancelled") {
                    cancelled = true;
                } else {
                    warn!(error = %e, "Run failed");
                }
            }
        }
    }

    // Wait for all workers to finish
    for handle in worker_handles {
        let _ = handle.await;
    }

    // Cleanup all containers if cancelled
    if cancelled {
        executor.cleanup_all().await;
        warn!("Benchmark cancelled. Partial results may have been saved.");
    }

    // Cleanup workspace manager backup (if using copy strategy)
    workspace_manager.cleanup().await;

    overall_progress.finish_with_message("All runs complete");
    println!();

    // Save results
    let results_path = output_dir.join("results.json");
    let results_json = serde_json::to_string_pretty(&all_metrics)?;
    tokio::fs::write(&results_path, &results_json).await?;

    println!(
        "{} {:?}",
        style("Results saved to:").bold().green(),
        results_path
    );

    // Print summary
    report::terminal::print_summary(&all_metrics)?;

    Ok(())
}

/// Execute a single benchmark run
async fn execute_single_run(
    executor: &ContainerExecutor,
    scenario: &Scenario,
    run_number: u32,
    output_dir: &Path,
    cancel_token: CancellationToken,
    isolated_workspace: &IsolatedWorkspace,
    progress_bar: ProgressBar,
) -> Result<RunMetrics> {
    let run_id = format!("{}_run_{}", scenario.name, run_number);

    debug!(
        scenario = %scenario.name,
        run_number = run_number,
        "Starting container"
    );

    // Set initial progress message
    progress_bar.set_message(format!("run {} starting...", run_number));

    // Execute container with progress updates (using isolated workspace path)
    let output = executor
        .run_with_progress(
            scenario,
            &run_id,
            run_number,
            cancel_token,
            Some(&isolated_workspace.path),
            Some(progress_bar.clone()),
        )
        .await;

    // Handle container execution result
    let output = match output {
        Ok(out) => {
            debug!(
                exit_code = out.exit_code,
                wall_time_seconds = out.wall_time_seconds,
                output_bytes = out.raw_output.len(),
                "Container exited"
            );

            if out.raw_output.is_empty() {
                warn!(
                    scenario = %scenario.name,
                    run_number = run_number,
                    "Container produced no output"
                );
            }
            out
        }
        Err(e) => {
            error!(
                scenario = %scenario.name,
                run_number = run_number,
                error = %e,
                "Container execution failed"
            );
            return Err(e);
        }
    };

    // Save raw output (in same directory as workspace)
    let run_dir = output_dir.join(&scenario.name);
    let output_path = run_dir.join(format!("run_{}.json", run_number));
    tokio::fs::write(&output_path, &output.raw_output).await?;

    debug!(path = ?output_path, "Saved raw output");

    // Note: workspace changes are preserved in run_N_workspace/ directory

    // Parse metrics
    let metrics = match MetricsCollector::parse_output(&output.raw_output, scenario, run_number) {
        Ok(m) => m,
        Err(e) => {
            error!(
                error = %e,
                output_path = ?output_path,
                "Failed to parse metrics from container output"
            );
            return Err(e).context("Failed to parse metrics from container output");
        }
    };

    info!(
        scenario = %scenario.name,
        run_number = run_number,
        total_tokens = metrics.tokens.total(),
        input_tokens = metrics.tokens.input_tokens,
        output_tokens = metrics.tokens.output_tokens,
        cost_usd = metrics.cost_usd,
        "Metrics parsed"
    );

    Ok(metrics)
}
