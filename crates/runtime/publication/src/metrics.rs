//! The publication's metrics. The control process, which encodes, and the remote process, which
//! sends, each serve both collections with their own counts.

use agentrun_metrics::{Collection, Counter};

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
