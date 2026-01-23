//! Statistical functions for benchmark analysis.

use serde::{Deserialize, Serialize};

/// Confidence interval for a mean estimate
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfidenceInterval {
    /// Lower bound of the interval
    pub lower: f64,
    /// Upper bound of the interval
    pub upper: f64,
    /// Confidence level (e.g., 0.95 for 95%)
    pub confidence_level: f64,
}

/// Result of a significance test
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SignificanceResult {
    /// The p-value of the test
    pub p_value: f64,
    /// Whether the result is statistically significant (p < 0.05)
    pub is_significant: bool,
    /// Cohen's d effect size
    pub effect_size: f64,
    /// Human-readable label for effect size
    pub effect_label: String,
}

/// Result of outlier detection
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutlierResult {
    /// Indices of outliers in the original array
    pub outlier_indices: Vec<usize>,
    /// Lower fence (values below are outliers)
    pub lower_fence: f64,
    /// Upper fence (values above are outliers)
    pub upper_fence: f64,
}

/// A bucket in a histogram
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistogramBucket {
    /// Lower bound of the bucket (inclusive)
    pub lower: f64,
    /// Upper bound of the bucket (exclusive, except for last bucket)
    pub upper: f64,
    /// Number of values in this bucket
    pub count: usize,
}

/// Distribution data for visualization
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DistributionData {
    /// Histogram buckets
    pub buckets: Vec<HistogramBucket>,
    /// Minimum value
    pub min: f64,
    /// Maximum value
    pub max: f64,
    /// Median value (50th percentile)
    pub median: f64,
    /// 25th percentile
    pub p25: f64,
    /// 75th percentile
    pub p75: f64,
}

/// Calculate the mean of a slice of values
pub fn mean(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.iter().sum::<f64>() / values.len() as f64
}

/// Calculate the variance of a slice of values
pub fn variance(values: &[f64]) -> f64 {
    if values.len() < 2 {
        return 0.0;
    }
    let m = mean(values);
    let sum_sq: f64 = values.iter().map(|x| (x - m).powi(2)).sum();
    sum_sq / (values.len() - 1) as f64 // Sample variance (Bessel's correction)
}

/// Calculate the standard deviation of a slice of values
pub fn stddev(values: &[f64]) -> f64 {
    variance(values).sqrt()
}

/// Calculate a percentile from a sorted slice of values.
/// `p` should be between 0.0 and 1.0 (e.g., 0.5 for median)
pub fn percentile(sorted_values: &[f64], p: f64) -> f64 {
    if sorted_values.is_empty() {
        return 0.0;
    }
    if sorted_values.len() == 1 {
        return sorted_values[0];
    }

    let p = p.clamp(0.0, 1.0);
    let n = sorted_values.len();

    // Linear interpolation method
    let index = p * (n - 1) as f64;
    let lower_idx = index.floor() as usize;
    let upper_idx = index.ceil() as usize;

    if lower_idx == upper_idx {
        sorted_values[lower_idx]
    } else {
        let fraction = index - lower_idx as f64;
        sorted_values[lower_idx] * (1.0 - fraction) + sorted_values[upper_idx] * fraction
    }
}

/// T-distribution critical values for common confidence levels and degrees of freedom.
/// Returns the two-tailed critical value t_(α/2, df)
fn t_critical(confidence_level: f64, df: usize) -> f64 {
    // Pre-computed t-values for common cases
    // Format: (df, t_0.975) for 95% CI, (df, t_0.995) for 99% CI
    // Using 95% as default (alpha = 0.05, two-tailed)

    if confidence_level >= 0.99 {
        // 99% confidence (alpha = 0.01)
        match df {
            1 => 63.657,
            2 => 9.925,
            3 => 5.841,
            4 => 4.604,
            5 => 4.032,
            6 => 3.707,
            7 => 3.499,
            8 => 3.355,
            9 => 3.250,
            10 => 3.169,
            11 => 3.106,
            12 => 3.055,
            13 => 3.012,
            14 => 2.977,
            15 => 2.947,
            20 => 2.845,
            25 => 2.787,
            30 => 2.750,
            40 => 2.704,
            50 => 2.678,
            60 => 2.660,
            80 => 2.639,
            100 => 2.626,
            _ if df > 100 => 2.576, // Approaches z-score
            _ => {
                // Interpolate for missing values
                if df < 20 {
                    3.169 - (df as f64 - 10.0) * 0.032 // Rough linear interpolation
                } else {
                    2.845 - (df as f64 - 20.0) * 0.002 // Rough linear interpolation
                }
            }
        }
    } else {
        // 95% confidence (alpha = 0.05) - default
        match df {
            1 => 12.706,
            2 => 4.303,
            3 => 3.182,
            4 => 2.776,
            5 => 2.571,
            6 => 2.447,
            7 => 2.365,
            8 => 2.306,
            9 => 2.262,
            10 => 2.228,
            11 => 2.201,
            12 => 2.179,
            13 => 2.160,
            14 => 2.145,
            15 => 2.131,
            20 => 2.086,
            25 => 2.060,
            30 => 2.042,
            40 => 2.021,
            50 => 2.009,
            60 => 2.000,
            80 => 1.990,
            100 => 1.984,
            _ if df > 100 => 1.960, // Approaches z-score
            _ => {
                // Interpolate for missing values
                if df < 20 {
                    2.228 - (df as f64 - 10.0) * 0.014 // Rough linear interpolation
                } else {
                    2.086 - (df as f64 - 20.0) * 0.002 // Rough linear interpolation
                }
            }
        }
    }
}

