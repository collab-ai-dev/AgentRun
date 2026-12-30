//! The control store's metric families. The binary registers [`METRICS`] with its registry.

use agentrun_metrics::{Collection, Counter, Gauge, Histogram, LabelSet};

use crate::http::{AccessRole, CallName};
use crate::watch::Backlog;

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
    /// A stored row, or an answer of the driver, that no correct store has: a defect.
    Invariant,
    /// Any other database error.
    Backend,
    /// The call's bounds were full.
    Overloaded,
    /// The bounds of the index of disk versions were full, which are its own.
    IndexFull,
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

/// Which of a role's tokens a caller showed, by its line in the role's file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "token")]
pub enum TokenSlot {
    First,
    Second,
    Later,
}

/// A role and which of its tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
pub struct RoleToken {
    pub role: AccessRole,
    pub token: TokenSlot,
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

/// Statements of one transaction: each is a round trip to a networked database.
pub const STATEMENT_EDGES: [f64; 8] = [1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0, 256.0];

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
    /// The connections to the store API that are open.
    pub connections: Gauge,
    /// Connections closed because no request came in their first seconds.
    pub connections_cut_total: Counter,
    /// Requests admitted to a role, by the token shown: a rotated token goes once its line stands
    /// still.
    pub role_requests_total: Counter<RoleToken, { RoleToken::CARDINALITY }>,
    /// Calls that hold a call thread.
    pub calls_running: Gauge<(), 1>,
    /// Calls that wait for a call thread.
    pub calls_waiting: Gauge<(), 1>,
    /// Calls of the index of disk versions that wait for one of its own turns.
    pub index_calls_waiting: Gauge<(), 1>,
    /// Open connections to the database.
    pub connections_open: Gauge<(), 1>,
    /// Open connections to the database that no transaction uses.
    pub connections_idle: Gauge<(), 1>,
    /// Stored rows that a list left out: they do not read, or no transition writes them.
    pub unreadable_rows_total: Counter,
    /// How long the feeds have answered no newer write: the age of the oldest write transaction
    /// that is open, on the whole PostgreSQL server.
    pub feed_lag_seconds: Gauge<(), 1>,
    /// Work that waits in the store, by what it waits for.
    pub backlog: Gauge<Backlog, { Backlog::CARDINALITY }>,
    /// How long the oldest notice no node has answered has been owed.
    pub oldest_notice_seconds: Gauge<(), 1>,
    /// How long a call waited for its thread.
    #[metric(buckets = CALL_EDGES)]
    pub queue_seconds: Histogram<12, (), 1>,
    /// How long a transaction was open, by the call that ran it.
    #[metric(buckets = CALL_EDGES)]
    pub transaction_seconds: Histogram<12, CallName, { CallName::CARDINALITY }>,
    /// The statements of a transaction, by the call that ran it.
    #[metric(buckets = STATEMENT_EDGES)]
    pub transaction_statements: Histogram<8, CallName, { CallName::CARDINALITY }>,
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
    registry.register_collection(&agentrun_http_server::METRICS);
    registry.register(&agentrun_telemetry::LOG_EVENTS_DROPPED);
}

impl std::fmt::Debug for StoreMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoreMetrics").finish_non_exhaustive()
    }
}
