//! The public ingress's metric families. The binary registers [`METRICS`] with its registry.

use std::time::Instant;

use agentrun_error::DataPlaneCode;
use agentrun_metrics::{
    Collection, Counter, Gauge, LabelSet, Registry, ShardedCounter, ShardedHistogram,
};
use agentrun_telemetry::{EVENTS_TOTAL, EdgeEvent, EventSeries, LOG_EVENTS_DROPPED, RequestSeries};
use agentrun_ticket::{Passed, TicketError};
use agentrun_tls::SharedEnd;

use crate::admission::AdmissionBound;

/// A data-plane code the ingress answered itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "code")]
pub enum AnswerCode {
    InvalidIngressRequest,
    InvalidCapability,
    CapabilityExpired,
    UnsupportedCapabilityVersion,
    CapabilityScopeDenied,
    SdkPortNeedsSdkOrigin,
    NotFound,
    ExplicitResumeRequired,
    OwnerUnresolved,
    Unsupported,
    GuestRefused,
    Gone,
    ConnectionLimit,
    Restoring,
    OwnerUnavailable,
    RouteClosed,
    OutcomeUnknown,
}

impl From<DataPlaneCode> for AnswerCode {
    fn from(code: DataPlaneCode) -> Self {
        match code {
            DataPlaneCode::InvalidIngressRequest => AnswerCode::InvalidIngressRequest,
            DataPlaneCode::InvalidCapability => AnswerCode::InvalidCapability,
            DataPlaneCode::CapabilityExpired => AnswerCode::CapabilityExpired,
            DataPlaneCode::UnsupportedCapabilityVersion => AnswerCode::UnsupportedCapabilityVersion,
            DataPlaneCode::CapabilityScopeDenied => AnswerCode::CapabilityScopeDenied,
            DataPlaneCode::SdkPortNeedsSdkOrigin => AnswerCode::SdkPortNeedsSdkOrigin,
            DataPlaneCode::NotFound => AnswerCode::NotFound,
            DataPlaneCode::ExplicitResumeRequired => AnswerCode::ExplicitResumeRequired,
            DataPlaneCode::OwnerUnresolved => AnswerCode::OwnerUnresolved,
            DataPlaneCode::Unsupported => AnswerCode::Unsupported,
            DataPlaneCode::GuestRefused => AnswerCode::GuestRefused,
            DataPlaneCode::Gone => AnswerCode::Gone,
            DataPlaneCode::ConnectionLimit => AnswerCode::ConnectionLimit,
            DataPlaneCode::Restoring => AnswerCode::Restoring,
            DataPlaneCode::OwnerUnavailable => AnswerCode::OwnerUnavailable,
            DataPlaneCode::RouteClosed => AnswerCode::RouteClosed,
            DataPlaneCode::OutcomeUnknown => AnswerCode::OutcomeUnknown,
        }
    }
}

/// How a call to the SDK origin ended here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum SdkOutcome {
    /// An owner answered it: what became of it there, its node counts.
    PassedOn,
    /// Its ticket was missing, wrong or over.
    RefusedTicket,
    /// It is no call that the origin takes, or its sandbox does not take it as it is.
    RefusedCall,
    /// Its sandbox is gone, or nobody knows of an owner now.
    NoOwner,
    /// The owner did not answer, or not in time.
    LateOwner,
    /// A bound on places is reached.
    Full,
}

impl From<AnswerCode> for SdkOutcome {
    fn from(code: AnswerCode) -> Self {
        match code {
            AnswerCode::InvalidCapability
            | AnswerCode::CapabilityExpired
            | AnswerCode::UnsupportedCapabilityVersion => SdkOutcome::RefusedTicket,
            AnswerCode::InvalidIngressRequest
            | AnswerCode::CapabilityScopeDenied
            | AnswerCode::SdkPortNeedsSdkOrigin
            | AnswerCode::ExplicitResumeRequired
            | AnswerCode::Unsupported
            | AnswerCode::GuestRefused => SdkOutcome::RefusedCall,
            AnswerCode::NotFound
            | AnswerCode::Gone
            | AnswerCode::OwnerUnresolved
            | AnswerCode::Restoring => SdkOutcome::NoOwner,
            AnswerCode::OwnerUnavailable | AnswerCode::RouteClosed | AnswerCode::OutcomeUnknown => {
                SdkOutcome::LateOwner
            }
            AnswerCode::ConnectionLimit => SdkOutcome::Full,
        }
    }
}

