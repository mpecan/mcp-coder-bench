//! Metrics collection, parsing, and aggregation.

mod aggregator;
mod collector;
pub mod comparison;
pub mod statistics;
mod types;

pub use aggregator::Aggregator;
pub use collector::MetricsCollector;
pub use comparison::{
    BestPerformers, Comparison, ComparisonDelta, MultiComparison, SignificanceData,
};
pub use statistics::*;
pub use types::*;
