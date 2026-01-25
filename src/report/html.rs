//! HTML report generation with inline SVG charts.

use anyhow::Result;

use crate::metrics::{Comparison, ScenarioSummary};

/// Format scenario summaries as an HTML report with charts.
pub fn format_summaries(summaries: &[ScenarioSummary]) -> Result<String> {
    let mut html = String::new();

    html.push_str(&html_header("Benchmark Results"));
    html.push_str("<main>\n");

    // Executive Summary
    html.push_str("<section class=\"executive-summary\">\n");
    html.push_str("<h2>Executive Summary</h2>\n");
    html.push_str(&format_executive_summary(summaries));
    html.push_str("</section>\n");

    // Token Usage Chart
    let token_data: Vec<(&str, f64)> = summaries
        .iter()
        .map(|s| (s.scenario.as_str(), s.avg_tokens.total() as f64))
        .collect();
    html.push_str("<section class=\"chart-section\">\n");
    html.push_str("<h2>Token Usage by Scenario</h2>\n");
    html.push_str(&svg_bar_chart(&token_data, "Tokens", 600, 200));
    html.push_str("</section>\n");

    // Cost Chart
    let cost_data: Vec<(&str, f64)> = summaries
        .iter()
        .map(|s| (s.scenario.as_str(), s.avg_cost_usd))
        .collect();
    html.push_str("<section class=\"chart-section\">\n");
    html.push_str("<h2>Cost by Scenario</h2>\n");
    html.push_str(&svg_bar_chart(&cost_data, "USD", 600, 200));
    html.push_str("</section>\n");

    // Detailed Results Table
    html.push_str("<section class=\"results-table\">\n");
    html.push_str("<h2>Detailed Results</h2>\n");
    html.push_str(&format_results_table(summaries));
    html.push_str("</section>\n");

    // Statistical Analysis (if available)
    if summaries.iter().any(|s| s.ci_tokens.is_some()) {
        html.push_str("<section class=\"statistics\">\n");
        html.push_str("<h2>Statistical Analysis</h2>\n");
        html.push_str(&format_statistics_section(summaries));
        html.push_str("</section>\n");
    }

    // Distribution Charts
    for summary in summaries {
        if let Some(dist) = &summary.token_distribution {
            html.push_str(&format!(
                "<section class=\"distribution\">\n<h3>Token Distribution: {}</h3>\n",
                summary.scenario
            ));
            html.push_str(&svg_histogram(dist, 400, 150));
            html.push_str("</section>\n");
        }
    }

    html.push_str("</main>\n");
    html.push_str(&html_footer());

    Ok(html)
}

/// Format comparison results as an HTML report.
pub fn format_comparison(comparison: &Comparison) -> Result<String> {
    let mut html = String::new();

    html.push_str(&html_header("Benchmark Comparison"));
    html.push_str("<main>\n");

    // Summary
    html.push_str("<section class=\"comparison-summary\">\n");
    html.push_str("<h2>Comparison Summary</h2>\n");
    html.push_str(&format_comparison_summary(comparison));
    html.push_str("</section>\n");

    // Comparison Chart
    let mut chart_data: Vec<(&str, f64)> = Vec::new();
    for s in &comparison.baseline {
        chart_data.push((s.scenario.as_str(), s.avg_tokens.total() as f64));
    }
    for s in &comparison.comparison {
        chart_data.push((s.scenario.as_str(), s.avg_tokens.total() as f64));
    }
    html.push_str("<section class=\"chart-section\">\n");
    html.push_str("<h2>Token Comparison</h2>\n");
    html.push_str(&svg_bar_chart(&chart_data, "Tokens", 600, 200));
    html.push_str("</section>\n");

    // Deltas Table
    html.push_str("<section class=\"deltas-table\">\n");
    html.push_str("<h2>Detailed Comparison</h2>\n");
    html.push_str(&format_deltas_table(comparison));
    html.push_str("</section>\n");

    html.push_str("</main>\n");
    html.push_str(&html_footer());

    Ok(html)
}