/// How one send to an owner ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum ForwardOutcome {
    /// The owner answered; the answer went to the client.
    Answered,
    /// The owner switched protocols; the streams are bridged.
    Upgraded,
    /// The owner answered a marked `not_here`.
    NotHere,
    /// No connection to the owner opened.
    Unreachable,
    /// The request went and no answer came.
    Failed,
    /// The owner's answer did not start in time.
    TimedOut,
    /// A known owner that lately did not answer was left aside for what an API server said.
    Skipped,
}

/// How one call to the API servers ended, whatever the number of servers it asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum ApiOutcome {
    /// A server answered.
    Ok,
    /// A server refused the sandbox.
    Final,
    /// No server answered, and one refused the ingress's token.
    Credential,
    /// No server answered.
    Unanswered,
}

/// A part of the time to a request's answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "phase")]
pub enum RequestPhase {
    /// The ticket's check.
    Verify,
    /// The choice of one owner candidate, a question to an API server included.
    Lookup,
    /// From one send until it had a connection, or was given up without.
    Connect,
    /// From there to the answer's head, or the end of the wait for it: the request's body, the
    /// owner and the guest.
    Head,
}

/// The upper bounds of the phases' buckets, in seconds.
pub const PHASE_EDGES: [f64; 11] = [
    0.0001, 0.0005, 0.001, 0.005, 0.01, 0.05, 0.1, 0.5, 1.0, 5.0, 30.0,
];

/// How the check of a request's ticket ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "result")]
pub enum TicketCheck {
    /// The table had the ticket: no signature was checked.
    Remembered,
    /// The ticket passed the whole check.
    Full,
    /// The ticket was refused.
    Refused,
}

impl From<&Result<Passed, TicketError>> for TicketCheck {
    fn from(checked: &Result<Passed, TicketError>) -> Self {
        match checked {
            Ok(passed) if passed.remembered => TicketCheck::Remembered,
            Ok(_) => TicketCheck::Full,
            Err(_) => TicketCheck::Refused,
        }
    }
}

/// Who ended a relay after the answer's head and before its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "side")]
pub enum CutSide {
    /// The owner, or the connection to it.
    Owner,
    /// The client left.
    Client,
    /// The ingress: a drain's end, or a connection silent for its bound.
    Stop,
}

/// How a reload of the configuration and its secrets ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "result")]
pub enum ReloadResult {
    /// What was read is in use.
    Ok,
    /// Something was refused, and everything stayed as it was.
    Refused,
}

/// The open descriptors of the process, or how many it may have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "kind")]
pub enum DescriptorKind {
    /// Open, counted every 15 s.
    Open,
    /// The process's limit.
    Limit,
}

/// Where an owner was found.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "source")]
pub enum LookupSource {
    /// The route cache.
    Cache,
    /// The node the sandbox ID's tag names.
    Tag,
    /// An API server.
    Api,
}

/// Copies of a counter that every lookup adds to; one cell would be the only cache line all
/// threads of a lookup write.
const SHARDS: usize = 8;