/// Calculate confidence interval for the mean.
/// Uses t-distribution for small samples.
///
/// Formula: mean ± t_(α/2, n-1) * (stddev / sqrt(n))
pub fn confidence_interval(values: &[f64], confidence_level: f64) -> ConfidenceInterval {
    if values.is_empty() {
        return ConfidenceInterval {
            lower: 0.0,
            upper: 0.0,
            confidence_level,
        };
    }

    if values.len() == 1 {
        return ConfidenceInterval {
            lower: values[0],
            upper: values[0],
            confidence_level,
        };
    }

    let n = values.len();
    let m = mean(values);
    let s = stddev(values);
    let df = n - 1;

    let t = t_critical(confidence_level, df);
    let margin = t * (s / (n as f64).sqrt());

    ConfidenceInterval {
        lower: m - margin,
        upper: m + margin,
        confidence_level,
    }
}

/// Perform Welch's t-test for two independent samples with unequal variances.
/// Returns significance result with p-value approximation and effect size.
pub fn welch_t_test(sample1: &[f64], sample2: &[f64]) -> SignificanceResult {
    if sample1.is_empty() || sample2.is_empty() {
        return SignificanceResult {
            p_value: 1.0,
            is_significant: false,
            effect_size: 0.0,
            effect_label: "n/a".to_string(),
        };
    }

    let n1 = sample1.len() as f64;
    let n2 = sample2.len() as f64;
    let mean1 = mean(sample1);
    let mean2 = mean(sample2);
    let var1 = variance(sample1);
    let var2 = variance(sample2);

    // Welch's t-statistic
    let se = ((var1 / n1) + (var2 / n2)).sqrt();
    if se == 0.0 {
        return SignificanceResult {
            p_value: 1.0,
            is_significant: false,
            effect_size: 0.0,
            effect_label: "n/a".to_string(),
        };
    }

    let t = (mean1 - mean2) / se;

    // Welch-Satterthwaite degrees of freedom
    let df_num = ((var1 / n1) + (var2 / n2)).powi(2);
    let df_denom =
        ((var1 / n1).powi(2) / (n1 - 1.0)) + ((var2 / n2).powi(2) / (n2 - 1.0));

    let df = if df_denom > 0.0 {
        (df_num / df_denom).floor() as usize
    } else {
        1
    };

    // Approximate p-value using t-distribution lookup
    let p_value = approximate_p_value(t.abs(), df);

    // Calculate Cohen's d for effect size
    let d = cohens_d(sample1, sample2);
    let effect_label = effect_size_label(d);

    SignificanceResult {
        p_value,
        is_significant: p_value < 0.05,
        effect_size: d,
        effect_label,
    }
}

/// Approximate two-tailed p-value for t-distribution.
/// Uses lookup tables for common critical values.
fn approximate_p_value(t_abs: f64, df: usize) -> f64 {
    // Look up critical values and return approximate p-value
    let t_05 = t_critical(0.95, df); // Critical value for p=0.05
    let t_01 = t_critical(0.99, df); // Critical value for p=0.01

    if t_abs >= t_01 {
        // p < 0.01
        0.005 // Return approximate small p-value
    } else if t_abs >= t_05 {
        // 0.01 <= p < 0.05
        // Linear interpolation between critical values
        let ratio = (t_abs - t_05) / (t_01 - t_05);
        0.05 - ratio * 0.04
    } else {
        // p >= 0.05
        // Rough approximation for larger p-values
        let ratio = t_abs / t_05;
        0.05 + (1.0 - ratio) * 0.45
    }
}

