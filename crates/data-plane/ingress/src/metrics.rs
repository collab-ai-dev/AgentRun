//! The public ingress's metric families. The binary registers [`METRICS`] with its registry.

use agentrun_error::DataPlaneCode;
use agentrun_metrics::{Collection, Counter, Gauge, LabelSet, Registry, ShardedCounter};
use agentrun_telemetry::{EVENTS_TOTAL, EdgeEvent, EventSeries, LOG_EVENTS_DROPPED, RequestSeries};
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
            DataPlaneCode::Gone => AnswerCode::Gone,
            DataPlaneCode::ConnectionLimit => AnswerCode::ConnectionLimit,
            DataPlaneCode::Restoring => AnswerCode::Restoring,
            DataPlaneCode::OwnerUnavailable => AnswerCode::OwnerUnavailable,
            DataPlaneCode::RouteClosed => AnswerCode::RouteClosed,
            DataPlaneCode::OutcomeUnknown => AnswerCode::OutcomeUnknown,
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
    /// Reloads, asked for or of a changed secret or certificate, by how they ended.
    pub reloads_total: Counter<ReloadResult, { ReloadResult::CARDINALITY }>,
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