/// The public ingress's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_ingress_")]
pub struct IngressMetrics {
    /// Requests the ingress answered itself, by data-plane code.
    pub refusals_total: Counter<AnswerCode, { AnswerCode::CARDINALITY }>,
    /// Requests to the SDK origin, by how they ended here.
    pub sdk_calls_total: ShardedCounter<SHARDS, SdkOutcome, { SdkOutcome::CARDINALITY }>,
    /// Reloads, asked for or of a changed secret or certificate, by how they ended.
    pub reloads_total: Counter<ReloadResult, { ReloadResult::CARDINALITY }>,
    /// The parts of a request's time to the answer's head; the last three once for each send.
    #[metric(buckets = PHASE_EDGES)]
    pub phase_duration_seconds:
        ShardedHistogram<SHARDS, 11, RequestPhase, { RequestPhase::CARDINALITY }>,
    /// Ticket checks, by how they ended.
    pub ticket_checks_total: ShardedCounter<SHARDS, TicketCheck, { TicketCheck::CARDINALITY }>,
    /// Relays ended between the answer's head and its end, and tunnels the ingress ended, by who
    /// did.
    pub relays_cut_total: Counter<CutSide, { CutSide::CARDINALITY }>,
    /// Requests that could go to no other owner because their body had gone to one.
    pub body_resend_refused_total: Counter,
    /// Sends to owners, by how they ended.
    pub forwards_total: Counter<ForwardOutcome, { ForwardOutcome::CARDINALITY }>,
    /// Owner candidates, by where they were found.
    pub lookups_total: ShardedCounter<SHARDS, LookupSource, { LookupSource::CARDINALITY }>,
    /// Requests, answers and bridged upgrades that the end of their shared connection to a TLS
    /// owner cut, by the reason it was told.
    pub streams_cut_total: Counter<SharedEnd, { SharedEnd::CARDINALITY }>,
    /// Streams of shared connections ended because their clients took nothing for long, and those
    /// of too many others with them.
    pub stalled_streams_total: Counter,
    /// Client connections ended because no byte moved for the bound while an exchange was open.
    pub silent_connections_total: Counter,
    /// Relays holding a connection permit.
    pub relays: Gauge,
    /// Connection permits of the replica.
    pub relay_limit: Gauge,
    /// Relays refused at a bound, by the bound.
    pub admission_refusals_total: Counter<AdmissionBound, { AdmissionBound::CARDINALITY }>,
    /// Connections of clients, idle ones included.
    pub client_connections: Gauge,
    /// Times the listener waited for a client's connection to end before it accepted the next.
    pub accept_waits_total: Counter,
    /// Connections ended because their client's address had too many that showed no ticket.
    pub crowded_connections_total: Counter,
    /// Connections closed as soon as they were accepted because no descriptor was left.
    pub shed_connections_total: Counter,
    /// Open descriptors of the process, and its limit.
    pub descriptors: Gauge<DescriptorKind, { DescriptorKind::CARDINALITY }>,
    /// Bridged upgrades.
    pub tunnels: Gauge,
    /// Nodes that lately opened no connection or gave no answer.
    pub peers_unreachable: Gauge,
    /// Nodes in the node table.
    pub node_table_nodes: Gauge,
    /// Node table refreshes that failed.
    pub node_table_refresh_failures_total: Counter,
    /// When the node table was last read, in Unix seconds: its age is the time since.
    pub node_table_refreshed_timestamp_seconds: Gauge,
    /// Answers without a node while the held table names some.
    pub node_table_empty_total: Counter,
    /// Routes dropped because their node left the node table.
    pub routes_dropped_total: Counter,
    /// Tunnels ended because their node was withdrawn from the cell.
    pub withdrawn_tunnels_total: Counter,
    /// Calls to the API servers, by how they ended.
    pub api_calls_total: Counter<ApiOutcome, { ApiOutcome::CARDINALITY }>,
}

impl std::fmt::Debug for IngressMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IngressMetrics")
            .field("relays", &self.relays.value())
            .field("tunnels", &self.tunnels.value())
            .finish_non_exhaustive()
    }
}

impl IngressMetrics {
    /// Counts what `phase` took since `began`, and answers when it ended.
    pub(crate) fn observe(&self, phase: RequestPhase, began: Instant) -> Instant {
        let now = Instant::now();
        let took = now.saturating_duration_since(began);
        self.phase_duration_seconds
            .with(phase)
            .observe_duration(took);
        now
    }
}

/// The process's ingress families.
pub static METRICS: IngressMetrics = IngressMetrics::new();

/// The public listener's closed set of edge events.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "event")]
pub enum IngressEvent {
    /// A request carried an ID that is not a UUID.
    InvalidRequestId,
    /// A trusted proxy sent no `X-Forwarded-For`, more than one, or one with a hop that is no
    /// address: the client's address is the best guess.
    AmbiguousForwardedFor,
}

impl EdgeEvent for IngressEvent {
    const INVALID_REQUEST_ID: Self = IngressEvent::InvalidRequestId;
}

/// `agentrun_events_total{event}` of the public ingress.
pub static EVENTS: EventSeries<IngressEvent, { IngressEvent::CARDINALITY }> =
    EventSeries::new(EVENTS_TOTAL);

/// The request series of the public listener: every request it answers, by the status of the
/// answer (an owner's relayed one included), timed to the answer's head.
pub static REQUESTS: RequestSeries = RequestSeries::new();

/// Registers every family of the process in `registry`: the ingress's own, the event and
/// request series of its listener, the count of dropped log events every process exports, and the
/// certificate's.
pub fn register_metrics(registry: &Registry) {
    registry.register_collection(&METRICS);
    registry.register(&EVENTS);
    registry.register_collection(&REQUESTS);
    registry.register(&LOG_EVENTS_DROPPED);
    agentrun_tls::register_metrics(registry);
}

/// Counts a stream to a TLS owner that ended with `error`, if the end of its connection cut it.
pub(crate) fn count_cut(error: &(dyn std::error::Error + 'static)) {
    if let Some(reason) = SharedEnd::of(error) {
        METRICS.streams_cut_total.with(reason).inc();
        tracing::debug!(?reason, "the end of a shared connection cut a stream");
    }
}
