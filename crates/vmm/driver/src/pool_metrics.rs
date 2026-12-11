//! The process pool's families: what each partition holds, aims at and builds, and how each take
//! ended. The pool keeps the gauges current itself, so a scrape needs no call into a driver; the
//! node registers [`METRICS`] with its registry.

use agentrun_metrics::{Collection, Counter, Gauge, LabelSet};
use agentrun_vmm_ir::{JailNetwork, JailShape};

/// A partition's shape, as a label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "jail")]
pub enum JailLabel {
    /// No NIC.
    Isolated,
    /// No NIC, with a `vcpus` child leaf.
    IsolatedResizable,
    /// A jail's TAP queues.
    Jailed,
    /// A jail's TAP queues, with a `vcpus` child leaf.
    JailedResizable,
}

impl JailLabel {
    /// The label of a shape.
    pub const fn of(shape: JailShape) -> Self {
        match (shape.network, shape.resizable) {
            (JailNetwork::Isolated, false) => JailLabel::Isolated,
            (JailNetwork::Isolated, true) => JailLabel::IsolatedResizable,
            (JailNetwork::Jailed, false) => JailLabel::Jailed,
            (JailNetwork::Jailed, true) => JailLabel::JailedResizable,
        }
    }
}

/// How a take ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum ClaimOutcome {
    /// A stocked process served it.
    Hit,
    /// None did: the start spawned its own.
    Miss,
}

/// The labels of a take.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
pub struct ClaimLabels {
    /// The shape the start asked for.
    pub jail: JailLabel,
    /// How the take ended.
    pub outcome: ClaimOutcome,
}

/// The pool's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_")]
pub struct PoolMetrics {
    /// The stocked processes each partition holds ready.
    process_pool_available: Gauge<JailLabel, { JailLabel::CARDINALITY }>,
    /// Each partition's target.
    process_pool_target: Gauge<JailLabel, { JailLabel::CARDINALITY }>,
    /// The processes each partition is building.
    process_pool_refilling: Gauge<JailLabel, { JailLabel::CARDINALITY }>,
    /// The pool's takes, by shape and outcome.
    process_pool_claims_total: Counter<ClaimLabels, { ClaimLabels::CARDINALITY }>,
}

impl PoolMetrics {
    /// Sets a partition's gauges.
    pub fn partition(&self, shape: JailShape, ready: usize, target: usize, refilling: usize) {
        let label = JailLabel::of(shape);
        self.process_pool_available.with(label).set(saturate(ready));
        self.process_pool_target.with(label).set(saturate(target));
        self.process_pool_refilling
            .with(label)
            .set(saturate(refilling));
    }

    /// Counts a take of `shape`.
    pub fn claim(&self, shape: JailShape, hit: bool) {
        let outcome = if hit {
            ClaimOutcome::Hit
        } else {
            ClaimOutcome::Miss
        };
        self.process_pool_claims_total
            .with(ClaimLabels {
                jail: JailLabel::of(shape),
                outcome,
            })
            .inc();
    }

    /// The takes of `shape` that ended in `outcome` so far.
    pub fn claims(&self, shape: JailShape, outcome: ClaimOutcome) -> u64 {
        self.process_pool_claims_total.get(ClaimLabels {
            jail: JailLabel::of(shape),
            outcome,
        })
    }

    /// The stocked processes of `shape` held ready, as last published.
    pub fn available(&self, shape: JailShape) -> i64 {
        self.process_pool_available.get(JailLabel::of(shape))
    }
}

impl std::fmt::Debug for PoolMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PoolMetrics").finish_non_exhaustive()
    }
}

fn saturate(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// The process's pool families: one backend runs per process.
pub static METRICS: PoolMetrics = PoolMetrics::new();

#[cfg(test)]
#[path = "pool_metrics.test.rs"]
mod tests;
