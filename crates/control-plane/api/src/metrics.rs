//! The API server's metric families. The binary registers [`API_METRICS`] and
//! [`REPLICA_METRICS`] with its registry.

use agentrun_metrics::{Collection, Counter, Gauge, Histogram, LabelSet};
use agentrun_tls::CallerRole;

use crate::keyring::Role;
use crate::replicas::ReplicaSource;
use crate::requests::RequestClass;
use crate::sdk_calls::Sdk;

/// A rate-limited route group.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "group")]
pub enum GroupLabel {
    List,
    Read,
    Create,
    Delete,
    Ticket,
    Mutate,
    PausePerSandbox,
}

/// Whether a limiter refuses or only counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "mode")]
pub enum ModeLabel {
    Enforced,
    Shadow,
}

/// What a check decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "decision")]
pub enum DecisionLabel {
    Allowed,
    Limited,
}

/// The labels of a checked request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
pub struct RateLabels {
    pub group: GroupLabel,
    pub mode: ModeLabel,
    pub decision: DecisionLabel,
}

/// How owner resolution ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "step")]
pub enum ResolutionStep {
    /// The local view's hint, proved by its node.
    LocalView,
    /// The shared directory's hint, proved by its node.
    Directory,
    /// The node the tag names.
    TagNode,
    /// The anchor.
    Anchor,
    /// Refused before any lookup, or not resolved.
    Unresolved,
}

/// Why nobody can say now where a sandbox is, or its owner does not answer. None of them says that
/// the sandbox is absent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "reason")]
pub enum Doubt {
    /// The node table was never read.
    TableUnread,
    /// The node table is older than the sandbox, or than its node's present incarnation.
    TableBehind,
    /// The node its tag names is registered, and this replica's configuration does not admit its
    /// incarnation.
    NotAdmitted,
    /// The node its tag names does not answer, and it has no anchor.
    BirthNodeSilent,
    /// The node its anchor names is not in the table.
    OwnerNotInTable,
    /// The node its anchor names does not answer.
    OwnerSilent,
    /// The store did not answer its anchor.
    AnchorUnread,
    /// It moved each time a request came to where it had been.
    Moving,
}

/// The anchor that the tombstone of a kill replaced.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "found")]
pub enum Tombstone {
    /// Of a run at a node.
    Run,
    /// Of a restore that was not confirmed.
    Pending,
    /// Of an archive.
    Archive,
}

impl Tombstone {
    /// The label of the anchor `replaced`.
    pub fn over(replaced: &agentrun_internal_api::models::SandboxAnchor) -> Self {
        match replaced {
            agentrun_internal_api::models::SandboxAnchor::ActiveAnchor(active)
                if active.pending.is_some() =>
            {
                Tombstone::Pending
            }
            agentrun_internal_api::models::SandboxAnchor::ArchivedAnchor(_) => Tombstone::Archive,
            _ => Tombstone::Run,
        }
    }
}

/// What a resume did with a pending restore.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "action")]
pub enum SettleLabel {
    /// Its run exists.
    Confirm,
    /// Nothing runs and nothing can start.
    Revert,
    /// Its target is lost.
    PassOver,
    /// Its target was told to refuse it.
    Fence,
    /// It is asked about again.
    Wait,
}

impl SettleLabel {
    /// The label of `action`.
    pub fn of(action: agentrun_cp_rules::settle::SettleAction) -> Self {
        use agentrun_cp_rules::settle::SettleAction;
        match action {
            SettleAction::Confirm => SettleLabel::Confirm,
            SettleAction::Revert => SettleLabel::Revert,
            SettleAction::PassOver => SettleLabel::PassOver,
            SettleAction::Fence => SettleLabel::Fence,
            SettleAction::Wait => SettleLabel::Wait,
        }
    }
}

/// Why a restore's target counts as lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "evidence")]
pub enum LostTarget {
    /// The registry withdrew its incarnation.
    Withdrawn,
    /// Nobody hears from it.
    Silent,
}

impl LostTarget {
    /// The label of a target that was passed over on `evidence`.
    pub fn of(evidence: agentrun_cp_rules::settle::Evidence) -> Self {
        match evidence {
            agentrun_cp_rules::settle::Evidence::Withdrawn => LostTarget::Withdrawn,
            _ => LostTarget::Silent,
        }
    }
}