fn html_header(title: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="UTF-8">
<meta name="viewport" content="width=device-width, initial-scale=1.0">
<title>{}</title>
<style>
:root {{
    --primary-color: #2563eb;
    --success-color: #16a34a;
    --warning-color: #dc2626;
    --bg-color: #ffffff;
    --text-color: #1f2937;
    --border-color: #e5e7eb;
    --card-bg: #f9fafb;
}}

@media (prefers-color-scheme: dark) {{
    :root {{
        --bg-color: #111827;
        --text-color: #f9fafb;
        --border-color: #374151;
        --card-bg: #1f2937;
    }}
}}

* {{ box-sizing: border-box; }}

body {{
    font-family: -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;
    line-height: 1.6;
    max-width: 1200px;
    margin: 0 auto;
    padding: 2rem;
    background: var(--bg-color);
    color: var(--text-color);
}}

h1 {{ color: var(--primary-color); border-bottom: 2px solid var(--primary-color); padding-bottom: 0.5rem; }}
h2 {{ margin-top: 2rem; }}

section {{
    background: var(--card-bg);
    border: 1px solid var(--border-color);
    border-radius: 8px;
    padding: 1.5rem;
    margin-bottom: 1.5rem;
}}

table {{
    width: 100%;
    border-collapse: collapse;
    margin: 1rem 0;
}}

th, td {{
    padding: 0.75rem;
    text-align: left;
    border-bottom: 1px solid var(--border-color);
}}

th {{ background: var(--bg-color); font-weight: 600; }}
tr:hover {{ background: var(--bg-color); }}

.metric-card {{
    display: inline-block;
    padding: 1rem 1.5rem;
    margin: 0.5rem;
    background: var(--bg-color);
    border-radius: 8px;
    border: 1px solid var(--border-color);
}}

.metric-value {{ font-size: 1.5rem; font-weight: 600; color: var(--primary-color); }}
.metric-label {{ font-size: 0.875rem; color: var(--text-color); opacity: 0.7; }}

.positive {{ color: var(--success-color); }}
.negative {{ color: var(--warning-color); }}
.significant {{ font-weight: 600; }}

svg {{ max-width: 100%; height: auto; }}

.chart-section svg {{
    display: block;
    margin: 1rem auto;
}}

details {{
    margin-top: 1rem;
    border: 1px solid var(--border-color);
    border-radius: 4px;
}}

details summary {{
    padding: 0.75rem 1rem;
    cursor: pointer;
    background: var(--bg-color);
}}

details[open] summary {{ border-bottom: 1px solid var(--border-color); }}
details > div {{ padding: 1rem; }}

footer {{
    margin-top: 3rem;
    padding-top: 1rem;
    border-top: 1px solid var(--border-color);
    font-size: 0.875rem;
    opacity: 0.7;
    text-align: center;
}}
</style>
</head>
<body>
<h1>{}</h1>
"#,
        title, title
    )
}

fn html_footer() -> String {
    r#"<footer>
<p>Generated by mcp-coder-bench</p>
</footer>
</body>
</html>
"#
    .to_string()
}

fn format_executive_summary(summaries: &[ScenarioSummary]) -> String {
    if summaries.is_empty() {
        return "<p>No data available</p>".to_string();
    }

    let mut html = String::new();

    // Find best performers
    let best_tokens = summaries
        .iter()
        .min_by(|a, b| a.avg_tokens.total().cmp(&b.avg_tokens.total()))
        .unwrap();
    let best_cost = summaries
        .iter()
        .min_by(|a, b| a.avg_cost_usd.partial_cmp(&b.avg_cost_usd).unwrap())
        .unwrap();

    html.push_str("<div class=\"metrics\">\n");
    html.push_str(&format!(
        "<div class=\"metric-card\"><div class=\"metric-value\">{}</div><div class=\"metric-label\">Lowest Token Usage</div></div>\n",
        best_tokens.scenario
    ));
    html.push_str(&format!(
        "<div class=\"metric-card\"><div class=\"metric-value\">{}</div><div class=\"metric-label\">Lowest Cost</div></div>\n",
        best_cost.scenario
    ));
    html.push_str(&format!(
        "<div class=\"metric-card\"><div class=\"metric-value\">{}</div><div class=\"metric-label\">Scenarios Tested</div></div>\n",
        summaries.len()
    ));
    html.push_str("</div>\n");

    html
}

