# MCP Coder Benchmark Tool - Implementation Plan

## Overview

`mcp-coder-bench` is a standalone Rust tool for benchmarking MCP server effectiveness in LLM-assisted development. It supports parallel execution, arbitrary MCP configurations, and provides a polished CLI experience. Initially focused on Claude Code with an extensible design for future providers.

## Current Status: Phase 1 Complete ✓

Phase 1 established the core infrastructure. The tool compiles, all tests pass (16/16), and the CLI is functional.

---

## Phase 1: Core Infrastructure ✓ COMPLETE

### Deliverables (All Done)

| Component | Status | Location |
|-----------|--------|----------|
| Cargo.toml with dependencies | ✓ | `Cargo.toml` |
| CLI skeleton (clap) | ✓ | `src/cli/` |
| Configuration schema | ✓ | `src/config/schema.rs` |
| YAML parsing & validation | ✓ | `src/config/loader.rs` |
| Container runtime abstraction | ✓ | `src/container/runtime.rs` |
| Docker/Podman auto-detection | ✓ | `ContainerRuntime::detect()` |
| Basic container execution | ✓ | `src/container/executor.rs` |
| Metrics parsing | ✓ | `src/metrics/collector.rs` |
| Progress display | ✓ | `src/progress/display.rs` |
| Report formatters | ✓ | `src/report/` |
| Example configs | ✓ | `examples/` |

### Verification

```bash
cargo build --release  # Builds successfully
cargo test             # 16 tests pass
./target/release/mcp-coder-bench --help  # CLI works
./target/release/mcp-coder-bench init    # Generates valid YAML
```

---

## Phase 2: Benchmark Execution

### Goal
Make `mcp-coder-bench run` actually execute benchmarks in containers.

### Tasks

#### 2.1 Image Building
- [ ] Implement `ImageBuilder` usage in executor (currently stubbed in `src/container/image.rs`)
- [ ] Build base image with Claude Code CLI installed
- [ ] Support custom Dockerfile templates for different scenarios
- [ ] Cache built images to avoid rebuilding

#### 2.2 Container Execution Enhancement
- [ ] Mount workspace directory correctly
- [ ] Pass MCP configuration to container (via env var or config file mount)
- [ ] Handle API key injection securely (ANTHROPIC_API_KEY)
- [ ] Implement proper signal handling for container cleanup on Ctrl+C

#### 2.3 Prompt File Handling
- [ ] Support prompt file templates with variable substitution
- [ ] Create sample prompts in `prompts/` directory
- [ ] Document prompt format requirements

#### 2.4 Test Workspace Setup
- [ ] Create sample test-repo for benchmarking
- [ ] Document workspace requirements
- [ ] Support workspace reset between runs (git checkout)

### Verification
```bash
# Should execute a real benchmark
mcp-coder-bench run --scenario baseline --runs 1 -v
```

---

## Phase 3: Analysis & Reporting

### Goal
Full statistical analysis and professional report generation.

### Tasks

#### 3.1 Enhanced Metrics Collection
- [ ] Parse tool call information from Claude Code output
- [ ] Track individual API call latencies
- [ ] Collect memory/CPU usage if available
- [ ] Store raw Claude Code JSON output for debugging

#### 3.2 Statistical Analysis
- [ ] Implement confidence intervals
- [ ] Add outlier detection
- [ ] Support statistical significance testing between scenarios
- [ ] Generate distribution charts (histogram data)

#### 3.3 Report Improvements
- [ ] Add charts/graphs to markdown reports (using ASCII or linking to generated images)
- [ ] Create HTML report option with embedded charts
- [ ] Add executive summary section
- [ ] Include raw data appendix

#### 3.4 Comparison Enhancements
- [ ] Multi-scenario comparison (not just pairwise)
- [ ] Trend analysis across multiple benchmark runs
- [ ] Highlight statistically significant differences

### Verification
```bash
# Should produce comprehensive reports
mcp-coder-bench analyze results/latest/ --format markdown -o report.md
mcp-coder-bench compare results/v1/ results/v2/ --format markdown
```

---

## Phase 4: Polish & Production Ready

### Goal
Production-quality tool ready for public use.

### Tasks

#### 4.1 Error Handling
- [ ] Comprehensive error messages with suggestions
- [ ] Retry logic for transient failures
- [ ] Graceful degradation when container runtime unavailable

#### 4.2 Testing
- [ ] Integration tests with mock Docker API
- [ ] End-to-end tests with actual containers (CI/CD)
- [ ] Property-based tests for metrics parsing
- [ ] Benchmark the benchmarker (performance tests)

