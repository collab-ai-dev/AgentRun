//! The node store's metric families. The binary registers [`METRICS`] with its registry.

use agentrun_metrics::{Collection, Gauge, Histogram, LabelSet};

/// What a hold of a writer is for: each hold names its use, and the store reports the wait and
/// the hold of each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "use")]
pub enum WriterUse {
    /// A start's admission: the row admitted.
    Admission,
    /// A lifecycle step of a row and its operation.
    Step,
    /// A seal: a step no start waits on.
    Seal,
    /// The native network journal, admissions and marks.
    Network,
    /// Restore refusals.
    Refusal,
    /// Create cancellations.
    Cancellation,
    /// What a step records in the node database: artifacts, archives, encodes, kept copies.
    StepRecords,
    /// Template pulls.
    TemplatePulls,
    /// Node identity and condemnations.
    Registration,
    /// Publications.
    Publications,
    /// Disk records: cuts, heads and objects.
    DiskRecords,
    /// The mount ledgers.
    Mounts,
    /// Replica rounds.
    ReplicaRounds,
    /// Handoffs: peer custody.
    Handoffs,
    /// The operator drain and other node metadata.
    Metadata,
    /// History retention.
    History,
    /// The reconcile of records no row stands on.
    Reconcile,
    /// The write probe.
    Probe,
    /// The open of the store.
    Open,
}

impl WriterUse {
    /// Every use.
    pub const ALL: &'static [WriterUse] = &[
        WriterUse::Admission,
        WriterUse::Step,
        WriterUse::Seal,
        WriterUse::Network,
        WriterUse::Refusal,
        WriterUse::Cancellation,
        WriterUse::StepRecords,
        WriterUse::TemplatePulls,
        WriterUse::Registration,
        WriterUse::Publications,
        WriterUse::DiskRecords,
        WriterUse::Mounts,
        WriterUse::ReplicaRounds,
        WriterUse::Handoffs,
        WriterUse::Metadata,
        WriterUse::History,
        WriterUse::Reconcile,
        WriterUse::Probe,
        WriterUse::Open,
    ];
}

/// 14 edges from 10 µs to 5 s.
pub const WRITER_EDGES: [f64; 14] = [
    0.000_01, 0.000_025, 0.000_05, 0.000_1, 0.000_25, 0.000_5, 0.001, 0.002_5, 0.005, 0.01, 0.05,
    0.25, 1.0, 5.0,
];

/// 12 edges from 100 µs to 10 s.
pub const CHECKPOINT_EDGES: [f64; 12] = [
    0.000_1, 0.000_25, 0.000_5, 0.001, 0.002_5, 0.005, 0.01, 0.05, 0.25, 1.0, 2.5, 10.0,
];

/// The node store's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_store_")]
pub struct StoreMetrics {
    /// The wait for a database's writer, by the use of the hold.
    #[metric(buckets = WRITER_EDGES)]
    pub writer_wait_seconds: Histogram<14, WriterUse, { WriterUse::CARDINALITY }>,
    /// The hold of a database's writer, by its use.
    #[metric(buckets = WRITER_EDGES)]
    pub writer_hold_seconds: Histogram<14, WriterUse, { WriterUse::CARDINALITY }>,
    /// Each checkpoint pass of a database's log.
    #[metric(buckets = CHECKPOINT_EDGES)]
    pub checkpoint_seconds: Histogram<12>,
    /// The bytes of every database without its log, after the latest pass.
    pub database_bytes: Gauge,
    /// The bytes of every database's log after the latest pass.
    pub wal_bytes: Gauge,
}

/// The process's node store families.
pub static METRICS: StoreMetrics = StoreMetrics::new();

impl std::fmt::Debug for StoreMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoreMetrics").finish_non_exhaustive()
    }
}