/// How many anchors a kill that wrote a tombstone acted on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "rounds")]
pub enum KillRounds {
    One,
    Two,
    Three,
    /// The anchor moved each time: the caller asks again.
    Spent,
}

impl KillRounds {
    /// The label of a kill done in its `round`th round.
    pub fn of(round: usize) -> Self {
        match round {
            0 | 1 => KillRounds::One,
            2 => KillRounds::Two,
            _ => KillRounds::Three,
        }
    }
}

/// Why a node's answer to a create or a take was not used.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "verdict")]
pub enum NodeAnswerLabel {
    /// It names a sandbox the node was not asked for: nothing is done to it.
    Foreign,
    /// The sandbox is the caller's and its record is of no use: it is killed.
    Unfit,
}

/// How the kill of a stray sandbox ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "end")]
pub enum StrayEndLabel {
    /// The kill ended its run.
    Ended,
    /// Its node holds no run of it any more.
    NotHeld,
    /// Its node did not end it in all the time it is asked: it runs until its TTL.
    GaveUp,
    /// Too many strays waited: nobody asked its node.
    Dropped,
}

/// Whose bound a request or an event stream met.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "scope")]
pub enum Scope {
    /// The tenant's.
    Tenant,
    /// The replica's.
    Replica,
}

/// Why a replica read the whole node registry.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "why")]
pub enum RegistryReadLabel {
    /// It held none, or one of an earlier process.
    First,
    /// Its feed is checked against the whole from time to time.
    Periodic,
    /// A page of the feed did not follow from what it held.
    Refused,
}

/// What a tag no node of the table bears came to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "answer")]
pub enum UnknownTagLabel {
    /// No registered node bears it: the anchor alone decides.
    Absent,
    /// A registry read found its node.
    Found,
    /// The ID may be younger than the table: the caller tries again.
    Behind,
}

/// The API server's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_api_")]
pub struct ApiMetrics {
    /// Connections open at the listener.
    pub connections: Gauge,
    /// Times the listener waited for a connection to end before it accepted the next one.
    pub connection_waits_total: Counter,
    /// Connections closed at once because their client address has as many as it may.
    pub connections_refused_total: Counter,
    /// Calls of platform callers whose TLS connection showed no certificate of the cell.
    pub platform_calls_without_certificate_total:
        Counter<PlatformCaller, { PlatformCaller::CARDINALITY }>,
    /// Requests refused because their tenant or the replica has as many open as it may.
    pub requests_crowded_out_total: Counter<Scope, { Scope::CARDINALITY }>,
    /// The time from a request's arrival to its answer's head, by what it does.
    #[metric(buckets = crate::requests::EDGES)]
    pub request_seconds: Histogram<18, RequestClass, { RequestClass::CARDINALITY }>,
    /// Each request a tenant rate limit checked, by group, mode and decision.
    pub rate_limit_requests_total: Counter<RateLabels, { RateLabels::CARDINALITY }>,
    /// Owner resolutions, by the step that answered.
    pub owner_resolutions_total: Counter<ResolutionStep, { ResolutionStep::CARDINALITY }>,
    /// Questions of a proxy whose answer would have been a node that had just told it that it does
    /// not hold the sandbox.
    pub not_here_disagreements_total: Counter,
    /// Requests answered that their sandbox's owner is unavailable, by why.
    pub owner_unavailable_total: Counter<Doubt, { Doubt::CARDINALITY }>,
    /// Resumes of an archived sandbox that waited for one that was under way.
    pub resumes_joined_total: Counter,
    /// What resumes did with pending restores, each time they looked at one.
    pub resume_settle_total: Counter<SettleLabel, { SettleLabel::CARDINALITY }>,
    /// Targets of a restore that a resume gave up as lost, by why.
    pub restore_targets_passed_over_total: Counter<LostTarget, { LostTarget::CARDINALITY }>,
    /// Tombstones that kills wrote over an anchor, by the anchor.
    pub kill_tombstones_total: Counter<Tombstone, { Tombstone::CARDINALITY }>,
    /// Kills of sandboxes with an anchor, by the anchors they had to act on.
    pub kill_rounds_total: Counter<KillRounds, { KillRounds::CARDINALITY }>,
    /// Nodes' answers to a create or a take that were not used, by why.
    pub node_answers_refused_total: Counter<NodeAnswerLabel, { NodeAnswerLabel::CARDINALITY }>,
    /// Stray sandboxes this replica was to kill, by how that ended.
    pub strays_total: Counter<StrayEndLabel, { StrayEndLabel::CARDINALITY }>,
    /// Quota charges left to the reconcile: too many ended creates waited, or the derived state did
    /// not take them back.
    pub quota_charges_left_total: Counter,
    /// Acquires that met a full quota counter nobody had corrected in time.
    pub quota_uncounted_total: Counter,
    /// Rows the node registry's feed answered.
    pub node_feed_rows_total: Counter,
    /// Reads of the whole node registry, by why.
    pub node_registry_reads_total: Counter<RegistryReadLabel, { RegistryReadLabel::CARDINALITY }>,
    /// Sandbox IDs whose tag no node of the table bears, by what came of them.
    pub unknown_tags_total: Counter<UnknownTagLabel, { UnknownTagLabel::CARDINALITY }>,
}

