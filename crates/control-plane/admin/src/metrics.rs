//! The admin worker's metric families. The binary registers [`METRICS`] with its registry.

use agentrun_fact_wire::Gap;
use agentrun_fact_wire::follow::StreamEnd;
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

/// Why a quota round wrote no counter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "reason")]
pub enum QuotaFailure {
    /// The tenants' policies are not read yet, so nobody knows whom to count.
    Policies,
    /// No admitted node's fact stream speaks, and seeing nothing is not a count of zero.
    Facts,
    /// A node reported a sandbox for a tenant that its ID does not name.
    Roster,
    /// The control store did not say which sandboxes are archived or ended.
    Store,
    /// Redis did not take the counts.
    Redis,
    /// The counters are written under a newer tenure.
    Fence,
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

/// Why a node was asked for a full report.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "reason")]
pub enum FactGap {
    /// The report builds on a state this worker does not hold.
    Base,
    /// The state after the report has another digest.
    Digest,
    /// The report names an entry this worker does not know.
    UnknownEntry,
}

impl FactGap {
    pub(crate) fn of(gap: Gap) -> Self {
        match gap {
            Gap::Base(_) => FactGap::Base,
            Gap::Digest(_) => FactGap::Digest,
            Gap::Entry(_) => FactGap::UnknownEntry,
        }
    }
}

/// Why a node's fact stream ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "reason")]
pub enum FactStreamEnd {
    /// The node did not take the call, or the connection broke.
    Transport,
    /// The node ended it.
    Ended,
    /// A frame broke the contract.
    Refused,
    /// The roster had a gap.
    RosterGap,
    /// The roster had another digest than the node declared.
    RosterDigest,
    /// No full report came within three beats of a gap in the state.
    NoFullReport,
    /// No frame came in time.
    Silent,
}

impl FactStreamEnd {
    pub(crate) fn of(end: &StreamEnd) -> Self {
        match end {
            StreamEnd::Transport(_) => FactStreamEnd::Transport,
            StreamEnd::Ended => FactStreamEnd::Ended,
            StreamEnd::Refused(_) => FactStreamEnd::Refused,
            StreamEnd::RosterGap(_) => FactStreamEnd::RosterGap,
            StreamEnd::DigestMismatch => FactStreamEnd::RosterDigest,
            StreamEnd::Behind => FactStreamEnd::NoFullReport,
            StreamEnd::Silent => FactStreamEnd::Silent,
        }
    }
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
    /// Passes that ended without their operation's lease.
    pub passes_lease_lost_total: Counter<(), 1>,
    /// Open coordinated operations at the last whole sweep, by kind.
    pub open_operations: Gauge<PassKind, { PassKind::CARDINALITY }>,
    /// The age of the oldest open coordinated operation at the last whole sweep, by kind; 0 where
    /// none is open.
    pub oldest_open_operation_age_seconds: Gauge<PassKind, { PassKind::CARDINALITY }>,
    /// Open operations that the round failed at their deadline.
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
    /// Quota rounds that wrote each tenant's counter.
    pub quota_reconciles_total: Counter<(), 1>,
    /// Quota rounds that wrote none, by why.
    pub quota_rounds_failed_total: Counter<QuotaFailure, { QuotaFailure::CARDINALITY }>,
    /// What the warm controller did.
    pub warm_actions_total: Counter<WarmAction, { WarmAction::CARDINALITY }>,
    /// Lists of warm stock that did not name all of a key's: a node did not answer, or there is
    /// more than one list names.
    pub warm_lists_truncated_total: Counter<(), 1>,
    /// Gaps in the state of a node's fact stream, by what did not fit.
    pub fact_stream_gaps_total: Counter<FactGap, { FactGap::CARDINALITY }>,
    /// Fact streams that ended, by why.
    pub fact_stream_ended_total: Counter<FactStreamEnd, { FactStreamEnd::CARDINALITY }>,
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
