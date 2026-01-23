//! Implementation of the `run` command.

use anyhow::{Context, Result};
use console::style;
use indicatif::MultiProgress;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{Mutex, Semaphore};
use tokio_util::sync::CancellationToken;

use crate::config::{BenchmarkConfig, Scenario};
use crate::container::{ContainerExecutor, ContainerRuntime};
use crate::metrics::{MetricsCollector, RunMetrics};
use crate::progress::ProgressDisplay;
use crate::report;
use crate::workspace::{ResetStrategy, WorkspaceManager};

use super::RunArgs;

/// Execute the benchmark run command
pub async fn execute(args: RunArgs, cancel_token: CancellationToken) -> Result<()> {
    // Load configuration
    let config = BenchmarkConfig::load(&args.config)
        .with_context(|| format!("Failed to load config from {:?}", args.config))?;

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

    // Determine number of runs
    let runs_per_scenario = args.runs.unwrap_or(config.execution.runs_per_scenario);
    let parallelism = args.parallelism.min(config.execution.parallelism);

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

    println!(
        "{} {:?}",
        style("Output:").bold().cyan(),
        output_dir
    );
    println!();

    // Create executor
    let executor = ContainerExecutor::new(runtime, &config).await?;
    let executor = Arc::new(executor);

    // Create workspace manager for resetting between runs
    let reset_strategy = ResetStrategy::from_str(&config.task.reset_strategy);
    let workspace_manager = WorkspaceManager::new(&config.task.workspace, reset_strategy).await?;
    let workspace_manager = Arc::new(Mutex::new(workspace_manager));

    // Create progress display
    let multi_progress = MultiProgress::new();
    let progress_display = ProgressDisplay::new(&multi_progress);

    // Calculate total runs
    let total_runs = scenarios.len() * runs_per_scenario;
    let overall_progress = progress_display.create_overall_progress(total_runs as u64);

    // Semaphore for parallelism control
    let semaphore = Arc::new(Semaphore::new(parallelism));

    // Collect all run tasks
    let mut all_metrics: Vec<RunMetrics> = Vec::new();
    let mut cancelled = false;

    for scenario in &scenarios {
        // Check if cancelled before starting new scenario
        if cancel_token.is_cancelled() {
            cancelled = true;
            break;
        }

        let scenario_progress = progress_display.create_scenario_progress(&scenario.name, runs_per_scenario as u64);

        let mut handles = Vec::new();

        for run_number in 1..=runs_per_scenario {
            let permit = semaphore.clone().acquire_owned().await?;
            let executor = executor.clone();
            let scenario = (*scenario).clone();
            let output_dir = output_dir.clone();
            let overall_pb = overall_progress.clone();
            let scenario_pb = scenario_progress.clone();
            let verbose = args.verbose;
            let cancel_token = cancel_token.clone();
            let workspace_manager = workspace_manager.clone();

            let handle = tokio::spawn(async move {
                // Reset workspace before each run (serialized via mutex)
                {
                    let wm = workspace_manager.lock().await;
                    if let Err(e) = wm.reset().await {
                        eprintln!("Warning: Failed to reset workspace: {}", e);
                    }
                }

                let result = execute_single_run(
                    &executor,
                    &scenario,
                    run_number as u32,
                    &output_dir,
                    verbose,
                    cancel_token,
                )
                .await;

                scenario_pb.inc(1);
                overall_pb.inc(1);
                drop(permit);

                result
            });

            handles.push(handle);
        }

        // Collect results for this scenario
        for handle in handles {
            match handle.await? {
                Ok(metrics) => all_metrics.push(metrics),
                Err(e) => {
                    let err_str = e.to_string();
                    if err_str.contains("cancelled") {
                        cancelled = true;
                    } else {
                        eprintln!(
                            "{} Run failed: {}",
                            style("Warning:").yellow().bold(),
                            e
                        );
                    }
                }
            }
        }

        scenario_progress.finish_with_message("done");
    }

    // Cleanup all containers if cancelled
    if cancelled {
        executor.cleanup_all().await;
        eprintln!("Benchmark cancelled. Partial results may have been saved.");
    }

    // Cleanup workspace manager backup (if using copy strategy)
    {
        let wm = workspace_manager.lock().await;
        wm.cleanup().await;
    }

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
    output_dir: &PathBuf,
    verbose: bool,
    cancel_token: CancellationToken,
) -> Result<RunMetrics> {
    let run_id = format!("{}_run_{}", scenario.name, run_number);

    if verbose {
        eprintln!("Starting run: {}", run_id);
    }

    // Execute container
    let output = executor.run(scenario, &run_id, run_number, cancel_token).await?;

    // Save raw output
    let run_dir = output_dir.join(&scenario.name);
    tokio::fs::create_dir_all(&run_dir).await?;
    let output_path = run_dir.join(format!("run_{}.json", run_number));
    tokio::fs::write(&output_path, &output.raw_output).await?;

    // Parse metrics
    let metrics = MetricsCollector::parse_output(&output.raw_output, scenario, run_number)?;

    if verbose {
        eprintln!(
            "Completed run: {} - {} tokens, ${:.4}",
            run_id,
            metrics.tokens.total(),
            metrics.cost_usd
        );
    }

    Ok(metrics)
}
