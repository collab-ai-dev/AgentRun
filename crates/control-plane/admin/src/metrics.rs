//! The admin worker's metric families. The binary registers [`METRICS`] with its registry.

use agentrun_fact_wire::Gap;
use agentrun_fact_wire::follow::StreamEnd;
use agentrun_internal_api::models::warm_failure::Reason;
use agentrun_metrics::{Collection, Counter, Gauge, Histogram, LabelSet};

use crate::warm::gauges::{ProfileGauge, WarmSeries};

/// A loop of the worker.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "loop")]
pub enum Loop {
    Tenure,
    Reconcile,
    /// Contacts and deadlines.
    Contacts,
    Master,
    /// Replicas, handoffs and evacuations.
    Moves,
    Warm,
}

/// A step of the tenure holder's rounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "step")]
pub enum Step {
    Contacts,
    Deadlines,
    Reap,
    Settle,
    Targets,
    Quota,
    Prune,
    /// Durable disk versions past their end time.
    Expire,
    Retired,
    Notices,
    Replicas,
    Handoffs,
    Evacuations,
}

/// Why a replica was not restored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "reason")]
pub enum ReplicaRefusal {
    /// No node that can run it has room.
    Capacity,
    /// Its replica cannot be read.
    Artifact,
    /// Its tenant may not start one now.
    Tenant,
    /// Its anchor says something else by now.
    Conflict,
    /// No API server answered.
    Unanswered,
    Other,
}

const SECONDS: [f64; 12] = [
    0.005, 0.02, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 15.0, 30.0,
];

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
    /// It answered on its stream.
    Answered,
    /// It did not on a stream that is held; or its addresses did not answer twice, and no API
    /// server heard it.
    Unreachable,
    /// It has no stream, and something answers at its addresses.
    DialAnswered,
    /// It has no stream, and nothing answers at its addresses: it is dialled again.
    DialSilent,
    /// As before for the second time, and an API server heard it.
    HeardElsewhere,
    /// As before for the second time, and too few API servers said whether they heard it.
    NotAsked,
    /// It has no stream and could not be dialled.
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
    /// The round's time ran out.
    Time,
}

/// How a second reading of the secret files ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "result")]
pub enum Reload {
    /// The worker uses what they hold now.
    Taken,
    /// One is refused, and the worker uses what it had.
    Refused,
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
    Trim,
}

/// Why the warm controller's create made nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "reason")]
pub enum WarmCreateFailure {
    SnapshotNotReady,
    SnapshotNotRestorable,
    QuotaExhausted,
    CapacityUnavailable,
    TemplateUnavailable,
    NotReady,
    CreateFailed,
}

impl WarmCreateFailure {
    pub(crate) fn of(reason: Reason) -> Self {
        match reason {
            Reason::SnapshotNotReady => WarmCreateFailure::SnapshotNotReady,
            Reason::SnapshotNotRestorable => WarmCreateFailure::SnapshotNotRestorable,
            Reason::QuotaExhausted => WarmCreateFailure::QuotaExhausted,
            Reason::CapacityUnavailable => WarmCreateFailure::CapacityUnavailable,
            Reason::TemplateUnavailable => WarmCreateFailure::TemplateUnavailable,
            Reason::NotReady => WarmCreateFailure::NotReady,
            Reason::CreateFailed => WarmCreateFailure::CreateFailed,
        }
    }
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

/// How a toolkit's build was settled.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum BuildOutcome {
    Ready,
    Failed,
}