/// Calculate Cohen's d effect size for two independent samples.
/// Uses pooled standard deviation.
///
/// Formula: d = (mean1 - mean2) / pooled_stddev
pub fn cohens_d(sample1: &[f64], sample2: &[f64]) -> f64 {
    if sample1.is_empty() || sample2.is_empty() {
        return 0.0;
    }

    let n1 = sample1.len() as f64;
    let n2 = sample2.len() as f64;
    let mean1 = mean(sample1);
    let mean2 = mean(sample2);
    let var1 = variance(sample1);
    let var2 = variance(sample2);

    // Pooled standard deviation
    let pooled_var = ((n1 - 1.0) * var1 + (n2 - 1.0) * var2) / (n1 + n2 - 2.0);
    let pooled_sd = pooled_var.sqrt();

    if pooled_sd == 0.0 {
        return 0.0;
    }

    (mean1 - mean2) / pooled_sd
}

/// Get human-readable label for Cohen's d effect size
pub fn effect_size_label(d: f64) -> String {
    let d_abs = d.abs();
    if d_abs < 0.2 {
        "negligible".to_string()
    } else if d_abs < 0.5 {
        "small".to_string()
    } else if d_abs < 0.8 {
        "medium".to_string()
    } else {
        "large".to_string()
    }
}

/// Detect outliers using the IQR method.
/// Outliers are values outside [Q1 - 1.5*IQR, Q3 + 1.5*IQR]
pub fn detect_outliers_iqr(values: &[f64]) -> OutlierResult {
    if values.len() < 4 {
        return OutlierResult {
            outlier_indices: Vec::new(),
            lower_fence: f64::NEG_INFINITY,
            upper_fence: f64::INFINITY,
        };
    }

    let mut sorted: Vec<f64> = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

    let q1 = percentile(&sorted, 0.25);
    let q3 = percentile(&sorted, 0.75);
    let iqr = q3 - q1;

    let lower_fence = q1 - 1.5 * iqr;
    let upper_fence = q3 + 1.5 * iqr;

    let outlier_indices: Vec<usize> = values
        .iter()
        .enumerate()
        .filter(|(_, v)| **v < lower_fence || **v > upper_fence)
        .map(|(i, _)| i)
        .collect();

    OutlierResult {
        outlier_indices,
        lower_fence,
        upper_fence,
    }
}

/// Create a histogram from values.
pub fn histogram(values: &[f64], num_buckets: usize) -> DistributionData {
    if values.is_empty() {
        return DistributionData {
            buckets: Vec::new(),
            min: 0.0,
            max: 0.0,
            median: 0.0,
            p25: 0.0,
            p75: 0.0,
        };
    }

    let mut sorted: Vec<f64> = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));

    let min = sorted[0];
    let max = sorted[sorted.len() - 1];
    let median = percentile(&sorted, 0.5);
    let p25 = percentile(&sorted, 0.25);
    let p75 = percentile(&sorted, 0.75);

    let num_buckets = num_buckets.max(1);
    let range = max - min;

    let buckets = if range == 0.0 {
        // All values are the same
        vec![HistogramBucket {
            lower: min,
            upper: max,
            count: values.len(),
        }]
    } else {
        let bucket_width = range / num_buckets as f64;
        let mut buckets: Vec<HistogramBucket> = (0..num_buckets)
            .map(|i| {
                let lower = min + i as f64 * bucket_width;
                let upper = if i == num_buckets - 1 {
                    max + f64::EPSILON // Ensure last bucket includes max
                } else {
                    min + (i + 1) as f64 * bucket_width
                };
                HistogramBucket {
                    lower,
                    upper,
                    count: 0,
                }
            })
            .collect();

        // Count values in each bucket
        for &v in values {
            let bucket_idx = ((v - min) / bucket_width).floor() as usize;
            let bucket_idx = bucket_idx.min(num_buckets - 1);
            buckets[bucket_idx].count += 1;
        }

        buckets
    };

    DistributionData {
        buckets,
        min,
        max,
        median,
        p25,
        p75,
    }
}

