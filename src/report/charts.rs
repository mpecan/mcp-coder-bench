//! ASCII chart generation for terminal and markdown reports.

use crate::metrics::statistics::DistributionData;

/// Generate an ASCII bar chart for labeled data points.
///
/// # Example output:
/// ```text
/// Token Usage by Scenario
/// ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
/// baseline     ████████████████████████████ 45,230
/// with-mcp     ████████████████████ 32,150 (-29%)
/// ```
pub fn ascii_bar_chart(data: &[(String, f64)], title: &str, width: usize) -> String {
    if data.is_empty() {
        return String::new();
    }

    let mut output = String::new();

    // Title
    output.push_str(title);
    output.push('\n');
    output.push_str(&"━".repeat(width.min(60)));
    output.push('\n');

    // Find max value and label width for scaling
    let max_value = data.iter().map(|(_, v)| *v).fold(0.0_f64, f64::max);
    let max_label_width = data.iter().map(|(l, _)| l.len()).max().unwrap_or(10);
    let bar_width = width.saturating_sub(max_label_width + 15); // Reserve space for label and value

    if max_value == 0.0 {
        return output;
    }

    // Calculate the baseline (first value) for percentage changes
    let baseline = data.first().map(|(_, v)| *v).unwrap_or(0.0);

    for (i, (label, value)) in data.iter().enumerate() {
        // Truncate or pad label
        let padded_label = format!("{:width$}", label, width = max_label_width);

        // Calculate bar length
        let bar_len = ((value / max_value) * bar_width as f64).round() as usize;
        let bar = "█".repeat(bar_len);

        // Format value
        let formatted_value = format_number(*value);

        // Add percentage change (skip for first/baseline)
        let change_str = if i > 0 && baseline > 0.0 {
            let pct = ((value - baseline) / baseline) * 100.0;
            if pct.abs() < 0.1 {
                String::new()
            } else if pct > 0.0 {
                format!(" (+{:.0}%)", pct)
            } else {
                format!(" ({:.0}%)", pct)
            }
        } else {
            String::new()
        };

        output.push_str(&format!(
            "{} {} {}{}\n",
            padded_label, bar, formatted_value, change_str
        ));
    }

    output
}

/// Generate an ASCII histogram for distribution data.
///
/// # Example output:
/// ```text
/// Distribution (n=50)
/// ┌────────────────────────────────────────┐
/// │    ▄▄                                  │
/// │   ████                                 │
/// │  ██████▄                               │
/// │ █████████▄                             │
/// │████████████▄▄                          │
/// └────────────────────────────────────────┘
///  10k        20k        30k        40k
/// ```
pub fn ascii_histogram(
    distribution: &DistributionData,
    title: &str,
    width: usize,
    height: usize,
) -> String {
    if distribution.buckets.is_empty() {
        return String::new();
    }

    let mut output = String::new();

    // Title with stats
    output.push_str(&format!(
        "{} (median: {})\n",
        title,
        format_number(distribution.median)
    ));

    // Find max count for scaling
    let max_count = distribution
        .buckets
        .iter()
        .map(|b| b.count)
        .max()
        .unwrap_or(1);

    // Determine how many buckets to show (max = width - 2 for borders)
    let buckets_to_show = distribution.buckets.len().min(width.saturating_sub(2));

    // Top border
    output.push('┌');
    output.push_str(&"─".repeat(buckets_to_show));
    output.push_str("┐\n");

    // Draw histogram rows (from top to bottom)
    for row in (0..height).rev() {
        output.push('│');
        let threshold = (row as f64 / height as f64) * max_count as f64;

        for bucket in distribution.buckets.iter().take(buckets_to_show) {
            let bucket_height = bucket.count as f64;
            let char_above = ((row + 1) as f64 / height as f64) * max_count as f64;

            if bucket_height >= char_above {
                output.push('█');
            } else if bucket_height > threshold {
                output.push('▄');
            } else {
                output.push(' ');
            }
        }

        output.push_str("│\n");
    }

    // Bottom border
    output.push('└');
    output.push_str(&"─".repeat(buckets_to_show));
    output.push_str("┘\n");

    // X-axis labels
    let min_label = format_number(distribution.min);
    let max_label = format_number(distribution.max);
    let spacing = buckets_to_show.saturating_sub(min_label.len() + max_label.len());
    output.push(' ');
    output.push_str(&min_label);
    output.push_str(&" ".repeat(spacing));
    output.push_str(&max_label);
    output.push('\n');

    output
}

