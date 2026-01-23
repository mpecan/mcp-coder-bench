//! Progress bar and spinner display.

use console::style;
use indicatif::{MultiProgress, ProgressBar, ProgressStyle};

/// Progress display manager
pub struct ProgressDisplay {
    multi: MultiProgress,
}

impl ProgressDisplay {
    /// Create a new progress display
    pub fn new(multi: &MultiProgress) -> Self {
        Self {
            multi: multi.clone(),
        }
    }

    /// Create the overall progress bar
    pub fn create_overall_progress(&self, total: u64) -> ProgressBar {
        let pb = self.multi.add(ProgressBar::new(total));
        pb.set_style(
            ProgressStyle::default_bar()
                .template("{spinner:.green} [{elapsed_precise}] [{bar:40.cyan/blue}] {pos}/{len} ({eta}) {msg}")
                .unwrap()
                .progress_chars("#>-"),
        );
        pb.set_message("Overall progress");
        pb
    }

    /// Create a progress bar for a scenario
    pub fn create_scenario_progress(&self, scenario_name: &str, runs: u64) -> ProgressBar {
        let pb = self.multi.add(ProgressBar::new(runs));
        pb.set_style(
            ProgressStyle::default_bar()
                .template(
                    "  {spinner:.blue} {prefix:.bold}: [{bar:30.yellow/dim}] {pos}/{len} {msg}",
                )
                .unwrap()
                .progress_chars("=>-"),
        );
        pb.set_prefix(scenario_name.to_string());
        pb
    }

    /// Create a spinner for long-running operations
    pub fn create_spinner(&self, message: &str) -> ProgressBar {
        let pb = self.multi.add(ProgressBar::new_spinner());
        pb.set_style(
            ProgressStyle::default_spinner()
                .template("{spinner:.green} {msg}")
                .unwrap(),
        );
        pb.set_message(message.to_string());
        pb.enable_steady_tick(std::time::Duration::from_millis(100));
        pb
    }
}

/// Format a duration in a human-readable way
pub fn format_duration(seconds: f64) -> String {
    if seconds < 60.0 {
        format!("{:.1}s", seconds)
    } else if seconds < 3600.0 {
        let mins = (seconds / 60.0).floor();
        let secs = seconds - (mins * 60.0);
        format!("{}m {:.0}s", mins, secs)
    } else {
        let hours = (seconds / 3600.0).floor();
        let mins = ((seconds - hours * 3600.0) / 60.0).floor();
        format!("{}h {}m", hours, mins)
    }
}

/// Format a cost in USD
pub fn format_cost(cost: f64) -> String {
    if cost < 0.01 {
        format!("${:.4}", cost)
    } else if cost < 1.0 {
        format!("${:.3}", cost)
    } else {
        format!("${:.2}", cost)
    }
}

/// Format a token count
pub fn format_tokens(tokens: u64) -> String {
    if tokens < 1000 {
        format!("{}", tokens)
    } else if tokens < 1_000_000 {
        format!("{:.1}K", tokens as f64 / 1000.0)
    } else {
        format!("{:.2}M", tokens as f64 / 1_000_000.0)
    }
}

/// Format a percentage change with color
pub fn format_percent_change(percent: f64) -> String {
    let sign = if percent >= 0.0 { "+" } else { "" };
    let formatted = format!("{}{:.1}%", sign, percent);

    if percent < -5.0 {
        style(formatted).green().to_string()
    } else if percent > 5.0 {
        style(formatted).red().to_string()
    } else {
        style(formatted).yellow().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_duration() {
        assert_eq!(format_duration(45.3), "45.3s");
        assert_eq!(format_duration(125.0), "2m 5s");
        assert_eq!(format_duration(3725.0), "1h 2m");
    }

    #[test]
    fn test_format_cost() {
        assert_eq!(format_cost(0.001), "$0.0010");
        assert_eq!(format_cost(0.123), "$0.123");
        assert_eq!(format_cost(1.50), "$1.50");
    }

    #[test]
    fn test_format_tokens() {
        assert_eq!(format_tokens(500), "500");
        assert_eq!(format_tokens(1500), "1.5K");
        assert_eq!(format_tokens(1_500_000), "1.50M");
    }
}
