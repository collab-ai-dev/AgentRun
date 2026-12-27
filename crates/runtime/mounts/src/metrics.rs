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

/// How a mount came to its session.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum AcquireOutcome {
    /// Its provider made the session's endpoint.
    Made,
    /// Another sandbox, or an earlier run of this one, holds the session already.
    Joined,
    /// No endpoint: the provider refused or failed, or the budget ran out.
    Failed,
}

/// How a session's release ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum ReleaseOutcome {
    /// The endpoint is gone and owes nothing.
    Done,
    /// It is tried again in the background.
    Failed,
    /// The session is quarantined: an operator has to give its credential back.
    Quarantined,
}

/// The mount plane's metrics.
#[derive(Collection)]
#[metrics(prefix = "agentrun_mount_")]
pub struct MountMetrics {
    /// Mount sessions in the ledger, by phase.
    sessions: Gauge<SessionPhase, { SessionPhase::CARDINALITY }>,
    /// Sessions reconciliation classed, by class.
    reconciled_sessions_total: Counter<ReconcileClass, { ReconcileClass::CARDINALITY }>,
    /// Acquires of a session by a mount, by outcome.
    acquires_total: Counter<AcquireOutcome, { AcquireOutcome::CARDINALITY }>,
    /// Releases of sessions, by outcome: one that is tried again counts each time.
    releases_total: Counter<ReleaseOutcome, { ReleaseOutcome::CARDINALITY }>,
    /// Creates, takes and resumes refused because a provider had no room for their mounts.
    room_refusals_total: Counter,
    /// Servers of live mounts that ended under their guests and were started again.
    servers_restarted_total: Counter,
    /// The servers of live mounts that did not serve at the last look, nor start again.
    servers_down: Gauge,
    /// The changes of live mounts that the node's mount servers still owe their stores.
    owed_changes: Gauge,
    /// The bytes of the files among them.
    owed_bytes: Gauge,
    /// How long the oldest of those files is owed.
    owed_oldest_seconds: Gauge,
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

    /// Counts a mount's acquire of its session.
    pub(crate) fn acquired(&self, outcome: AcquireOutcome) {
        self.acquires_total.with(outcome).inc();
    }

    /// Counts a try of a session's release.
    pub(crate) fn released(&self, outcome: ReleaseOutcome) {
        self.releases_total.with(outcome).inc();
    }

    /// Counts a sandbox refused for a provider's room.
    pub(crate) fn no_room(&self) {
        self.room_refusals_total.inc();
    }

    /// Counts a server that was started again under its guests.
    pub(crate) fn server_restarted(&self) {
        self.servers_restarted_total.inc();
    }

    /// Sets the servers that do not serve.
    pub(crate) fn set_servers_down(&self, down: usize) {
        self.servers_down
            .set(i64::try_from(down).unwrap_or(i64::MAX));
    }

    /// The servers that were started again under their guests.
    pub fn servers_restarted(&self) -> u64 {
        self.servers_restarted_total.value()
    }

    /// The servers that did not serve at the last look.
    pub fn servers_down(&self) -> i64 {
        self.servers_down.value()
    }

    /// Sets what the node's mount servers owe their stores.
    pub fn set_owed(&self, changes: u64, bytes: u64, oldest_secs: u64) {
        let of = |value: u64| i64::try_from(value).unwrap_or(i64::MAX);
        self.owed_changes.set(of(changes));
        self.owed_bytes.set(of(bytes));
        self.owed_oldest_seconds.set(of(oldest_secs));
    }

    /// The acquires that ended as `outcome`.
    pub fn acquires(&self, outcome: AcquireOutcome) -> u64 {
        self.acquires_total.get(outcome)
    }

    /// The tries of a release that ended as `outcome`.
    pub fn releases(&self, outcome: ReleaseOutcome) -> u64 {
        self.releases_total.get(outcome)
    }

    /// The sandboxes refused for a provider's room.
    pub fn room_refusals(&self) -> u64 {
        self.room_refusals_total.value()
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
