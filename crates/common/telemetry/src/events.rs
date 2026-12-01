//! `events_total{event}`: a process's closed set of events, each at zero from the start.

use std::fmt;

use agentrun_metrics::{Counter, Descriptor, LabelSet, MetricFamily, MetricKind, Sample};

/// The descriptor of `agentrun_events_total`.
pub const EVENTS_TOTAL: Descriptor = Descriptor::new(
    "agentrun_events_total",
    "Events of this process, by kind; every kind is exported from the start, at zero until it happens",
);

/// The closed set of events a service process counts. The process derives `LabelSet` on its own
/// enum and names the event the edge counts for a request whose inbound ID was not a UUID.
pub trait EdgeEvent: LabelSet + Copy + Send + Sync {
    /// The event of an inbound request ID that was replaced (`invalid_request_id`).
    const INVALID_REQUEST_ID: Self;
}

/// `events_total{event}` over the closed set `E` of `N` events. Every event is a series from the
/// start, so a rate over it is never absent.
pub struct EventSeries<E: LabelSet, const N: usize> {
    counter: Counter<E, N>,
}

impl<E: LabelSet, const N: usize> EventSeries<E, N> {
    /// The family. `N` must equal `E::CARDINALITY`; the build fails otherwise.
    pub const fn new(descriptor: Descriptor) -> Self {
        Self {
            counter: Counter::new(descriptor),
        }
    }

    /// Counts one `event`.
    #[inline]
    pub fn record(&self, event: E) {
        self.counter.with(event).inc();
    }

    /// The count of `event` so far.
    pub fn count(&self, event: E) -> u64 {
        self.counter.get(event)
    }
}

impl<E: EdgeEvent, const N: usize> EventSeries<E, N> {
    /// Counts a replaced inbound request ID.
    pub fn record_invalid_request_id(&self) {
        self.record(E::INVALID_REQUEST_ID);
    }
}

impl<E: LabelSet, const N: usize> MetricFamily for EventSeries<E, N> {
    fn descriptor(&self) -> &Descriptor {
        self.counter.descriptor()
    }

    fn kind(&self) -> MetricKind {
        MetricKind::Counter
    }

    fn label_names(&self) -> &'static [&'static str] {
        E::NAMES
    }

    fn label_value(&self, series: usize, label: usize) -> &'static str {
        E::value(series, label)
    }

    fn visit(&self, visitor: &mut dyn FnMut(usize, Sample<'_>)) {
        self.counter.visit(visitor);
    }
}

impl<E: LabelSet, const N: usize> fmt::Debug for EventSeries<E, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("EventSeries")
            .field("name", &self.counter.descriptor().name())
            .field("events", &N)
            .finish()
    }
}

#[cfg(test)]
#[path = "events.test.rs"]
mod tests;