fn format_results_table(summaries: &[ScenarioSummary]) -> String {
    let mut html = String::new();

    html.push_str("<table>\n");
    html.push_str("<thead><tr>");
    html.push_str("<th>Scenario</th>");
    html.push_str("<th>Runs</th>");
    html.push_str("<th>Avg Tokens</th>");
    html.push_str("<th>Std Dev</th>");
    html.push_str("<th>Avg Cost</th>");
    html.push_str("<th>Avg Time</th>");
    html.push_str("<th>Success Rate</th>");
    html.push_str("</tr></thead>\n");
    html.push_str("<tbody>\n");

    for s in summaries {
        html.push_str("<tr>");
        html.push_str(&format!("<td>{}</td>", s.scenario));
        html.push_str(&format!("<td>{}</td>", s.run_count));
        html.push_str(&format!("<td>{}</td>", format_tokens(s.avg_tokens.total())));
        html.push_str(&format!(
            "<td>±{}</td>",
            format_tokens(s.stddev_total_tokens as u64)
        ));
        html.push_str(&format!("<td>${:.4}</td>", s.avg_cost_usd));
        html.push_str(&format!("<td>{:.1}s</td>", s.avg_wall_time_seconds));
        html.push_str(&format!("<td>{:.0}%</td>", s.success_rate * 100.0));
        html.push_str("</tr>\n");
    }

    html.push_str("</tbody></table>\n");
    html
}

fn format_statistics_section(summaries: &[ScenarioSummary]) -> String {
    let mut html = String::new();

    html.push_str("<table>\n");
    html.push_str("<thead><tr>");
    html.push_str("<th>Scenario</th>");
    html.push_str("<th>Token 95% CI</th>");
    html.push_str("<th>Cost 95% CI</th>");
    html.push_str("<th>Outliers</th>");
    html.push_str("</tr></thead>\n");
    html.push_str("<tbody>\n");

    for s in summaries {
        html.push_str("<tr>");
        html.push_str(&format!("<td>{}</td>", s.scenario));

        if let Some(ci) = &s.ci_tokens {
            html.push_str(&format!(
                "<td>[{} - {}]</td>",
                format_tokens(ci.lower as u64),
                format_tokens(ci.upper as u64)
            ));
        } else {
            html.push_str("<td>-</td>");
        }

        if let Some(ci) = &s.ci_cost {
            html.push_str(&format!("<td>[${:.4} - ${:.4}]</td>", ci.lower, ci.upper));
        } else {
            html.push_str("<td>-</td>");
        }

        if s.outlier_runs.is_empty() {
            html.push_str("<td>None</td>");
        } else {
            html.push_str(&format!("<td>Runs: {:?}</td>", s.outlier_runs));
        }

        html.push_str("</tr>\n");
    }

    html.push_str("</tbody></table>\n");
    html
}

fn format_comparison_summary(comparison: &Comparison) -> String {
    let mut html = String::new();

    if comparison.deltas.is_empty() {
        return "<p>No comparison data available</p>".to_string();
    }

    let delta = &comparison.deltas[0];

    let token_class = if delta.token_delta < 0 {
        "positive"
    } else {
        "negative"
    };
    let cost_class = if delta.cost_delta < 0.0 {
        "positive"
    } else {
        "negative"
    };

    html.push_str("<div class=\"metrics\">\n");
    html.push_str(&format!(
        "<div class=\"metric-card\"><div class=\"metric-value {}\">{:+.1}%</div><div class=\"metric-label\">Token Change</div></div>\n",
        token_class, delta.token_percent_change
    ));
    html.push_str(&format!(
        "<div class=\"metric-card\"><div class=\"metric-value {}\">{:+.1}%</div><div class=\"metric-label\">Cost Change</div></div>\n",
        cost_class, delta.cost_percent_change
    ));
    html.push_str(&format!(
        "<div class=\"metric-card\"><div class=\"metric-value\">{:+.1}%</div><div class=\"metric-label\">Time Change</div></div>\n",
        delta.time_percent_change
    ));
    html.push_str("</div>\n");

    // Add significance info if available
    if let Some(sig) = &delta.token_significance {
        let sig_class = if sig.is_significant {
            "significant"
        } else {
            ""
        };
        html.push_str(&format!(
            "<p class=\"{}\">Statistical Significance: p={:.3} ({}), Effect Size: {} (d={:.2})</p>\n",
            sig_class,
            sig.p_value,
            if sig.is_significant { "significant" } else { "not significant" },
            sig.effect_label,
            sig.effect_size
        ));
    }

    html
}

