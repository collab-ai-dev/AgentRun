//! The metrics of the node's chains.

use agentrun_metrics::{Collection, Counter};

/// The metrics of the node's chains; the node registers [`METRICS`] in its registry.
#[derive(Collection)]
#[metrics(prefix = "agentrun_node_")]
pub struct ChainMetrics {
    /// File bases copied across disks, where a hard link could not cross a filesystem.
    base_copies_total: Counter,
    /// Moves of a drive to a new writer that a stop of the node or a lost answer left open and
    /// that were finished or taken back.
    drive_moves_settled_total: Counter,
    /// Open moves of a drive that could not be settled: nobody could say which writer the VMM
    /// serves, or it serves a writer over a parent that is not sealed. Every file was kept.
    drive_moves_unsettled_total: Counter,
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

    /// Counts an open move of a drive that was finished or taken back.
    pub(crate) fn move_settled(&self) {
        self.drive_moves_settled_total.inc();
    }

    /// Counts an open move of a drive that could not be settled.
    pub(crate) fn move_unsettled(&self) {
        self.drive_moves_unsettled_total.inc();
    }

    /// The open moves that could not be settled since the process started.
    pub fn moves_unsettled(&self) -> u64 {
        self.drive_moves_unsettled_total.value()
    }

    /// The bases copied across disks since the process started.
    pub fn base_copies(&self) -> u64 {
        self.base_copies_total.value()
    }
}

/// The metrics of this process's chains.
pub static METRICS: ChainMetrics = ChainMetrics::new();
