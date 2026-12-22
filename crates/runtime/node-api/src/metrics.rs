//! The series of the control listener's edge: the events and the requests every service
//! process exports. The control process registers them beside the engine's families
//! ([`register`]).

use agentrun_metrics::{LabelSet, Registry};
use agentrun_telemetry::{EVENTS_TOTAL, EdgeEvent, EventSeries, LOG_EVENTS_DROPPED, RequestSeries};

/// The control listener's closed set of edge events.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "event")]
pub enum NodeEvent {
    /// A request carried an ID that is not a UUID.
    InvalidRequestId,
}

impl EdgeEvent for NodeEvent {
    const INVALID_REQUEST_ID: Self = NodeEvent::InvalidRequestId;
}

/// `agentrun_events_total{event}` of the control process.
pub static EVENTS: EventSeries<NodeEvent, { NodeEvent::CARDINALITY }> =
    EventSeries::new(EVENTS_TOTAL);

/// The request series of the control listener.
pub static REQUESTS: RequestSeries = RequestSeries::new();

/// Registers the control listener's edge series in `registry`, with the count of dropped log
/// events every process exports.
pub fn register(registry: &Registry) {
    registry.register(&EVENTS);
    registry.register_collection(&REQUESTS);
    registry.register(&LOG_EVENTS_DROPPED);
}
