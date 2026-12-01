//! The metrics of the node's chains.

use agentrun_metrics::{Collection, Counter};

/// The metrics of the node's chains; the node registers [`METRICS`] in its registry.
#[derive(Collection)]
#[metrics(prefix = "agentrun_node_")]
pub struct ChainMetrics {
    /// File bases copied across disks, where a hard link could not cross a filesystem.
    base_copies_total: Counter,
}

impl std::fmt::Debug for ChainMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChainMetrics")
            .field("base_copies_total", &self.base_copies_total.value())
            .finish()
    }
}

impl ChainMetrics {
    /// Counts a base copied across disks.
    pub(crate) fn base_copied(&self) {
        self.base_copies_total.inc();
    }

    /// The bases copied across disks since the process started.
    pub fn base_copies(&self) -> u64 {
        self.base_copies_total.value()
    }
}

/// The metrics of this process's chains.
pub static METRICS: ChainMetrics = ChainMetrics::new();