fn format_deltas_table(comparison: &Comparison) -> String {
    let mut html = String::new();

    html.push_str("<table>\n");
    html.push_str("<thead><tr>");
    html.push_str("<th>Baseline</th>");
    html.push_str("<th>Comparison</th>");
    html.push_str("<th>Token Δ</th>");
    html.push_str("<th>Cost Δ</th>");
    html.push_str("<th>Time Δ</th>");
    html.push_str("</tr></thead>\n");
    html.push_str("<tbody>\n");

    for delta in &comparison.deltas {
        html.push_str("<tr>");
        html.push_str(&format!("<td>{}</td>", delta.baseline_scenario));
        html.push_str(&format!("<td>{}</td>", delta.comparison_scenario));

        let token_class = if delta.token_delta < 0 {
            "positive"
        } else {
            "negative"
        };
        html.push_str(&format!(
            "<td class=\"{}\">{:+} ({:+.1}%)</td>",
            token_class, delta.token_delta, delta.token_percent_change
        ));

        let cost_class = if delta.cost_delta < 0.0 {
            "positive"
        } else {
            "negative"
        };
        html.push_str(&format!(
            "<td class=\"{}\">{:+.4} ({:+.1}%)</td>",
            cost_class, delta.cost_delta, delta.cost_percent_change
        ));

        html.push_str(&format!(
            "<td>{:+.1}s ({:+.1}%)</td>",
            delta.time_delta, delta.time_percent_change
        ));
        html.push_str("</tr>\n");
    }

    html.push_str("</tbody></table>\n");
    html
}

/// Generate an SVG bar chart
pub fn svg_bar_chart(data: &[(&str, f64)], unit: &str, width: u32, _height: u32) -> String {
    if data.is_empty() {
        return String::new();
    }

    let margin = 60;
    let bar_height = 25;
    let bar_gap = 10;
    let chart_height = (data.len() as u32) * (bar_height + bar_gap) + margin;
    let chart_width = width;
    let max_value = data.iter().map(|(_, v)| *v).fold(0.0_f64, f64::max);

    let mut svg = format!(
        r#"<svg width="{}" height="{}" viewBox="0 0 {} {}" xmlns="http://www.w3.org/2000/svg">"#,
        chart_width, chart_height, chart_width, chart_height
    );

    // Background
    svg.push_str(&format!(
        r#"<rect width="{}" height="{}" fill="var(--card-bg, #f9fafb)"/>"#,
        chart_width, chart_height
    ));

    // Bars
    for (i, (label, value)) in data.iter().enumerate() {
        let y = margin + (i as u32) * (bar_height + bar_gap);
        let bar_width = if max_value > 0.0 {
            ((value / max_value) * (chart_width - margin - 100) as f64) as u32
        } else {
            0
        };

        // Label
        svg.push_str(&format!(
            r#"<text x="5" y="{}" font-size="12" fill="var(--text-color, #1f2937)" dominant-baseline="middle">{}</text>"#,
            y + bar_height / 2 + 2,
            label
        ));

        // Bar
        svg.push_str(&format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" fill="var(--primary-color, #2563eb)" rx="3"/>"#,
            margin, y, bar_width, bar_height
        ));

        // Value
        let formatted = format_value(*value, unit);
        svg.push_str(&format!(
            r#"<text x="{}" y="{}" font-size="11" fill="var(--text-color, #1f2937)" dominant-baseline="middle">{}</text>"#,
            margin + bar_width + 5,
            y + bar_height / 2 + 2,
            formatted
        ));
    }

    svg.push_str("</svg>");
    svg
}

