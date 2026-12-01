//! The placement engine's metric families.

use agentrun_metrics::{Collection, Histogram, LabelSet};

/// A step of a placement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum Step {
    /// From the queue to admission.
    Queued,
    /// From admission to the send, an offer wait included.
    Sent,
    /// From the send to the node's `creating` or `ready`.
    Accepted,
}

const STEP_EDGES: [f64; 10] = [0.001, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 5.0];

/// The placement engine's families.
#[derive(Collection, Debug)]
#[metrics(prefix = "agentrun_placement_")]
pub struct PlacementMetrics {
    /// The time each step of a placement took; none includes the node's start.
    #[metric(buckets = STEP_EDGES)]
    pub step_seconds: Histogram<10, Step, { Step::CARDINALITY }>,
}

/// The process's placement families; a process registers them with its registry.
pub static PLACEMENT_METRICS: PlacementMetrics = PlacementMetrics::new();
