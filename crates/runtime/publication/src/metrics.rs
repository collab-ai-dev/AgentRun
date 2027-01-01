//! The publication's metrics. The control process, which encodes, and the remote process, which
//! sends, each serve both collections with their own counts.

use agentrun_metrics::{Collection, Counter, Gauge, Histogram, LabelSet};

/// A phase of an `encode` or a `send`. The first five are an encode's, the others a send's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "phase")]
pub enum PublicationPhase {
    /// The wait for a reclamation of the store.
    Wait,
    /// The closure laid out in the store.
    Layout,
    /// The disk's chain.
    Disk,
    /// The memory's chain.
    Memory,
    /// The closure's other files named by their content, and the record.
    Files,
    /// The choice of the copies: what the origin holds and what is sent.
    Plan,
    /// The objects sent.
    Objects,
    /// The root made and stored.
    Root,
}

impl PublicationPhase {
    /// The phase as its label's value.
    pub const fn as_str(self) -> &'static str {
        match self {
            PublicationPhase::Wait => "wait",
            PublicationPhase::Layout => "layout",
            PublicationPhase::Disk => "disk",
            PublicationPhase::Memory => "memory",
            PublicationPhase::Files => "files",
            PublicationPhase::Plan => "plan",
            PublicationPhase::Objects => "objects",
            PublicationPhase::Root => "root",
        }
    }
}

/// 12 edges from 10 ms to 30 minutes.
const PHASE_EDGES: [f64; 12] = [
    0.01, 0.05, 0.25, 1.0, 5.0, 15.0, 30.0, 60.0, 120.0, 300.0, 600.0, 1800.0,
];

/// The publication steps' families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_publication_")]
pub struct PublicationMetrics {
    /// Bytes of data extents copied to lay closures out.
    pub laid_out_bytes_total: Counter,
    /// Objects encoded or linked into the publication store.
    pub stored_objects_total: Counter,
    /// Disk layers encoded from sealed deltas or images.
    pub layers_encoded_total: Counter,
    /// Disk layers reused from the index of encoded deltas.
    pub layers_reused_total: Counter,
    /// Tails of disk chains at their depth ceiling that were folded into one layer.
    pub tail_folds_total: Counter,
    /// Folded tails that a later encode of the same chain, or of one layer more, took again.
    pub tail_folds_reused_total: Counter,
    /// Encoded bytes of the folded tails.
    pub tail_folded_bytes_total: Counter,
    /// Names found at another size in the publication store and moved aside.
    pub torn_objects_total: Counter,
    /// Bytes a send stored as new copies.
    pub sent_bytes_total: Counter,
    /// Bytes a send found already present.
    pub present_bytes_total: Counter,
    /// Lookups of present copies the cell did not answer: their names went to new copies.
    pub present_lookups_failed_total: Counter,
    /// Roots stored.
    pub roots_total: Counter,
    /// Steps that failed.
    pub steps_failed_total: Counter,
    /// Repeated requests answered from a recorded outcome.
    pub outcomes_replayed_total: Counter,
    /// The phases of encodes and sends, each as it ended.
    #[metric(buckets = PHASE_EDGES)]
    pub phase_seconds: Histogram<12, PublicationPhase, { PublicationPhase::CARDINALITY }>,
}

impl std::fmt::Debug for PublicationMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PublicationMetrics")
            .field("sent_bytes_total", &self.sent_bytes_total.value())
            .field("steps_failed_total", &self.steps_failed_total.value())
            .finish_non_exhaustive()
    }
}

/// The memory encode's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_memory_encode_")]
pub struct EncodeMetrics {
    /// Encodes that selected a chain.
    pub total: Counter,
    /// Encodes that failed.
    pub failed_total: Counter,
    /// Projections repaired from a selected result.
    pub repairs_total: Counter,
    /// Encodes the node owes.
    pub pending: Gauge,
    /// Owed encodes that the node tries no more by itself: a caller that needs one does.
    pub given_up: Gauge,
    /// How long the oldest owed encode has waited.
    pub oldest_pending_seconds: Gauge,
}

impl std::fmt::Debug for EncodeMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EncodeMetrics")
            .field("total", &self.total.value())
            .field("repairs_total", &self.repairs_total.value())
            .finish_non_exhaustive()
    }
}

/// This process's publication metrics.
pub static METRICS: PublicationMetrics = PublicationMetrics::new();

/// This process's memory encode metrics.
pub static ENCODE_METRICS: EncodeMetrics = EncodeMetrics::new();