/// Generate an SVG histogram
pub fn svg_histogram(
    distribution: &crate::metrics::statistics::DistributionData,
    width: u32,
    height: u32,
) -> String {
    if distribution.buckets.is_empty() {
        return String::new();
    }

    let margin = 30;
    let chart_width = width;
    let chart_height = height;
    let max_count = distribution
        .buckets
        .iter()
        .map(|b| b.count)
        .max()
        .unwrap_or(1);
    let bucket_width = (chart_width - 2 * margin) / distribution.buckets.len() as u32;

    let mut svg = format!(
        r#"<svg width="{}" height="{}" viewBox="0 0 {} {}" xmlns="http://www.w3.org/2000/svg">"#,
        chart_width, chart_height, chart_width, chart_height
    );

    // Background
    svg.push_str(&format!(
        r#"<rect width="{}" height="{}" fill="var(--card-bg, #f9fafb)"/>"#,
        chart_width, chart_height
    ));

    // Bars
    for (i, bucket) in distribution.buckets.iter().enumerate() {
        let x = margin + (i as u32) * bucket_width;
        let bar_height = if max_count > 0 {
            ((bucket.count as f64 / max_count as f64) * (chart_height - 2 * margin) as f64) as u32
        } else {
            0
        };
        let y = chart_height - margin - bar_height;

        svg.push_str(&format!(
            r#"<rect x="{}" y="{}" width="{}" height="{}" fill="var(--primary-color, #2563eb)" stroke="var(--bg-color, #fff)" stroke-width="1"/>"#,
            x, y, bucket_width.saturating_sub(2), bar_height
        ));
    }

    // X-axis labels
    svg.push_str(&format!(
        r#"<text x="{}" y="{}" font-size="10" fill="var(--text-color, #1f2937)">{}</text>"#,
        margin,
        chart_height - 5,
        format_tokens(distribution.min as u64)
    ));
    svg.push_str(&format!(
        r#"<text x="{}" y="{}" font-size="10" fill="var(--text-color, #1f2937)" text-anchor="end">{}</text>"#,
        chart_width - margin,
        chart_height - 5,
        format_tokens(distribution.max as u64)
    ));

    svg.push_str("</svg>");
    svg
}

fn format_tokens(value: u64) -> String {
    if value >= 1_000_000 {
        format!("{:.2}M", value as f64 / 1_000_000.0)
    } else if value >= 1_000 {
        format!("{:.1}K", value as f64 / 1_000.0)
    } else {
        value.to_string()
    }
}

