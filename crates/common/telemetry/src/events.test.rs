use agentrun_metrics::{Registry, TextEncoder};

use super::*;

#[derive(Clone, Copy, Debug, LabelSet)]
enum Event {
    InvalidRequestId,
    WatchFailed,
    PolicyRefreshed,
}

impl EdgeEvent for Event {
    const INVALID_REQUEST_ID: Self = Event::InvalidRequestId;
}

static EVENTS: EventSeries<Event, { Event::CARDINALITY }> = EventSeries::new(EVENTS_TOTAL);
static REGISTRY: Registry = Registry::new();

#[test]
fn every_event_is_exported_from_the_start() {
    assert!(REGISTRY.register(&EVENTS));
    let before = TextEncoder::encode_to_string(&REGISTRY);
    for event in ["invalid_request_id", "watch_failed", "policy_refreshed"] {
        assert!(
            before.contains(&format!("agentrun_events_total{{event=\"{event}\"}} 0\n")),
            "{before}"
        );
    }
    EVENTS.record(Event::WatchFailed);
    EVENTS.record(Event::WatchFailed);
    EVENTS.record_invalid_request_id();
    assert_eq!(EVENTS.count(Event::WatchFailed), 2);
    assert_eq!(EVENTS.count(Event::InvalidRequestId), 1);
    assert_eq!(EVENTS.count(Event::PolicyRefreshed), 0);
    let after = TextEncoder::encode_to_string(&REGISTRY);
    assert!(after.contains("agentrun_events_total{event=\"watch_failed\"} 2\n"));
    assert!(after.contains("# TYPE agentrun_events_total counter\n"));
    assert!(format!("{EVENTS:?}").contains("agentrun_events_total"));
}
