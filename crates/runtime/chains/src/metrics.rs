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
    /// Cuts after which the VMM's engine did not stand on the files that the chain's names
    /// give: it went on with its old list, so the cut brought its chain nearer to the limit and
    /// a fold freed nothing.
    drive_rebases_missed_total: Counter,
    /// Folds of a capture that failed: its checkpoint keeps the chain as it was, deeper and with
    /// more bytes than the fold would have left it.
    chain_folds_failed_total: Counter,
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

    /// Counts a fold of a capture that failed.
    pub(crate) fn fold_failed(&self) {
        self.chain_folds_failed_total.inc();
    }

    /// The folds of captures that failed since the process started.
    pub fn folds_failed(&self) -> u64 {
        self.chain_folds_failed_total.value()
    }

    /// Counts a cut whose engine did not take the files that the chain's names give. Only Linux
    /// shows which files a VMM has open.
    #[cfg(target_os = "linux")]
    pub(crate) fn rebase_missed(&self) {
        self.drive_rebases_missed_total.inc();
    }

    /// The cuts whose engine did not take the files of the chain's names.
    pub fn rebases_missed(&self) -> u64 {
        self.drive_rebases_missed_total.value()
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
