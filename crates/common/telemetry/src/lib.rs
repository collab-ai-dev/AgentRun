//! What every service process runs at its edge.
//!
//! - **Logs** ([`LogStyle`], [`init`]): one `tracing` subscriber writing one line per event to
//!   standard error, compact text by default, JSON or pretty text on request, with the process's
//!   name on every line. The style comes from the environment and a bad setting fails the start.
//!   A process whose guests set how fast it logs writes through the lossy writer
//!   ([`LogWriter::Lossy`]): a queue of 8,192 events drained by a thread of its own, so the thread
//!   that logs never waits; an event that finds the queue full is dropped and counted in
//!   [`LOG_EVENTS_DROPPED`]. The thread starts with [`start_log_writer`], once the process has
//!   restricted itself.
//! - **The audit file** ([`AuditLog`]): one JSON line for each event, through a queue of the same
//!   kind, rotated at 128 MiB with eight files kept.
//! - **Repeated failures** ([`FailureTracker`], [`LogRate`]): the first failure is logged, then a
//!   reminder every period with the count, and the count again when it recovers.
//! - **Request IDs** ([`RequestId`], [`RequestLayer`]): an inbound ID that parses as a UUID is
//!   kept; otherwise a UUIDv7 is minted and the process's `invalid_request_id` event counted. The
//!   ID follows the request through a task-local to every nested client call.
//! - **Event and request series** ([`EventSeries`], [`RequestSeries`]): `events_total{event}`
//!   over the process's closed set of events, each at zero from the start;
//!   `http_requests_total{status_class}` and `http_request_duration_seconds`.
//! - **Phase timing** ([`PhaseMetrics`], [`PhaseTimer`]): a timeline of an operation's phases
//!   that reports its operation's duration and the time no phase claimed when it drops, so a
//!   failed operation reports too; with `perf=debug` it logs one line of its timed parts.
//! - **The `/metrics` listener** ([`MetricsListener`], [`metrics_router`]): a process's registry
//!   served on its own address, TCP or a private Unix socket, to whom its [`MetricsAccess`] says.
//!   Encoding is `agentrun-metrics`'s.
//! - **The export to files** ([`ExportSection`], [`finish_export`]): what a configuration states
//!   of it, and its end at a stop, which it never fails.
//!
//! A process declares its own families; this crate gives them their types.

#![forbid(unsafe_code)]

mod access;
mod audit;
mod error;
mod events;
mod export;
mod failure;
mod listener;
mod log;
mod lossy;
mod phase;
mod request;

pub use access::MetricsAccess;
pub use agentrun_identity::RequestId;
pub use audit::{AUDIT_EVENTS_DROPPED, AUDIT_FILES_KEPT, AUDIT_ROTATE_BYTES, AuditLog};
pub use error::Error;
pub use events::{EVENTS_TOTAL, EdgeEvent, EventSeries};
pub use export::{DEFAULT_PERIODIC_INTERVAL_SECS, ExportSection, PeriodicSection, finish_export};
pub use failure::{FailureNote, FailureTracker, LogRate, Recovery};
pub use listener::{
    MetricsAddress, MetricsListener, health_router, metrics_router, render_metrics,
};
pub use log::{LogFormat, LogGuard, LogStyle, LogWriter, init, start_log_writer};
pub use lossy::{LOG_EVENTS_DROPPED, LOSSY_QUEUE_EVENTS, LossyLine, LossyWriter};
pub use phase::{
    OPERATION_DURATION_SECONDS, OPERATION_FAILED_SECONDS, OPERATION_UNATTRIBUTED_SECONDS,
    PHASE_DURATION_SECONDS, PHASE_EDGES, PHASE_SHARDS, PhaseMetrics, PhaseStart, PhaseTimer, Timed,
};
pub use request::{
    HTTP_EDGES, HTTP_REQUEST_DURATION_SECONDS, HTTP_REQUESTS_TOTAL, HTTP_SHARDS, InboundId,
    InvalidIdCounter, REQUEST_ID_HEADER, RequestLayer, RequestSeries, RequestService, StatusClass,
    current_request_id, propagate_request_id, request_id_from_header, request_id_or_new,
    with_request_id,
};
