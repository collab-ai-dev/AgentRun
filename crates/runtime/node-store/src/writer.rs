//! The writer of a database: one connection behind one mutex. Each hold names its use, and the
//! store reports the wait and the hold of each use.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use agentrun_metrics::LabelSet;
use parking_lot::{Mutex, MutexGuard};
use rusqlite::Connection;
use snafu::IntoError;

use crate::backend::{self, DatabaseKind, SqlError};
use crate::checkpoint::CheckpointSignal;
use crate::degraded::DegradedState;
use crate::error::{DegradedSnafu, LockOrderSnafu, Result, SqliteSnafu, StoreError};
use crate::metrics::{METRICS, WriterUse};

/// Every this many holds, a writer reads the size of its log.
const WAL_CHECK_HOLDS: u64 = 256;
/// A log at or above this size wakes the checkpoint connection.
pub(crate) const WAL_WAKE_BYTES: u64 = 4 << 20;

thread_local! {
    /// The writers this thread holds: shard writers, and the node database's.
    static HELD: Cell<(u32, u32)> = const { Cell::new((0, 0)) };
}

/// The log file of a database.
pub(crate) fn wal_path_of(path: &Path) -> PathBuf {
    let mut wal = path.as_os_str().to_owned();
    wal.push("-wal");
    PathBuf::from(wal)
}

/// The one writer of a database.
pub struct StoreWriter {
    name: Arc<str>,
    kind: DatabaseKind,
    wal_path: PathBuf,
    conn: Mutex<Connection>,
    holds: AtomicU64,
    holds_by_use: [AtomicU64; WriterUse::CARDINALITY],
    degraded: Arc<DegradedState>,
    signal: Arc<CheckpointSignal>,
}

impl std::fmt::Debug for StoreWriter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoreWriter")
            .field("name", &self.name)
            .field("holds", &self.holds())
            .finish_non_exhaustive()
    }
}

impl StoreWriter {
    pub(crate) fn new(
        name: Arc<str>,
        kind: DatabaseKind,
        path: &Path,
        conn: Connection,
        degraded: Arc<DegradedState>,
        signal: Arc<CheckpointSignal>,
    ) -> Self {
        StoreWriter {
            name,
            kind,
            wal_path: wal_path_of(path),
            conn: Mutex::new(conn),
            holds: AtomicU64::new(0),
            holds_by_use: [const { AtomicU64::new(0) }; WriterUse::CARDINALITY],
            degraded,
            signal,
        }
    }

    /// The database's name (`node` or `live-N`).
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The holds of this writer since the store opened.
    pub fn holds(&self) -> u64 {
        self.holds.load(Ordering::Relaxed)
    }

    /// The holds of this writer for `use_` since the store opened.
    pub fn holds_of(&self, use_: WriterUse) -> u64 {
        self.holds_by_use
            .get(use_.index())
            .map_or(0, |count| count.load(Ordering::Relaxed))
    }

    /// Runs `f` on the writer's connection, outside any transaction. A test's tool.
    #[cfg(test)]
    pub(crate) fn with_conn<R>(&self, f: impl FnOnce(&Connection) -> R) -> R {
        f(&self.conn.lock())
    }

    /// Takes the writer for a write: refused at once while the store is degraded, except for
    /// the write probe, whose landing is what clears it.
    ///
    /// No step holds two writers: a thread that holds a writer is refused another, except a
    /// reconcile, which may take the node database's writer under a shard's (never the
    /// reverse). A refusal here is a defect of the caller, never a wait that could deadlock.
    pub(crate) fn hold_for_write(&self, use_: WriterUse) -> Result<WriterHold<'_>> {
        let (shards, node) = HELD.get();
        let refused = match self.kind {
            DatabaseKind::Shard => shards > 0 || node > 0,
            DatabaseKind::Node => node > 0 || (shards > 0 && use_ != WriterUse::Reconcile),
        };
        if refused {
            return LockOrderSnafu {
                writer: self.name.to_string(),
            }
            .fail();
        }
        if use_ != WriterUse::Probe
            && let Some(reason) = self.degraded.reason()
        {
            return DegradedSnafu { reason }.fail();
        }
        Ok(self.hold(use_))
    }

    /// Takes the writer.
    fn hold(&self, use_: WriterUse) -> WriterHold<'_> {
        let asked = Instant::now();
        let guard = self.conn.lock();
        let started = Instant::now();
        METRICS
            .writer_wait_seconds
            .with(use_)
            .observe_duration(started.duration_since(asked));
        let count = self.holds.fetch_add(1, Ordering::Relaxed) + 1;
        if let Some(by_use) = self.holds_by_use.get(use_.index()) {
            by_use.fetch_add(1, Ordering::Relaxed);
        }
        if count.is_multiple_of(WAL_CHECK_HOLDS) {
            self.check_wal();
        }
        self.count_held(true);
        WriterHold {
            writer: self,
            conn: guard,
            use_,
            started,
        }
    }

    fn count_held(&self, taken: bool) {
        let (shards, node) = HELD.get();
        let step = |count: u32| {
            if taken {
                count.saturating_add(1)
            } else {
                count.saturating_sub(1)
            }
        };
        HELD.set(match self.kind {
            DatabaseKind::Shard => (step(shards), node),
            DatabaseKind::Node => (shards, step(node)),
        });
    }

    fn check_wal(&self) {
        // A metadata read of the log: no I/O on the database itself.
        if let Ok(meta) = std::fs::metadata(&self.wal_path)
            && meta.len() >= WAL_WAKE_BYTES
        {
            self.signal.wake();
        }
    }

    /// Classifies a failed write: a refusal of the filesystem degrades the store.
    pub(crate) fn classify(&self, error: &StoreError) {
        if let Some(reason) = error.degraded_reason() {
            self.degraded.degrade(reason);
        }
    }

    /// The store error of a failed statement of this database.
    pub(crate) fn sql_error(&self, what: &'static str, error: SqlError) -> StoreError {
        SqliteSnafu {
            database: self.name.to_string(),
            what,
        }
        .into_error(error)
    }
}

/// A hold of a writer. Dropping it releases the writer and records the hold's time.
pub(crate) struct WriterHold<'a> {
    writer: &'a StoreWriter,
    conn: MutexGuard<'a, Connection>,
    use_: WriterUse,
    started: Instant,
}

impl WriterHold<'_> {
    /// Runs `body` in one `BEGIN IMMEDIATE` transaction and commits it; a failure rolls it back,
    /// and a refusal of the filesystem degrades the store. The writer stays held after it.
    pub(crate) fn transaction<R>(
        &mut self,
        body: impl FnOnce(&Connection) -> Result<R>,
    ) -> Result<R> {
        let writer = self.writer;
        let conn: &Connection = &self.conn;
        if let Err(error) = backend::begin_immediate(conn) {
            let error = writer.sql_error("begin a transaction", error);
            writer.classify(&error);
            return Err(error);
        }
        let outcome = body(conn).and_then(|value| {
            backend::commit(conn)
                .map_err(|error| writer.sql_error("commit", error))
                .map(|()| value)
        });
        if let Err(error) = &outcome {
            backend::rollback(conn);
            writer.classify(error);
        }
        outcome
    }
}

impl Drop for WriterHold<'_> {
    fn drop(&mut self) {
        self.writer.count_held(false);
        METRICS
            .writer_hold_seconds
            .with(self.use_)
            .observe_duration(self.started.elapsed());
    }
}
