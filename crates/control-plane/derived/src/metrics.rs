//! What the derived state's metric families count. All of it may lag, drop and fail by design, so
//! an operator sees only here that it does.

use agentrun_metrics::{Collection, Counter, Gauge, LabelSet};

/// What came of a directory change that waited for the shared directory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "result")]
pub enum ChangeLabel {
    /// It is in the shared directory now.
    Written,
    /// The shared directory held as much or newer.
    Unchanged,
    /// The shared directory names another owner at the same tenancy.
    Conflict,
    /// The store refused this one change; it is not sent again.
    Refused,
    /// Too many waited: the oldest was given up.
    Dropped,
    /// The store did not answer; it waits for the next batch.
    Failed,
}

/// A kind of call to the shared store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "call")]
pub enum CallLabel {
    /// A directory lookup.
    DirectoryRead,
    /// A round of directory changes.
    DirectoryWrite,
    /// A charge, a return or a reconcile of the approximate quota.
    Quota,
    /// A read or a write of the deadline mirror.
    Deadlines,
    /// A replica that says that it lives, and counts those that do.
    Replicas,
    /// An announced template generation, told or read.
    Announce,
    /// A read of the store's clock.
    Clock,
}

/// How a call ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "result")]
pub enum CallEndLabel {
    /// It was answered.
    Ok,
    /// The store answered with an error.
    Error,
    /// The connection broke, or no answer came in time.
    Silent,
    /// The store had not answered for a while, or was never reached: nothing was sent.
    Unsent,
}

/// A kind of call and how it ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
pub struct CallLabels {
    /// The call.
    pub call: CallLabel,
    /// Its end.
    pub result: CallEndLabel,
}

/// Why a node's whole deadline hash was written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "reason")]
pub enum ReplaceLabel {
    /// The writer had not written it yet.
    First,
    /// The store had lost it, or part of it.
    Missing,
    /// Nobody knows whether the last write arrived.
    Unconfirmed,
}

/// Where an entry stood that names a node this process may not ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "source")]
pub enum HintSourceLabel {
    /// The process's own view.
    Local,
    /// The shared directory.
    Shared,
}

/// The derived state's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_")]
pub struct DerivedMetrics {
    /// Directory changes that waited for the shared directory, by what came of them.
    pub directory_changes_total: Counter<ChangeLabel, { ChangeLabel::CARDINALITY }>,
    /// Directory changes that wait now.
    pub directory_pending: Gauge,
    /// How long the oldest of them has waited, as of the last change or round.
    pub directory_oldest_pending_seconds: Gauge,
    /// Directory entries that were no hint because they name a node this process may not ask.
    pub directory_hints_unusable_total: Counter<HintSourceLabel, { HintSourceLabel::CARDINALITY }>,
    /// Calls to the shared store, by kind and end.
    pub derived_calls_total: Counter<CallLabels, { CallLabels::CARDINALITY }>,
    /// Whether the shared store answers: 1, or 0 while calls to it fail at once.
    pub derived_connected: Gauge,
    /// Connections to the shared store that were made: the first, and one for each it replaced.
    pub derived_connections_total: Counter,
    /// Whole deadline hashes written, by why.
    pub deadline_replaces_total: Counter<ReplaceLabel, { ReplaceLabel::CARDINALITY }>,
}

impl std::fmt::Debug for DerivedMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DerivedMetrics")
    }
}

/// The process's derived state families.
pub static DERIVED_METRICS: DerivedMetrics = DerivedMetrics::new();