/// Remove outliers from a slice and return the filtered values with their original indices.
pub fn filter_outliers(values: &[f64]) -> Vec<(usize, f64)> {
    let outliers = detect_outliers_iqr(values);
    values
        .iter()
        .enumerate()
        .filter(|(i, _)| !outliers.outlier_indices.contains(i))
        .map(|(i, &v)| (i, v))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mean() {
        assert_eq!(mean(&[]), 0.0);
        assert_eq!(mean(&[5.0]), 5.0);
        assert_eq!(mean(&[1.0, 2.0, 3.0, 4.0, 5.0]), 3.0);
    }

    #[test]
    fn test_variance_and_stddev() {
        let values = [2.0, 4.0, 4.0, 4.0, 5.0, 5.0, 7.0, 9.0];
        let v = variance(&values);
        assert!((v - 4.571).abs() < 0.01);
        assert!((stddev(&values) - 2.138).abs() < 0.01);
    }

    #[test]
    fn test_percentile() {
        let sorted = vec![1.0, 2.0, 3.0, 4.0, 5.0];
        assert_eq!(percentile(&sorted, 0.0), 1.0);
        assert_eq!(percentile(&sorted, 1.0), 5.0);
        assert_eq!(percentile(&sorted, 0.5), 3.0);
        assert_eq!(percentile(&sorted, 0.25), 2.0);
        assert_eq!(percentile(&sorted, 0.75), 4.0);
    }

    #[test]
    fn test_confidence_interval() {
        // Sample: 10 values with known mean=50, stddev≈10
        let values = vec![40.0, 45.0, 48.0, 50.0, 50.0, 50.0, 52.0, 55.0, 58.0, 52.0];
        let ci = confidence_interval(&values, 0.95);

        assert_eq!(ci.confidence_level, 0.95);
        assert!(ci.lower < 50.0);
        assert!(ci.upper > 50.0);
        // Mean is 50, CI should contain it
        let m = mean(&values);
        assert!(ci.lower < m && ci.upper > m);
    }

    #[test]
    fn test_cohens_d() {
        // Large effect size: clearly different groups
        let group1 = vec![10.0, 12.0, 11.0, 13.0, 10.0];
        let group2 = vec![20.0, 22.0, 21.0, 23.0, 20.0];
        let d = cohens_d(&group1, &group2);
        assert!(d.abs() > 0.8); // Large effect

        // Same group - no effect
        let d_same = cohens_d(&group1, &group1);
        assert!(d_same.abs() < 0.01);
    }

    #[test]
    fn test_welch_t_test() {
        // Significantly different samples
        let sample1 = vec![10.0, 12.0, 11.0, 13.0, 10.0, 11.0, 12.0, 10.0];
        let sample2 = vec![20.0, 22.0, 21.0, 23.0, 20.0, 21.0, 22.0, 20.0];
        let result = welch_t_test(&sample1, &sample2);

        assert!(result.is_significant);
        assert!(result.p_value < 0.05);
        assert_eq!(result.effect_label, "large");

        // Same samples - not significant
        let result_same = welch_t_test(&sample1, &sample1);
        assert!(!result_same.is_significant);
    }

    #[test]
    fn test_detect_outliers_iqr() {
        let values = vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 100.0];
        let result = detect_outliers_iqr(&values);

        assert_eq!(result.outlier_indices, vec![9]); // 100.0 is an outlier
        assert!(result.lower_fence < 1.0);
        assert!(result.upper_fence < 100.0);
    }

    #[test]
    fn test_histogram() {
        let values = vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0];
        let dist = histogram(&values, 5);

        assert_eq!(dist.buckets.len(), 5);
        assert_eq!(dist.min, 1.0);
        assert_eq!(dist.max, 10.0);
        assert_eq!(dist.median, 5.5);

        // Total count should match input
        let total: usize = dist.buckets.iter().map(|b| b.count).sum();
        assert_eq!(total, 10);
    }

    #[test]
    fn test_effect_size_label() {
        assert_eq!(effect_size_label(0.1), "negligible");
        assert_eq!(effect_size_label(0.3), "small");
        assert_eq!(effect_size_label(0.6), "medium");
        assert_eq!(effect_size_label(1.0), "large");
        assert_eq!(effect_size_label(-0.9), "large"); // Works with negative
    }

    #[test]
    fn test_filter_outliers() {
        let values = vec![1.0, 2.0, 3.0, 4.0, 5.0, 100.0];
        let filtered = filter_outliers(&values);

        // Should keep indices 0-4, exclude index 5 (100.0)
        assert_eq!(filtered.len(), 5);
        assert!(!filtered.iter().any(|(_, v)| *v == 100.0));
    }
}