/// From a small archive to a build at its deadline.
const BUILD_SECONDS: [f64; 12] = [
    0.5, 1.0, 2.5, 5.0, 10.0, 20.0, 40.0, 80.0, 160.0, 320.0, 640.0, 1_280.0,
];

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
    /// How long each loop's round took.
    #[metric(buckets = SECONDS)]
    pub round_seconds: Histogram<12, Loop, { Loop::CARDINALITY }>,
    /// How long each step of the tenure holder's rounds took.
    #[metric(buckets = SECONDS)]
    pub step_seconds: Histogram<12, Step, { Step::CARDINALITY }>,
    /// Steps that ended with their time and not with their work; the next round goes on there.
    pub steps_cut_total: Counter<Step, { Step::CARDINALITY }>,
    /// Steps that failed.
    pub steps_failed_total: Counter<Step, { Step::CARDINALITY }>,
    /// When each step last did all of its work, in Unix seconds; 0 where it never did.
    pub step_last_success_timestamp_seconds: Gauge<Step, { Step::CARDINALITY }>,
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
    /// Toolkit builds, from the call that asked for one to its settlement, by outcome.
    #[metric(buckets = BUILD_SECONDS)]
    pub toolkit_build_seconds: Histogram<12, BuildOutcome, { BuildOutcome::CARDINALITY }>,
    /// Expired tombstones the lost-node reap wrote.
    pub tombstones_total: Counter<(), 1>,
    /// Durable disk versions ended at their end time.
    pub disk_versions_expired_total: Counter<(), 1>,
    /// Durable disk versions past their end time that could not be ended.
    pub disk_version_expiry_failures_total: Counter<(), 1>,
    /// How long past its due time the version is at which the last pass over them stopped; 0
    /// once a pass has come to the end.
    pub disk_version_expiry_behind_seconds: Gauge<(), 1>,
    /// Rounds the reap stopped judging because too many probes failed.
    pub reap_halts_total: Counter<(), 1>,
    /// Probes, by outcome.
    pub probes_total: Counter<ProbeOutcome, { ProbeOutcome::CARDINALITY }>,
    /// Pending anchors confirmed, reverted or fenced by the settler.
    pub settled_total: Counter<(), 1>,
    /// Sandboxes that ended with a host an operator retired.
    pub host_lost_total: Counter<(), 1>,
    /// Retired incarnations at which an anchor may still be active; 0 on a worker without the
    /// tenure.
    pub retired_unsettled: Gauge<(), 1>,
    /// Node notices answered.
    pub notices_total: Counter<(), 1>,
    /// Notices still owed to nodes, at the last whole look; 0 on a worker without the tenure.
    pub open_notices: Gauge<(), 1>,
    /// The age of the oldest of them.
    pub oldest_notice_age_seconds: Gauge<(), 1>,
    /// Restores that no node confirmed yet, at the last whole look.
    pub pending_restores: Gauge<(), 1>,
    /// Those of them that are past their lease: what became of them is in doubt.
    pub restores_in_doubt: Gauge<(), 1>,
    /// Replica restores that an API server took.
    pub recoveries_total: Counter<(), 1>,
    /// Replica restores that none took, by why.
    pub recoveries_refused_total: Counter<ReplicaRefusal, { ReplicaRefusal::CARDINALITY }>,
    /// Sandboxes of lost nodes that wait for a restore from their replica, as far as they were
    /// read.
    pub replicas_waiting: Gauge<(), 1>,
    /// Handoffs advanced.
    pub advances_total: Counter<(), 1>,
    /// Migrations an evacuation started.
    pub evacuation_starts_total: Counter<(), 1>,
    /// Template target pushes a node accepted.
    pub target_pushes_total: Counter<(), 1>,
    /// Admitted nodes that did not take the current template targets.
    pub nodes_without_targets: Gauge<(), 1>,
    /// Versions that starts restore and that no node is told of, for want of room in the set.
    pub templates_not_pushed: Gauge<(), 1>,
    /// Admitted nodes whose fact stream does not speak.
    pub nodes_without_stream: Gauge<(), 1>,
    /// Admitted nodes whose control token the token file does not hold.
    pub nodes_without_token: Gauge<(), 1>,
    /// Admitted nodes whose kernel says its CPU is open to Meltdown.
    pub nodes_open_to_meltdown: Gauge<(), 1>,
    /// Quota rounds that wrote each tenant's counter.
    pub quota_reconciles_total: Counter<(), 1>,
    /// Quota rounds that wrote none, by why.
    pub quota_rounds_failed_total: Counter<QuotaFailure, { QuotaFailure::CARDINALITY }>,
    /// What the warm controller did.
    pub warm_actions_total: Counter<WarmAction, { WarmAction::CARDINALITY }>,
    /// Creates of the warm controller that made nothing, by why.
    pub warm_create_failures_total: Counter<WarmCreateFailure, { WarmCreateFailure::CARDINALITY }>,
    /// The sandboxes each warm profile asks for.
    pub warm_target: ProfileGauge<false>,
    /// The stock that serves each warm profile, ready or being built; no series where that is not
    /// known.
    pub warm_stock: ProfileGauge<true>,
    /// The time until the warm controller tries a create of a profile again after one failed; 0
    /// where none did.
    pub warm_backoff_seconds: ProfileGauge<false>,
    /// Lists of warm stock that did not name all of a key's: a node did not answer, or there is
    /// more than one list names.
    pub warm_lists_truncated_total: Counter<(), 1>,
    /// Whether the warm controller does nothing because it hears no node, or too few.
    pub warm_blind: Gauge<(), 1>,
    /// Gaps in the state of a node's fact stream, by what did not fit.
    pub fact_stream_gaps_total: Counter<FactGap, { FactGap::CARDINALITY }>,
    /// Fact streams that ended, by why.
    pub fact_stream_ended_total: Counter<FactStreamEnd, { FactStreamEnd::CARDINALITY }>,
    /// The secret files read again.
    pub secret_reloads_total: Counter<Reload, { Reload::CARDINALITY }>,
    /// Calls that failed, by target.
    pub call_failures_total: Counter<Target, { Target::CARDINALITY }>,
}

impl AdminMetrics {
    /// Sets what only the tenure's holder states about the cell to zero, and ends the series of the
    /// warm profiles: the tenure ended, and a sum over the replicas counts the holder alone.
    pub fn forget_cell(&self) {
        self.show_warm(WarmSeries::default());
        for gauge in [
            &self.retired_unsettled,
            &self.open_notices,
            &self.oldest_notice_age_seconds,
            &self.pending_restores,
            &self.restores_in_doubt,
            &self.replicas_waiting,
            &self.nodes_without_targets,
            &self.templates_not_pushed,
            &self.nodes_without_stream,
            &self.nodes_without_token,
            &self.nodes_open_to_meltdown,
        ] {
            gauge.set(0);
        }
    }

    /// The warm profiles are these now, with these series.
    pub(crate) fn show_warm(&self, series: WarmSeries) {
        self.warm_stock.replace(series.stock);
        self.warm_target.replace(series.target);
        self.warm_backoff_seconds.replace(series.backoff);
    }
}

impl std::fmt::Debug for AdminMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AdminMetrics")
    }
}

/// The process's admin worker families.
pub static METRICS: AdminMetrics = AdminMetrics::new();
