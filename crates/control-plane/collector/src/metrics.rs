//! The collector's metric families. The binary registers [`METRICS`] with its registry.

use agentrun_internal_api::models::CondemnationMode;
use agentrun_metrics::{Collection, Counter, Gauge, LabelSet};

/// How a round ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum RoundLabel {
    /// Another collector holds the tenure, or the lease disagrees with this clock.
    NotHeld,
    /// No copy is a candidate.
    Idle,
    /// A dry run recorded its ledger.
    Ledger,
    /// A node did not answer the condemnation; it waits for the next round.
    AwaitingNodes,
    /// The store refused the decision: the admitted incarnations moved.
    DecisionRefused,
    /// An observed condemnation is decided and held for a round.
    Observing,
    /// The doomed copies are deleted and the condemnation purged.
    Purged,
    /// A delete did not land; the copies stay condemned for the next round.
    DeleteIncomplete,
    /// The tenure was lost during the round.
    TenureLost,
    /// A store or origin call failed.
    Failed,
}

/// The collector's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_collector_")]
pub struct CollectorMetrics {
    /// 1 while this collector holds its origin's tenure.
    pub tenure_held: Gauge,
    /// The mode: 0 `dry_run`, 1 `observe`, 2 `enforce`.
    pub mode: Gauge,
    /// Rounds, by how they ended.
    pub rounds_total: Counter<RoundLabel, { RoundLabel::CARDINALITY }>,
    /// How long the condemnation a round waits with has been open; 0 where none waits.
    pub condemnation_age_seconds: Gauge,
    /// The admitted nodes that did not answer it.
    pub unanswered_nodes: Gauge,
    /// When a condemnation was last deleted and purged, in Unix seconds.
    pub last_purge_timestamp_seconds: Gauge,
    /// The bytes of the copies the last walk found that no record reaches, up to its bound.
    pub unreached_bytes: Gauge,
    /// The keys that the last walk met and that no collection deletes: no upload writes such a key,
    /// or the origin did not say when it was uploaded.
    pub unknown_keys: Gauge,
    /// How long the last walk over the origin took.
    pub listing_seconds: Gauge,
    /// Objects recorded as candidates of a condemnation.
    pub candidates_total: Counter,
    /// Objects a decision doomed.
    pub doomed_total: Counter,
    /// Copies deleted, or found already gone.
    pub deleted_total: Counter,
    /// Copies the store holds present that a listing of the origin did not find.
    pub lost_total: Counter,
    /// Ready artifacts that may name a copy the origin lost, as the last comparison counted them.
    pub artifacts_with_lost_objects: Gauge,
    /// When a comparison of the store's copies with the origin last ended, in Unix seconds.
    pub compared_timestamp_seconds: Gauge,
    /// Tenures lost to another holder or a higher fence.
    pub tenure_lost_total: Counter,
}

impl std::fmt::Debug for CollectorMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CollectorMetrics")
            .field("tenure_held", &self.tenure_held.value())
            .field("deleted_total", &self.deleted_total.value())
            .finish_non_exhaustive()
    }
}

/// The process's collector families.
pub static METRICS: CollectorMetrics = CollectorMetrics::new();

/// The gauge value of a mode.
pub const fn mode_value(mode: CondemnationMode) -> i64 {
    match mode {
        CondemnationMode::DryRun => 0,
        CondemnationMode::Observe => 1,
        CondemnationMode::Enforce => 2,
    }
}
