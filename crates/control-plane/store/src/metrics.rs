//! The control store's metric families. The binary registers [`METRICS`] with its registry.

use agentrun_metrics::{Collection, Counter, Histogram, LabelSet};

/// How a store call ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "outcome")]
pub enum CallOutcome {
    /// The transaction committed (or a read answered).
    Committed,
    /// The logic layer refused the request.
    Refused,
    /// The database was unavailable after the reruns.
    Unavailable,
    /// The transaction stayed contended after the reruns.
    Contended,
    /// A statement or a row wait ran past its bound.
    TimedOut,
    /// The commit's answer was lost.
    CommitUnknown,
    /// Any other database error.
    Backend,
    /// The call's bounds were full.
    Overloaded,
    /// The call's thread ended without an answer.
    Panicked,
}

/// Why a transaction ran again inside its call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "cause")]
pub enum RerunCause {
    /// A deadlock, a serialization failure, or a key inserted first.
    Contended,
    /// The database was unavailable.
    Unavailable,
}

/// Whether a call reads or writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "access")]
pub enum CallAccess {
    Read,
    Write,
}

/// What a connection to the store API came over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "transport")]
pub enum Hop {
    /// Mutual TLS.
    Tls,
    /// Cleartext.
    Cleartext,
}

/// 12 edges from 100 µs to 10 s.
pub const CALL_EDGES: [f64; 12] = [
    0.000_1, 0.000_25, 0.000_5, 0.001, 0.002_5, 0.005, 0.01, 0.05, 0.25, 1.0, 2.5, 10.0,
];

/// The control store's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_control_store_")]
pub struct StoreMetrics {
    /// Store calls, by how they ended.
    pub calls_total: Counter<CallOutcome, { CallOutcome::CARDINALITY }>,
    /// Transactions run again inside their call, by cause.
    pub reruns_total: Counter<RerunCause, { RerunCause::CARDINALITY }>,
    /// Policy snapshots built: one for each change, however many poll for it.
    pub policy_snapshots_total: Counter,
    /// Connections accepted, by transport: what tells an operator that no caller is left on
    /// cleartext before a permissive listener takes TLS only.
    pub connections_total: Counter<Hop, { Hop::CARDINALITY }>,
    /// Each call's time from its admission to its answer, by access.
    #[metric(buckets = CALL_EDGES)]
    pub call_seconds: Histogram<12, CallAccess, { CallAccess::CARDINALITY }>,
}

/// The process's control store families.
pub static METRICS: StoreMetrics = StoreMetrics::new();

/// The store API's closed set of edge events.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "event")]
pub enum StoreEvent {
    /// A request carried an ID that is not a UUID.
    InvalidRequestId,
}

impl agentrun_telemetry::EdgeEvent for StoreEvent {
    const INVALID_REQUEST_ID: Self = StoreEvent::InvalidRequestId;
}

/// `agentrun_events_total{event}` of the store.
pub static EVENTS: agentrun_telemetry::EventSeries<StoreEvent, { StoreEvent::CARDINALITY }> =
    agentrun_telemetry::EventSeries::new(agentrun_telemetry::EVENTS_TOTAL);

/// The request series of the store API.
pub static REQUESTS: agentrun_telemetry::RequestSeries = agentrun_telemetry::RequestSeries::new();

/// Registers the store API's edge series in `registry`, with the count of dropped log events
/// every process exports.
pub fn register_edge(registry: &agentrun_metrics::Registry) {
    registry.register(&EVENTS);
    registry.register_collection(&REQUESTS);
    registry.register(&agentrun_telemetry::LOG_EVENTS_DROPPED);
}

impl std::fmt::Debug for StoreMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoreMetrics").finish_non_exhaustive()
    }
}
