//! The public ingress's metric families. The binary registers [`METRICS`] with its registry.

use agentrun_error::DataPlaneCode;
use agentrun_metrics::{Collection, Counter, Gauge, LabelSet, Registry};
use agentrun_telemetry::{EVENTS_TOTAL, EdgeEvent, EventSeries, LOG_EVENTS_DROPPED, RequestSeries};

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
    /// The owner's answer did not start within the handshake timeout.
    TimedOut,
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

/// The public ingress's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_ingress_")]
pub struct IngressMetrics {
    /// Requests the ingress answered itself, by data-plane code.
    pub refusals_total: Counter<AnswerCode, { AnswerCode::CARDINALITY }>,
    /// Sends to owners, by how they ended.
    pub forwards_total: Counter<ForwardOutcome, { ForwardOutcome::CARDINALITY }>,
    /// Owner candidates, by where they were found.
    pub lookups_total: Counter<LookupSource, { LookupSource::CARDINALITY }>,
    /// Relays holding a connection permit.
    pub relays: Gauge,
    /// Bridged upgrades.
    pub tunnels: Gauge,
    /// Nodes in the node table.
    pub node_table_nodes: Gauge,
    /// Node table refreshes that failed.
    pub node_table_refresh_failures_total: Counter,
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
/// request series of its listener, and the count of dropped log events every process exports.
pub fn register_metrics(registry: &Registry) {
    registry.register_collection(&METRICS);
    registry.register(&EVENTS);
    registry.register_collection(&REQUESTS);
    registry.register(&LOG_EVENTS_DROPPED);
}