/// The process's API server families.
pub static API_METRICS: ApiMetrics = ApiMetrics::new();

/// Where a create's read of a template version was answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "source")]
pub enum TemplateReadSource {
    /// The template catalog in the replica's memory.
    Catalog,
    /// What the store answered this replica before, under the same template generation.
    Kept,
    /// The control store, whatever it answered.
    Store,
}

/// What a create through the E2B facade starts from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "from")]
pub enum FacadeStart {
    /// A startup checkpoint of the version.
    Startup,
    /// The version's disk: no startup checkpoint of it is ready.
    Unprepared,
    /// The version's disk: its ready checkpoints were built under another guest network.
    OtherNetwork,
    /// The version's disk: no live node the tenant may use restores its ready checkpoints.
    NoNode,
    /// The version's disk: the create names another size than its ready checkpoints have.
    OtherSize,
}

/// The transition that a connect waits out.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "state")]
pub enum ConnectWait {
    /// The sandbox is not ready yet.
    Creating,
    /// It is being paused.
    Pausing,
    /// It is being archived.
    Archiving,
}

/// Whether a fact stream is of use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "state")]
pub enum StreamLabel {
    /// The node has stated its whole roster on it.
    Open,
    /// It is dialled, or waits to be.
    Closed,
}

/// What became of a template generation that replicas tell each other through the shared store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "event")]
pub enum AnnouncementLabel {
    /// This replica wrote a template and told the others.
    Announced,
    /// This replica wrote a template and could not tell the others.
    Lost,
    /// Another replica told of a write this one did not know.
    Heard,
}

/// What a roster frame did.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum RosterFrameLabel {
    /// It replaced the set.
    Reset,
    /// It changed the set.
    Applied,
    /// It repeated what the set holds.
    Ignored,
    /// It did not follow: the stream ended.
    Gap,
    /// The set did not add up after it: the stream ended.
    DigestMismatch,
}

/// What an anchor said of a claim.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "answer")]
pub enum ClaimLabel {
    /// It names the node at that tenancy.
    Vouched,
    /// It says nothing of the run.
    Refused,
    /// The sandbox has left the run.
    Obsolete,
    /// It names another node at that tenancy: a defect.
    Conflict,
}

/// How a call to end an obsolete run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum ObsoleteEnd {
    /// The node ended it.
    Discarded,
    /// It was over.
    AlreadyEnded,
    /// The node holds another run, or its handoff ends this one.
    Stale,
    /// The node did not answer, or could not do it. Its roster is read again.
    Failed,
}

/// What became of the word to a node that a snapshot it sealed is deleted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "result")]
pub enum SnapshotRelease {
    /// The node let go of it.
    Released,
    /// The node refused.
    Refused,
    /// The node did not answer: it keeps the files until its disk guard evicts them.
    Unreached,
    /// This replica knows no node of the name.
    UnknownNode,
    /// Too many were under way: it was not sent.
    Dropped,
}

