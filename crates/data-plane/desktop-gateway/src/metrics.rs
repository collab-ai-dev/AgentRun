//! The gateway's families. The binary registers them in its registry.

use agentrun_metrics::{Collection, Counter, Gauge, LabelSet, Registry};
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

/// The gateway's own families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_desktop_gateway_")]
pub struct GatewayMetrics {
    /// Sessions admitted and not yet ended.
    pub sessions: Gauge,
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
}
