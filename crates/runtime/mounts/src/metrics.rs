//! The mount plane's metric families. The binary registers [`METRICS`] with its registry.

use agentrun_metrics::{Collection, Counter, Gauge, LabelSet};

use crate::session::SessionPhase;

/// What reconciliation found of a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "class")]
pub enum ReconcileClass {
    /// The probe found the endpoint serving.
    Healthy,
    /// An acquire's lost answer was applied: the session became ready.
    Adopted,
    /// An acquire's lost answer was not applied: the identity is free.
    Freed,
    /// The endpoint was stale or missing and no live device stood on it: made again.
    Reacquired,
    /// The endpoint was stale or missing under a live device: degraded, never repaired.
    Degraded,
    /// No sandbox holds the session, or a teardown left it releasing: its release is still to be
    /// done.
    Releasing,
    /// The provider is missing, cannot say, or its probe or rebuild failed.
    Unrecoverable,
}

impl ReconcileClass {
    /// Every class.
    pub const ALL: [ReconcileClass; 7] = [
        ReconcileClass::Healthy,
        ReconcileClass::Adopted,
        ReconcileClass::Freed,
        ReconcileClass::Reacquired,
        ReconcileClass::Degraded,
        ReconcileClass::Releasing,
        ReconcileClass::Unrecoverable,
    ];
}

/// The mount plane's metrics.
#[derive(Collection)]
#[metrics(prefix = "agentrun_mount_")]
pub struct MountMetrics {
    /// Mount sessions in the ledger, by phase.
    sessions: Gauge<SessionPhase, { SessionPhase::CARDINALITY }>,
    /// Sessions reconciliation classed, by class.
    reconciled_sessions_total: Counter<ReconcileClass, { ReconcileClass::CARDINALITY }>,
    /// Reconciliation passes that could not read the ledger.
    reconciliation_failures_total: Counter,
    /// 1 once a reconciliation pass has read the whole ledger since the process started.
    ledger_reconciled: Gauge,
}

impl std::fmt::Debug for MountMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MountMetrics")
            .field("ledger_reconciled", &self.ledger_reconciled.value())
            .field(
                "reconciliation_failures_total",
                &self.reconciliation_failures_total.value(),
            )
            .finish_non_exhaustive()
    }
}

impl MountMetrics {
    /// Sets the sessions of each phase to what the ledger holds.
    pub(crate) fn set_sessions(&self, counts: [i64; 4]) {
        for (phase, count) in SessionPhase::ALL.into_iter().zip(counts) {
            self.sessions.with(phase).set(count);
        }
    }

    /// A session entered `phase`.
    pub(crate) fn session_entered(&self, phase: SessionPhase) {
        self.sessions.with(phase).inc();
    }

    /// A session left `phase`.
    pub(crate) fn session_left(&self, phase: SessionPhase) {
        self.sessions.with(phase).dec();
    }

    /// Counts a session reconciliation classed.
    pub(crate) fn reconciled(&self, class: ReconcileClass) {
        self.reconciled_sessions_total.with(class).inc();
    }

    /// Counts a pass that could not read the ledger.
    pub(crate) fn reconciliation_failed(&self) {
        self.reconciliation_failures_total.inc();
    }

    /// Records that a pass read the whole ledger.
    pub(crate) fn ledger_reconciled(&self) {
        self.ledger_reconciled.set(1);
    }

    /// The sessions in `phase`, as last counted.
    pub fn sessions_in(&self, phase: SessionPhase) -> i64 {
        self.sessions.get(phase)
    }

    /// The sessions reconciliation classed as `class`.
    pub fn reconciled_as(&self, class: ReconcileClass) -> u64 {
        self.reconciled_sessions_total.get(class)
    }

    /// The passes that could not read the ledger.
    pub fn reconciliation_failures(&self) -> u64 {
        self.reconciliation_failures_total.value()
    }

    /// Whether a pass read the whole ledger.
    pub fn is_ledger_reconciled(&self) -> bool {
        self.ledger_reconciled.value() == 1
    }
}

/// The mount plane's metrics of this process.
pub static METRICS: MountMetrics = MountMetrics::new();