/// Generate an ASCII comparison chart showing multiple scenarios.
///
/// # Example output:
/// ```text
/// Cost Comparison
/// ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
/// baseline     ████████████████████ $1.23
/// with-mcp     ███████████████ $0.95 ↓ 23% better
/// no-cache     ██████████████████████████ $1.56 ↑ 27% worse
/// ```
pub fn ascii_comparison_chart(scenarios: &[(&str, f64)], title: &str, width: usize) -> String {
    if scenarios.is_empty() {
        return String::new();
    }

    let mut output = String::new();

    // Title
    output.push_str(title);
    output.push('\n');
    output.push_str(&"━".repeat(width.min(60)));
    output.push('\n');

    // Find max value and label width
    let max_value = scenarios.iter().map(|(_, v)| *v).fold(0.0_f64, f64::max);
    let max_label_width = scenarios.iter().map(|(l, _)| l.len()).max().unwrap_or(10);
    let bar_width = width.saturating_sub(max_label_width + 25);

    if max_value == 0.0 {
        return output;
    }

    // Use first scenario as baseline
    let baseline = scenarios.first().map(|(_, v)| *v).unwrap_or(0.0);

    for (i, (label, value)) in scenarios.iter().enumerate() {
        let padded_label = format!("{:width$}", label, width = max_label_width);
        let bar_len = ((value / max_value) * bar_width as f64).round() as usize;
        let bar = "█".repeat(bar_len);
        let formatted_value = format_number(*value);

        // Compare to baseline
        let comparison = if i == 0 || baseline == 0.0 {
            String::new()
        } else {
            let pct = ((baseline - value) / baseline) * 100.0;
            if pct.abs() < 1.0 {
                " (same)".to_string()
            } else if pct > 0.0 {
                format!(" ↓ {:.0}% better", pct)
            } else {
                format!(" ↑ {:.0}% worse", -pct)
            }
        };

        output.push_str(&format!(
            "{} {} {}{}\n",
            padded_label, bar, formatted_value, comparison
        ));
    }

    output
}

/// Format a number with appropriate suffix (K, M) for display
fn format_number(value: f64) -> String {
    if value.abs() >= 1_000_000.0 {
        format!("{:.2}M", value / 1_000_000.0)
    } else if value.abs() >= 1_000.0 {
        format!("{:.1}K", value / 1_000.0)
    } else if value.abs() >= 1.0 {
        format!("{:.0}", value)
    } else if value.abs() >= 0.01 {
        format!("{:.2}", value)
    } else if value == 0.0 {
        "0".to_string()
    } else {
        format!("{:.4}", value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::statistics::HistogramBucket;

    #[test]
    fn test_ascii_bar_chart() {
        let data = vec![
            ("baseline".to_string(), 45230.0),
            ("with-mcp".to_string(), 32150.0),
        ];

        let chart = ascii_bar_chart(&data, "Token Usage", 50);

        assert!(chart.contains("Token Usage"));
        assert!(chart.contains("baseline"));
        assert!(chart.contains("with-mcp"));
        assert!(chart.contains("█")); // Has bars
        assert!(chart.contains("-29%") || chart.contains("-28%")); // Has percentage change
    }

    #[test]
    fn test_ascii_histogram() {
        let distribution = DistributionData {
            buckets: vec![
                HistogramBucket {
                    lower: 0.0,
                    upper: 10.0,
                    count: 2,
                },
                HistogramBucket {
                    lower: 10.0,
                    upper: 20.0,
                    count: 5,
                },
                HistogramBucket {
                    lower: 20.0,
                    upper: 30.0,
                    count: 8,
                },
                HistogramBucket {
                    lower: 30.0,
                    upper: 40.0,
                    count: 4,
                },
                HistogramBucket {
                    lower: 40.0,
                    upper: 50.0,
                    count: 1,
                },
            ],
            min: 0.0,
            max: 50.0,
            median: 22.0,
            p25: 15.0,
            p75: 32.0,
        };

        let chart = ascii_histogram(&distribution, "Distribution", 30, 5);

        assert!(chart.contains("Distribution"));
        assert!(chart.contains("median: 22"));
        assert!(chart.contains("┌")); // Has borders
        assert!(chart.contains("└"));
    }

    #[test]
    fn test_ascii_comparison_chart() {
        let scenarios = vec![("baseline", 1.23), ("with-mcp", 0.95), ("no-cache", 1.56)];

        let chart = ascii_comparison_chart(&scenarios, "Cost Comparison", 50);

        assert!(chart.contains("Cost Comparison"));
        assert!(chart.contains("baseline"));
        assert!(chart.contains("with-mcp"));
        assert!(chart.contains("better")); // with-mcp is better than baseline
        assert!(chart.contains("worse")); // no-cache is worse than baseline
    }

    #[test]
    fn test_format_number() {
        assert_eq!(format_number(1_500_000.0), "1.50M");
        assert_eq!(format_number(45_230.0), "45.2K");
        assert_eq!(format_number(500.0), "500");
        assert_eq!(format_number(0.05), "0.05");
        assert_eq!(format_number(0.0), "0");
    }
}
