//! Metrics collection, parsing, and aggregation.

mod aggregator;
mod collector;
pub mod comparison;
pub mod statistics;
mod types;

pub use aggregator::Aggregator;
pub use collector::MetricsCollector;
pub use comparison::{Comparison, MultiComparison, BestPerformers, SignificanceData, ComparisonDelta};
pub use statistics::*;
pub use types::*;
