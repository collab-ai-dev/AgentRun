//! The gateway's families. The binary registers them in its registry.

use agentrun_metrics::{Collection, Counter, Gauge, Histogram, LabelSet, Registry};
use agentrun_telemetry::{
    EVENTS_TOTAL, EdgeEvent, EventSeries, LOG_EVENTS_DROPPED, RequestLayer, RequestSeries,
};

use crate::refusal::Refusal;
use crate::session::RelayEnd;

/// The direction of relayed bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "direction")]
pub enum Direction {
    /// From the browser to the guest.
    ToGuest,
    /// From the guest to the browser.
    ToBrowser,
}

/// The gateway's events.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "event")]
pub enum GatewayEvent {
    /// An inbound request ID was not a UUID and was replaced.
    InvalidRequestId,
}

impl EdgeEvent for GatewayEvent {
    const INVALID_REQUEST_ID: Self = GatewayEvent::InvalidRequestId;
}

/// How a reload ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "result")]
pub enum ReloadResult {
    /// The values read are in use.
    Ok,
    /// The gateway serves on as it was.
    Refused,
}

/// A step of a session's negotiation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "step")]
pub enum Step {
    /// From the upgrade to the browser's first frame.
    FirstFrame,
    /// The owner's answer, with the wake of a paused sandbox.
    Owner,
    /// The guest's answer to the X.224 request.
    X224,
    /// The guest's TLS handshake.
    Tls,
    /// The whole of it.
    Total,
}

/// The upper bounds of the steps' buckets, in seconds.
pub const STEP_EDGES: [f64; 11] = [0.005, 0.02, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 20.0, 60.0];

/// The upper bounds of the buckets of a session's length, in seconds.
pub const SESSION_EDGES: [f64; 6] = [10.0, 60.0, 600.0, 3_600.0, 14_400.0, 86_400.0];

/// The gateway's own families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_desktop_gateway_")]
pub struct GatewayMetrics {
    /// Sessions whose tickets the owner accepted, not yet ended.
    pub sessions: Gauge,
    /// The most there may be.
    pub sessions_limit: Gauge,
    /// Sockets that negotiate.
    pub negotiations: Gauge,
    /// What the steps of a negotiation that came so far took.
    #[metric(buckets = STEP_EDGES)]
    pub negotiation_seconds: Histogram<11, Step, { Step::CARDINALITY }>,
    /// Reloads of the owner endpoints and the owners' CA.
    pub reloads_total: Counter<ReloadResult, { ReloadResult::CARDINALITY }>,
    /// How long sessions lasted.
    #[metric(buckets = SESSION_EDGES)]
    pub session_seconds: Histogram<6>,
    /// Sessions refused before their relay, by reason.
    pub refusals_total: Counter<Refusal, { Refusal::CARDINALITY }>,
    /// Relays ended, by cause.
    pub relay_ends_total: Counter<RelayEnd, { RelayEnd::CARDINALITY }>,
    /// Bytes relayed between browsers and guests, by direction.
    pub relay_bytes_total: Counter<Direction, { Direction::CARDINALITY }>,
}

impl std::fmt::Debug for GatewayMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GatewayMetrics")
            .field("sessions", &self.sessions.value())
            .finish_non_exhaustive()
    }
}

/// The gateway's families.
pub static METRICS: GatewayMetrics = GatewayMetrics::new();

/// `events_total{event}`.
pub static EVENTS: EventSeries<GatewayEvent, { GatewayEvent::CARDINALITY }> =
    EventSeries::new(EVENTS_TOTAL);

/// `http_requests_total` and `http_request_duration_seconds`.
pub static REQUESTS: RequestSeries = RequestSeries::new();

/// The edge every request of the listener passes.
pub const REQUEST_LAYER: RequestLayer = RequestLayer::new(&REQUESTS, &EVENTS);

/// Registers every family of the process in `registry`.
pub fn register(registry: &'static Registry) {
    registry.register_collection(&METRICS);
    registry.register(&EVENTS);
    registry.register_collection(&REQUESTS);
    registry.register(&LOG_EVENTS_DROPPED);
    registry.register_collection(&agentrun_http_server::METRICS);
}
