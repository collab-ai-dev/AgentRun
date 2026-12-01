//! The admin worker's metric families. The binary registers [`METRICS`] with its registry.

use agentrun_metrics::{Collection, Counter, Gauge, LabelSet};

/// A loop of the worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "loop")]
pub enum Loop {
    Tenure,
    Reconcile,
    Master,
    Warm,
}

/// How a tenure claim ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum ClaimOutcome {
    Acquired,
    Renewed,
    Elsewhere,
    Refused,
    Unanswered,
}

/// A coordinated operation's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "kind")]
pub enum PassKind {
    Fork,
    TemplatePrepare,
    TemplatePublish,
    ToolkitBuild,
}

/// What a probe found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum ProbeOutcome {
    Answered,
    Unreachable,
    NoStream,
}

/// Something the warm controller did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "action")]
pub enum WarmAction {
    Create,
    CreateFailure,
    Retire,
    Renewal,
    SourceMove,
    StaleRetire,
    Trim,
}

/// Who a failed call went to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "target")]
pub enum Target {
    Store,
    Node,
    ApiServer,
    Redis,
}

/// The admin worker's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_admin_")]
pub struct AdminMetrics {
    /// Rounds each loop ran.
    pub rounds_total: Counter<Loop, { Loop::CARDINALITY }>,
    /// Tenure claims, by outcome.
    pub tenure_claims_total: Counter<ClaimOutcome, { ClaimOutcome::CARDINALITY }>,
    /// 1 while this process holds the cell tenure.
    pub tenure_held: Gauge<(), 1>,
    /// Coordinated passes started, by kind.
    pub passes_total: Counter<PassKind, { PassKind::CARDINALITY }>,
    /// Open operations failed at their deadline.
    pub operations_expired_total: Counter<(), 1>,
    /// Expired tombstones the lost-node reap wrote.
    pub tombstones_total: Counter<(), 1>,
    /// Rounds the reap stopped judging because too many probes failed.
    pub reap_halts_total: Counter<(), 1>,
    /// Probes, by outcome.
    pub probes_total: Counter<ProbeOutcome, { ProbeOutcome::CARDINALITY }>,
    /// Pending anchors confirmed, reverted or fenced by the settler.
    pub settled_total: Counter<(), 1>,
    /// Node notices answered.
    pub notices_total: Counter<(), 1>,
    /// Replica restores asked of an API server.
    pub recoveries_total: Counter<(), 1>,
    /// Handoffs advanced.
    pub advances_total: Counter<(), 1>,
    /// Migrations an evacuation started.
    pub evacuation_starts_total: Counter<(), 1>,
    /// Template target pushes a node accepted.
    pub target_pushes_total: Counter<(), 1>,
    /// Quota reconciles written.
    pub quota_reconciles_total: Counter<(), 1>,
    /// What the warm controller did.
    pub warm_actions_total: Counter<WarmAction, { WarmAction::CARDINALITY }>,
    /// Calls that failed, by target.
    pub call_failures_total: Counter<Target, { Target::CARDINALITY }>,
}

impl std::fmt::Debug for AdminMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AdminMetrics")
    }
}

/// The process's admin worker families.
pub static METRICS: AdminMetrics = AdminMetrics::new();
