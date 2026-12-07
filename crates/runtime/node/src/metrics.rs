//! The engine's metric families. The binary registers [`METRICS`] with its registry.

use agentrun_metrics::{Collection, Counter, Gauge, Histogram, LabelSet};

/// A lane of the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "lane")]
pub enum LaneLabel {
    /// Gets, queries and metrics.
    Reads,
    /// Kills, deletes, touches, pauses, snapshots and cancels.
    Mutations,
    /// Everything that starts a guest.
    Starts,
    /// Work after an answer.
    Background,
}

/// Why a VMM's death ended its run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "reason")]
pub enum DeathReason {
    /// The kernel's OOM killer acted in the VMM's leaf.
    OomKilled,
    /// The VMM exited on its own.
    VmmExited,
    /// A keeper ended it: the backing it read through ended or stopped answering.
    BackingLost,
}

/// What one probe of a guest agent found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum CheckOutcome {
    /// The agent answered.
    Answered,
    /// The agent did not answer within the probe's bound.
    Missed,
}

/// Where a pushed startup checkpoint of the node's class stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "state")]
pub enum StartupFillState {
    /// Its lay-out is due.
    Wanted,
    /// Its lay-out runs.
    Laying,
    /// Laid out: its jobs are filled.
    Held,
    /// Held, and every flat form its ask names is settled.
    Ready,
    /// Not laid out, for a reason.
    Declined,
}

/// Where a pushed template target stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "state")]
pub enum TemplateTargetState {
    /// Its pull is due.
    Wanted,
    /// Its pull runs.
    Pulling,
    /// The node holds it.
    Held,
    /// Its last pull failed; it waits for its retry.
    Failed,
}

/// 14 edges from 10 µs to 10 s.
pub const LANE_WAIT_EDGES: [f64; 14] = [
    0.000_01, 0.000_025, 0.000_05, 0.000_1, 0.000_25, 0.000_5, 0.001, 0.002_5, 0.01, 0.05, 0.25,
    1.0, 2.5, 10.0,
];

/// The engine's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_")]
pub struct EngineMetrics {
    /// Each lane's bound.
    pub lane_limit: Gauge<LaneLabel, { LaneLabel::CARDINALITY }>,
    /// The calls each lane runs.
    pub lane_running: Gauge<LaneLabel, { LaneLabel::CARDINALITY }>,
    /// The calls waiting for a place of each lane.
    pub lane_waiting: Gauge<LaneLabel, { LaneLabel::CARDINALITY }>,
    /// Each call's wait for its lane.
    #[metric(buckets = LANE_WAIT_EDGES)]
    pub lane_wait_seconds: Histogram<14, LaneLabel, { LaneLabel::CARDINALITY }>,
    /// The restore gate's bound.
    pub restores_limit: Gauge,
    /// The restores the gate holds, running or waiting for a place of the starts lane.
    pub restores_held: Gauge,
    /// The most restores the gate held at once.
    pub restores_held_peak: Gauge,
    /// Restores the gate refused.
    pub restores_refused_total: Counter,
    /// Runs a VMM's death ended, by reason.
    pub vmm_deaths_total: Counter<DeathReason, { DeathReason::CARDINALITY }>,
    /// Probes of guest agents, by outcome.
    pub agent_checks_total: Counter<CheckOutcome, { CheckOutcome::CARDINALITY }>,
    /// Running guests whose agent is reported unresponsive.
    pub agents_unresponsive: Gauge,
    /// Own pauses that failed and wait for a retry.
    pub own_pause_failures_total: Counter,
    /// Own pauses waiting for their retry.
    pub own_pause_waiting: Gauge,
    /// Launches waiting for their VMM's exit before they are released.
    pub launch_release_waiting: Gauge,
    /// Launches admitted on the launch ledger.
    pub launch_plans: Gauge,
    /// Leases of flat memory images held by executions that map them.
    pub flat_memory_leases: Gauge,
    /// Decodes of flat memory images running.
    pub flat_memory_decoding: Gauge,
    /// Flat memory images installed into the catalog.
    pub flat_memory_installed_total: Counter,
    /// The bytes on disk of the flat memory images installed.
    pub flat_memory_installed_bytes_total: Counter,
    /// Flat memory images the disk guard evicted.
    pub flat_memory_evicted_total: Counter,
    /// The bytes on disk of the flat memory images evicted.
    pub flat_memory_evicted_bytes_total: Counter,
    /// Restores of a checkpoint with a chain that found no flat memory image of it: none
    /// offered at the plan, or the planned one gone at the lease.
    pub flat_memory_misses_total: Counter,
    /// Builds of flat memory images that failed, a cancelled decode included.
    pub flat_memory_build_failures_total: Counter,
    /// Maintenance jobs the maintenance ledger refused: no room, or a foreground job waiting.
    pub maintenance_ledger_refused_total: Counter,
    /// Hydration fills running.
    pub hydration_fills: Gauge,
    /// Hydration jobs the last pass left waiting.
    pub hydration_waiting: Gauge,
    /// The bytes the last pass's jobs lacked.
    pub hydration_missing_bytes: Gauge,
    /// The bytes hydration fills brought in: objects filled whole and extents warmed.
    pub hydration_filled_bytes_total: Counter,
    /// The bytes of the objects a hydration fill found its store held whole already.
    pub hydration_cached_bytes_total: Counter,
    /// Hydration fills that did not finish: an object failed or was busy, no outcome came, or
    /// the fill's thread did not start.
    pub hydration_failed_total: Counter,
    /// Pushed startup checkpoints of the node's class, by state.
    pub startup_fill_checkpoints: Gauge<StartupFillState, { StartupFillState::CARDINALITY }>,
    /// Pushed template targets, by state.
    pub template_targets: Gauge<TemplateTargetState, { TemplateTargetState::CARDINALITY }>,
    /// The bytes the hot entries may hold in the sparse cache.
    pub hot_budget_bytes: Gauge,
    /// Hot entries held.
    pub hot_entries: Gauge,
    /// The bytes the hot entries hold, each chunk once.
    pub hot_held_bytes: Gauge,
    /// The bytes of the hot entries let go: not derived, idle, or beyond the budget.
    pub hot_let_go_bytes_total: Counter,
    /// The bytes withdrawing let-go hot entries handed back to the sparse cache.
    pub hot_reclaimed_bytes_total: Counter,
    /// Hot jobs not started because the ledger had no room for them.
    pub hot_skipped_for_budget_total: Counter,
}

impl std::fmt::Debug for EngineMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EngineMetrics").finish_non_exhaustive()
    }
}

/// The process's engine families.
pub static METRICS: EngineMetrics = EngineMetrics::new();