#### 4.3 Documentation
- [ ] Complete API documentation (rustdoc)
- [ ] User guide with examples
- [ ] Troubleshooting guide
- [ ] Video walkthrough

#### 4.4 CI/CD
- [ ] GitHub Actions workflow for testing
- [ ] Release automation (binaries for Linux, macOS, Windows)
- [ ] Docker image for running mcp-coder-bench itself

#### 4.5 Boarder Integration
- [ ] Update Boarder's `benchmark/README.md` to reference mcp-coder-bench
- [ ] Migrate Boarder's benchmark shell scripts functionality
- [ ] Ensure result format compatibility
- [ ] Deprecation notices in old scripts

### Verification
```bash
# Full end-to-end benchmark
mcp-coder-bench run --config examples/boarder-benchmark.yaml
mcp-coder-bench analyze results/latest/
```

---

## Architecture Notes

### Key Design Decisions

1. **Bollard for Container API**: Using `bollard` crate for Docker/Podman API access rather than shelling out to CLI commands. This provides better error handling and cross-platform support.

2. **Async Runtime**: Using `tokio` for async execution, enabling parallel container runs.

3. **Metric Parsing Strategy**: The `MetricsCollector` tries JSON parsing first, then falls back to regex for text output. This handles both structured and unstructured Claude Code output.

4. **Configuration Format**: YAML chosen for human readability. The schema mirrors Claude Code's MCP configuration format for familiarity.

### Code Structure

```
src/
├── cli/           # User interface layer
├── config/        # Configuration types and loading
├── container/     # Container orchestration (Docker/Podman)
├── metrics/       # Data collection and analysis
├── progress/      # UI feedback (progress bars)
└── report/        # Output generation
```

### Key Types

```rust
// Configuration
BenchmarkConfig    // Root config loaded from YAML
Scenario          // A single benchmark scenario
McpConfig         // MCP server configuration

// Metrics
RunMetrics        // Results from a single run
TokenMetrics      // Token usage breakdown
ScenarioSummary   // Aggregated statistics
Comparison        // Delta between scenarios

// Container
ContainerRuntime  // Docker or Podman
ContainerExecutor // Runs benchmark containers
ContainerOutput   // Raw output from container
```

---

## Dependencies

| Crate | Version | Purpose |
|-------|---------|---------|
| clap | 4.x | CLI argument parsing |
| indicatif | 0.17 | Progress bars |
| console | 0.15 | Terminal colors |
| tabled | 0.17 | Terminal tables |
| bollard | 0.18 | Docker/Podman API |
| tokio | 1.x | Async runtime |
| serde | 1.x | Serialization |
| serde_yaml | 0.9 | YAML parsing |
| serde_json | 1.x | JSON parsing |
| chrono | 0.4 | Timestamps |
| thiserror | 2.x | Error types |
| anyhow | 1.x | Error handling |
| regex | 1.x | Text parsing fallback |
| tar | 0.4 | Docker build context |
| users | 0.11 | UID for Podman socket |

---

## Testing

### Current Tests (16 passing)

- `config::schema::tests` - YAML parsing
- `config::loader::tests` - Validation
- `metrics::collector::tests` - JSON and text parsing
- `metrics::aggregator::tests` - Statistics
- `metrics::comparison::tests` - Delta calculation
- `progress::display::tests` - Formatting functions

### Running Tests

```bash
cargo test              # All tests
cargo test --lib        # Library tests only (faster)
cargo test config       # Tests matching "config"
```

---

## Known Issues / TODOs

1. **Dead Code Warnings**: `ImageBuilder` and `generate_mcp_config` in `src/container/image.rs` are not yet used. They're prepared for Phase 2.

2. **Hardcoded Image Tag**: `ContainerExecutor` uses `"mcp-coder-bench:latest"` - should be configurable.

3. **No Workspace Reset**: Containers modify the workspace but there's no automatic reset between runs.

4. **API Key Handling**: Currently reads from environment - should support secure alternatives.

5. **Tool Call Parsing**: `tool_calls` field in `RunMetrics` is always empty - parsing not implemented yet.

---

## Quick Start for Development

```bash
cd /Users/mdp/src/github.com/mpecan/mcp-coder-bench

# Build
cargo build

# Run tests
cargo test

# Try CLI
cargo run -- --help
cargo run -- init
cargo run -- init --with-boarder

# Build release
cargo build --release
./target/release/mcp-coder-bench --help
```

---

## Contact / Context

This tool was created to benchmark MCP server effectiveness, specifically for the Boarder MCP project. The original shell scripts in Boarder's `benchmark/` directory will eventually be deprecated in favor of this tool.

Repository: `github.com/mpecan/mcp-coder-bench`
Related: `github.com/mpecan/boarder` (Boarder MCP server)