fn format_value(value: f64, unit: &str) -> String {
    match unit {
        "USD" => format!("${:.4}", value),
        "Tokens" => format_tokens(value as u64),
        _ => format!("{:.2}", value),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::{
        ComparisonDelta, ConfidenceIntervalData, SignificanceData, TokenMetrics,
        statistics::DistributionData,
    };

    fn make_summary(scenario: &str, tokens: u64, cost: f64) -> ScenarioSummary {
        ScenarioSummary {
            scenario: scenario.to_string(),
            run_count: 3,
            avg_tokens: TokenMetrics {
                input_tokens: tokens,
                output_tokens: 0,
                cache_creation_tokens: 0,
                cache_read_tokens: 0,
            },
            avg_cost_usd: cost,
            avg_wall_time_seconds: 30.0,
            stddev_total_tokens: 100.0,
            stddev_cost_usd: 0.01,
            success_rate: 1.0,
            tool_usage: Vec::new(),
            mcp_tool_usage: Vec::new(),
            mcp_used_count: 0,
            ci_tokens: None,
            ci_cost: None,
            outlier_runs: Vec::new(),
            token_distribution: None,
        }
    }

    #[test]
    fn test_format_summaries_html() {
        let summaries = vec![
            make_summary("baseline", 10000, 0.50),
            make_summary("with-mcp", 8000, 0.40),
        ];

        let html = format_summaries(&summaries).unwrap();

        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("Benchmark Results"));
        assert!(html.contains("baseline"));
        assert!(html.contains("with-mcp"));
        assert!(html.contains("<svg")); // Has SVG charts
        assert!(html.contains("</html>"));
    }

    #[test]
    fn test_svg_bar_chart() {
        let data = vec![("test1", 100.0), ("test2", 50.0)];
        let svg = svg_bar_chart(&data, "Tokens", 400, 100);

        assert!(svg.contains("<svg"));
        assert!(svg.contains("test1"));
        assert!(svg.contains("test2"));
        assert!(svg.contains("</svg>"));
    }

    #[test]
    fn test_svg_bar_chart_empty() {
        let data: Vec<(&str, f64)> = vec![];
        let svg = svg_bar_chart(&data, "Tokens", 400, 100);
        assert!(svg.is_empty());
    }

    #[test]
    fn test_svg_bar_chart_usd_unit() {
        let data = vec![("test", 0.1234)];
        let svg = svg_bar_chart(&data, "USD", 400, 100);
        assert!(svg.contains("$0.1234"));
    }

    #[test]
    fn test_svg_histogram() {
        let dist = DistributionData {
            min: 1000.0,
            max: 10000.0,
            median: 5000.0,
            p25: 3000.0,
            p75: 7000.0,
            buckets: vec![
                crate::metrics::statistics::HistogramBucket {
                    lower: 1000.0,
                    upper: 4000.0,
                    count: 5,
                },
                crate::metrics::statistics::HistogramBucket {
                    lower: 4000.0,
                    upper: 7000.0,
                    count: 10,
                },
                crate::metrics::statistics::HistogramBucket {
                    lower: 7000.0,
                    upper: 10000.0,
                    count: 3,
                },
            ],
        };

        let svg = svg_histogram(&dist, 400, 150);

        assert!(svg.contains("<svg"));
        assert!(svg.contains("<rect"));
        assert!(svg.contains("</svg>"));
    }

    #[test]
    fn test_svg_histogram_empty() {
        let dist = DistributionData {
            min: 0.0,
            max: 0.0,
            median: 0.0,
            p25: 0.0,
            p75: 0.0,
            buckets: vec![],
        };

        let svg = svg_histogram(&dist, 400, 150);
        assert!(svg.is_empty());
    }

    #[test]
    fn test_format_comparison_html() {
        let comparison = Comparison {
            baseline: vec![make_summary("baseline", 10000, 0.50)],
            comparison: vec![make_summary("with-mcp", 8000, 0.40)],
            deltas: vec![ComparisonDelta {
                baseline_scenario: "baseline".to_string(),
                comparison_scenario: "with-mcp".to_string(),
                token_delta: -2000,
                token_percent_change: -20.0,
                cost_delta: -0.10,
                cost_percent_change: -20.0,
                time_delta: -10.0,
                time_percent_change: -25.0,
                token_significance: None,
                cost_significance: None,
            }],
        };

        let html = format_comparison(&comparison).unwrap();

        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("Benchmark Comparison"));
        assert!(html.contains("baseline"));
        assert!(html.contains("with-mcp"));
        assert!(html.contains("positive")); // Negative change should have positive class
    }

    #[test]
    fn test_format_comparison_with_significance() {
        let comparison = Comparison {
            baseline: vec![make_summary("baseline", 10000, 0.50)],
            comparison: vec![make_summary("with-mcp", 8000, 0.40)],
            deltas: vec![ComparisonDelta {
                baseline_scenario: "baseline".to_string(),
                comparison_scenario: "with-mcp".to_string(),
                token_delta: -2000,
                token_percent_change: -20.0,
                cost_delta: -0.10,
                cost_percent_change: -20.0,
                time_delta: -10.0,
                time_percent_change: -25.0,
                token_significance: Some(SignificanceData {
                    p_value: 0.01,
                    is_significant: true,
                    effect_size: 1.5,
                    effect_label: "large".to_string(),
                }),
                cost_significance: None,
            }],
        };

        let html = format_comparison(&comparison).unwrap();

        assert!(html.contains("significant"));
        assert!(html.contains("p=0.010"));
        assert!(html.contains("large"));
    }

    #[test]
    fn test_format_summaries_with_statistics() {
        let mut summary = make_summary("test", 10000, 0.50);
        summary.ci_tokens = Some(ConfidenceIntervalData {
            lower: 9500.0,
            upper: 10500.0,
            confidence_level: 0.95,
        });
        summary.ci_cost = Some(ConfidenceIntervalData {
            lower: 0.45,
            upper: 0.55,
            confidence_level: 0.95,
        });
        summary.outlier_runs = vec![2];

        let html = format_summaries(&[summary]).unwrap();

        assert!(html.contains("Statistical Analysis"));
        assert!(html.contains("95% CI"));
    }

    #[test]
    fn test_format_summaries_with_distribution() {
        let mut summary = make_summary("test", 10000, 0.50);
        summary.token_distribution = Some(DistributionData {
            min: 8000.0,
            max: 12000.0,
            median: 10000.0,
            p25: 9000.0,
            p75: 11000.0,
            buckets: vec![
                crate::metrics::statistics::HistogramBucket {
                    lower: 8000.0,
                    upper: 10000.0,
                    count: 5,
                },
                crate::metrics::statistics::HistogramBucket {
                    lower: 10000.0,
                    upper: 12000.0,
                    count: 3,
                },
            ],
        });

        let html = format_summaries(&[summary]).unwrap();

        assert!(html.contains("Token Distribution"));
        assert!(html.contains("<svg")); // Histogram SVG
    }

    #[test]
    fn test_format_summaries_empty() {
        let html = format_summaries(&[]).unwrap();

        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("No data available"));
    }

    #[test]
    fn test_format_comparison_empty_deltas() {
        let comparison = Comparison {
            baseline: vec![make_summary("baseline", 10000, 0.50)],
            comparison: vec![make_summary("with-mcp", 8000, 0.40)],
            deltas: vec![],
        };

        let html = format_comparison(&comparison).unwrap();

        assert!(html.contains("No comparison data available"));
    }

    #[test]
    fn test_format_tokens_formatting() {
        assert_eq!(format_tokens(500), "500");
        assert_eq!(format_tokens(1500), "1.5K");
        assert_eq!(format_tokens(1500000), "1.50M");
    }

    #[test]
    fn test_format_value_with_units() {
        assert_eq!(format_value(0.1234, "USD"), "$0.1234");
        assert_eq!(format_value(1500.0, "Tokens"), "1.5K");
        assert_eq!(format_value(3.14159, "other"), "3.14");
    }

    #[test]
    fn test_html_header_footer() {
        let header = html_header("Test Title");
        assert!(header.contains("<!DOCTYPE html>"));
        assert!(header.contains("Test Title"));
        assert!(header.contains("<style>"));

        let footer = html_footer();
        assert!(footer.contains("</body>"));
        assert!(footer.contains("</html>"));
        assert!(footer.contains("mcp-coder-bench"));
    }

    #[test]
    fn test_format_results_table() {
        let summaries = vec![
            make_summary("baseline", 10000, 0.50),
            make_summary("with-mcp", 8000, 0.40),
        ];

        let table = format_results_table(&summaries);

        assert!(table.contains("<table>"));
        assert!(table.contains("<thead>"));
        assert!(table.contains("<tbody>"));
        assert!(table.contains("baseline"));
        assert!(table.contains("with-mcp"));
        assert!(table.contains("$0.50"));
        assert!(table.contains("100%")); // success rate
    }

    #[test]
    fn test_format_deltas_table() {
        let comparison = Comparison {
            baseline: vec![],
            comparison: vec![],
            deltas: vec![ComparisonDelta {
                baseline_scenario: "baseline".to_string(),
                comparison_scenario: "with-mcp".to_string(),
                token_delta: -2000,
                token_percent_change: -20.0,
                cost_delta: -0.10,
                cost_percent_change: -20.0,
                time_delta: -10.0,
                time_percent_change: -25.0,
                token_significance: None,
                cost_significance: None,
            }],
        };

        let table = format_deltas_table(&comparison);

        assert!(table.contains("<table>"));
        assert!(table.contains("baseline"));
        assert!(table.contains("with-mcp"));
        assert!(table.contains("positive")); // negative delta should be positive class
    }

    #[test]
    fn test_positive_delta_uses_negative_class() {
        let comparison = Comparison {
            baseline: vec![make_summary("baseline", 8000, 0.40)],
            comparison: vec![make_summary("worse", 10000, 0.50)],
            deltas: vec![ComparisonDelta {
                baseline_scenario: "baseline".to_string(),
                comparison_scenario: "worse".to_string(),
                token_delta: 2000, // Positive = regression
                token_percent_change: 25.0,
                cost_delta: 0.10,
                cost_percent_change: 25.0,
                time_delta: 10.0,
                time_percent_change: 20.0,
                token_significance: None,
                cost_significance: None,
            }],
        };

        let html = format_comparison(&comparison).unwrap();

        assert!(html.contains("negative")); // Positive delta should have negative class
    }
}