const LIST_EDGES: [f64; 7] = [1.0, 4.0, 16.0, 64.0, 256.0, 1024.0, 4096.0];

/// What a replica serves from: its copies of the store's records.
#[derive(Collection)]
#[metrics(prefix = "agentrun_")]
pub struct ReplicaMetrics {
    /// How long ago the store last vouched for the tenant policy snapshot this replica serves
    /// from.
    pub policy_snapshot_age_seconds: Gauge,
    /// Registrations refused for the addresses they state.
    pub node_registrations_refused_total:
        Counter<RegistrationLabel, { RegistrationLabel::CARDINALITY }>,
    /// How long ago the newest read of the whole node registry was sent.
    pub node_table_age_seconds: Gauge,
    /// Registered nodes whose incarnation this replica's configuration does not admit: it calls
    /// none of them.
    pub nodes_unadmitted: Gauge,
    /// Sandboxes this replica's view of the directory holds.
    pub directory_entries: Gauge,
    /// Node incarnations those sandboxes name.
    pub directory_owners: Gauge,
    /// The replica's fact streams, by whether the node has stated its roster on them.
    pub fact_streams: Gauge<StreamLabel, { StreamLabel::CARDINALITY }>,
    /// Nodes the replica follows: admitted, registered, and with an address for their facts.
    pub api_nodes_admitted: Gauge,
    /// Those of them that stated their roster since the replica started.
    pub api_nodes_reported: Gauge,
    /// Roster frames, by what they did.
    pub roster_frames_total: Counter<RosterFrameLabel, { RosterFrameLabel::CARDINALITY }>,
    /// Sandboxes a node reported that another node created and nothing moved: none is published.
    pub directory_foreign_tag_total: Counter,
    /// Restored sandboxes a roster claimed, by what their anchors said.
    pub roster_claims_total: Counter<ClaimLabel, { ClaimLabel::CARDINALITY }>,
    /// Runs that their sandboxes have left and a node was told to end.
    pub obsolete_runs_total: Counter<ObsoleteEnd, { ObsoleteEnd::CARDINALITY }>,
    /// Such runs that wait for their nodes, and those under way.
    pub obsolete_runs: Gauge,
    /// Deleted snapshots whose node was to drop their files, by what became of it.
    pub snapshot_releases_total: Counter<SnapshotRelease, { SnapshotRelease::CARDINALITY }>,
    /// Nodes a page of a list asked.
    #[metric(buckets = LIST_EDGES)]
    pub list_nodes_asked: Histogram<7>,
    /// Nodes a list did not reach.
    pub list_nodes_unreached_total: Counter,
    /// Lists that did not read the archived sandboxes.
    pub list_anchors_unread_total: Counter,
    /// Records a list left out because they do not read.
    pub list_records_dropped_total: Counter,
    /// What a create that names nothing means here: the same number on every replica of a cell.
    pub create_defaults_fingerprint: Gauge,
    /// Configured tenants whose policy the store has neither taken nor refused yet.
    pub policies_unpushed: Gauge,
    /// Configured tenants whose file states an older credential epoch than the store holds: their
    /// tokens are refused here until the file is brought up to date.
    pub policies_stale: Gauge,
    /// Template versions read for a create, by where the read was answered.
    pub template_reads_total: Counter<TemplateReadSource, { TemplateReadSource::CARDINALITY }>,
    /// Event streams of operations the replica holds open.
    pub operation_streams: Gauge,
    /// Event streams refused because their tenant or the replica holds too many.
    pub operation_streams_refused_total: Counter<Scope, { Scope::CARDINALITY }>,
    /// Template generations told to the other replicas, or heard from them.
    pub template_announcements_total:
        Counter<AnnouncementLabel, { AnnouncementLabel::CARDINALITY }>,
    /// The registered names the replica's template catalog holds.
    pub template_catalog_names: Gauge,
    /// The bytes of those names as the store encodes them.
    pub template_catalog_bytes: Gauge,
    /// The API server replicas a tenant's budgets are divided by, as the configuration states them
    /// and as the replicas counted each other.
    #[metric(name = "agentrun_api_replicas")]
    pub replicas: Gauge<ReplicaSource, { ReplicaSource::CARDINALITY }>,
    /// The names with a startup checkpoint that some node class of the cell restores none of.
    pub templates_uncovered: Gauge,
    /// Creates through the E2B facade, by what they start from.
    pub e2b_starts_total: Counter<FacadeStart, { FacadeStart::CARDINALITY }>,
    /// Requests through the E2B facade refused for a field the qualified SDK release does not send.
    pub e2b_unknown_fields_total: Counter,
    /// Requests through the E2B facade, by the SDK that their user agent names.
    pub e2b_sdk_requests_total: Counter<Sdk, { Sdk::CARDINALITY }>,
    /// Connects that waited for a sandbox in a transition, by the transition.
    pub e2b_connect_waits_total: Counter<ConnectWait, { ConnectWait::CARDINALITY }>,
    /// Sandboxes that a create through the E2B facade made and whose client left before its answer: each is
    /// ended.
    pub e2b_unanswered_total: Counter,
}

