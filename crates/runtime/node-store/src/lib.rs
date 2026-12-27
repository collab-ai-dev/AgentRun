//! The node store: everything the control process must not lose across its own restart.
//!
//! - [`NodeStore`] opens the node database ([`NodeDatabase`]) and the sandbox shards
//!   ([`Shard`]), each a SQLite database in the system directory running WAL with
//!   `synchronous=OFF`: no commit and no checkpoint syncs a file.
//! - Each database has one writer ([`StoreWriter`]): one connection behind one mutex, taken by
//!   `BEGIN IMMEDIATE`, each hold named by its use ([`WriterUse`]). Reads that decide nothing
//!   written under a writer run on `query_only` readers.
//! - Every hot-path write encodes its bodies before it takes a writer ([`PreparedRow`],
//!   [`PreparedOperation`], [`BodyCodec`]); a shard's writer mints the row's roster sequence
//!   inside its transaction, and after the commit, still under the writer, installs the row in
//!   the rows held decoded, hands the change to the [`Ledger`] and the [`RowObserver`]s, and
//!   publishes the stamp.
//! - Every committed row that has not ended is held decoded in memory; every search of live rows
//!   reads it, not the table.
//! - The operation journal ([`OperationJournal`], [`ShardTxn::begin_operation`]) answers a
//!   replay with the same digest from its record and refuses another digest with
//!   `idempotency_conflict`.
//! - A database of another layout refuses the open; a filesystem that refuses writes degrades
//!   the store (`store_degraded`): writes are refused, reads keep serving, and a write probe
//!   that lands clears it.
//!
//! Lock order: a sandbox's lock (the engine's), then a shard's writer, then the node database's
//! writer, then the ledger. SQL text appears only in the `backend` module.

#![forbid(unsafe_code)]

mod activity;
mod backend;
mod body;
mod cache;
mod checkpoint;
mod claims;
mod config;
mod degraded;
mod diagnostics;
mod error;
#[cfg(test)]
mod examples;
mod history;
mod layout;
mod ledger;
mod metrics;
mod node_db;
mod placement;
mod readers;
mod reconcile;
mod record;
mod roster;
mod sealing;
mod shard;
mod store;
#[cfg(feature = "test-support")]
pub mod testkit;
mod writer;

pub use activity::{ActiveStart, BackgroundPermit, BackgroundPermits, StartActivity};
pub use body::{BodyCodec, JsonBody, MAX_BODY_BYTES, SHARD_DICTIONARY, SHARD_LEVEL, ShardBody};
pub use cache::CACHE_SHARDS;
pub use checkpoint::{
    CHECKPOINT_PERIOD, CheckpointOutcome, CheckpointerHandle, TRUNCATE_ABOVE_BYTES, TRUNCATE_QUIET,
    Truncate,
};
pub use claims::ClaimsFile;
pub use config::{
    DEFAULT_BACKGROUND_STEPS, DEFAULT_HISTORY_BATCH, DEFAULT_LIVE_READERS, DEFAULT_LIVE_SHARDS,
    DEFAULT_NODE_READERS, DEFAULT_TERMINAL_RETENTION, StoreConfig, StoreIdentity,
};
pub use degraded::DegradedReason;
pub use diagnostics::{
    DIAGNOSTICS_FILE, DIAGNOSTICS_LAYOUT, DIAGNOSTICS_QUEUE, DiagnosticsBatch, DiagnosticsLimits,
    DiagnosticsRange, DiagnosticsStore, MAX_DIAGNOSTICS_BODY, MAX_READ_BYTES, RETENTION_PERIOD,
    SampleRecord, SentryRecord, StoredSample, StoredSentry,
};
pub use error::{Result, StoreError};
pub use history::HistoryReport;
pub use layout::{Incarnation, NODE_LAYOUT, SHARD_LAYOUT};
pub use ledger::{Ledger, LedgerBook, RowCountBook};
pub use metrics::{METRICS, StoreMetrics, WriterUse};
pub use node_db::{NodeDatabase, NodeTxn, NodeView, OPERATOR_DRAIN};
pub use placement::{fnv1a_64, shard_of};
pub use reconcile::ReconcileReport;
pub use record::*;
pub use roster::{RowChange, RowObserver};
pub use sealing::{SealGuard, SealingStep};
pub use shard::{
    Begun, OperationJournal, PreparedOperation, PreparedRow, Shard, ShardTxn, ShardView,
};
pub use store::{
    NamedCheckpoints, NodeStore, OpenReport, PROBE_MAX_AGE, PROBE_START_QUIET, ProbeOutcome,
    ShardsMade,
};
pub use writer::StoreWriter;

/// The wall clock in Unix milliseconds.
pub(crate) fn unix_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
        })
}