/// The process's families of what it serves from.
pub static REPLICA_METRICS: ReplicaMetrics = ReplicaMetrics::new();

impl std::fmt::Debug for ReplicaMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReplicaMetrics").finish_non_exhaustive()
    }
}

/// Why a node's registration was refused for the addresses it states.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "why")]
pub enum RegistrationLabel {
    /// An address is no scheme, host and port.
    Malformed,
    /// No node of this cell is at such an address, or its scheme is cleartext.
    Address,
}

/// A platform caller of the internal routes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "role")]
pub enum PlatformCaller {
    /// A node.
    Node,
    /// The public ingress.
    DataPlane,
    /// The warm controller.
    WarmController,
    /// Migrations, evacuations and replica recoveries.
    Migrator,
    /// An operator.
    Operator,
    /// The metrics scraper.
    MetricsScraper,
}

impl PlatformCaller {
    /// The role as the transport's rule knows it.
    pub fn role(self) -> CallerRole {
        match self {
            PlatformCaller::Node => CallerRole::NodeIdentity,
            PlatformCaller::DataPlane => CallerRole::DataPlane,
            PlatformCaller::WarmController => CallerRole::WarmController,
            PlatformCaller::Migrator => CallerRole::Migrator,
            PlatformCaller::Operator => CallerRole::Operator,
            PlatformCaller::MetricsScraper => CallerRole::MetricsScraper,
        }
    }
}

impl From<Role> for PlatformCaller {
    fn from(role: Role) -> Self {
        match role {
            Role::Operator => PlatformCaller::Operator,
            Role::Migrator => PlatformCaller::Migrator,
            Role::WarmController => PlatformCaller::WarmController,
            Role::DataPlane => PlatformCaller::DataPlane,
            Role::MetricsScraper => PlatformCaller::MetricsScraper,
        }
    }
}

/// The API server's closed set of edge events.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "event")]
pub enum ApiEvent {
    /// A request carried an ID that is not a UUID.
    InvalidRequestId,
    /// A reload was refused whole.
    ReloadRefused,
    /// The replica booted from its boot snapshot.
    BootFromSnapshot,
    /// The store refused a configured tenant's policy, which a retry cannot change.
    PolicyRefused,
    /// A background task ended, and was started again or ended the process.
    TaskEnded,
    /// The store or a node refused the credential of this server.
    PeerCredentialRefused,
}

impl agentrun_telemetry::EdgeEvent for ApiEvent {
    const INVALID_REQUEST_ID: Self = ApiEvent::InvalidRequestId;
}

/// `agentrun_events_total{event}` of the API server.
pub static API_EVENTS: agentrun_telemetry::EventSeries<ApiEvent, { ApiEvent::CARDINALITY }> =
    agentrun_telemetry::EventSeries::new(agentrun_telemetry::EVENTS_TOTAL);

/// The request series of the API server's listener.
pub static API_REQUESTS: agentrun_telemetry::RequestSeries =
    agentrun_telemetry::RequestSeries::new();

impl std::fmt::Debug for ApiMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ApiMetrics").finish_non_exhaustive()
    }
}
