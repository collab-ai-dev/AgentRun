//! Reader connections: `query_only`, for reads that decide nothing written under the writer.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crossbeam_utils::CachePadded;
use parking_lot::Mutex;
use rusqlite::Connection;
use snafu::IntoError;

use crate::backend::{self, DatabaseKind, SqlResult};
use crate::degraded::{DegradedReason, DegradedState};
use crate::error::{Result, SqliteSnafu, StoreError};

/// A database's readers. A read takes a free connection, or waits for the next in turn.
pub(crate) struct ReaderPool {
    name: Arc<str>,
    /// Each on cache lines of its own.
    conns: Vec<CachePadded<Mutex<Connection>>>,
    next: AtomicUsize,
    degraded: Arc<DegradedState>,
}

impl std::fmt::Debug for ReaderPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReaderPool")
            .field("name", &self.name)
            .field("readers", &self.conns.len())
            .finish_non_exhaustive()
    }
}

impl ReaderPool {
    pub(crate) fn open(
        name: Arc<str>,
        path: &Path,
        kind: DatabaseKind,
        count: usize,
        degraded: Arc<DegradedState>,
    ) -> Result<Self> {
        let mut conns = Vec::with_capacity(count);
        for _ in 0..count.max(1) {
            let conn = backend::open_reader(path, kind).map_err(|error| {
                SqliteSnafu {
                    database: name.to_string(),
                    what: "open a reader",
                }
                .into_error(error)
            })?;
            conns.push(CachePadded::new(Mutex::new(conn)));
        }
        Ok(ReaderPool {
            name,
            conns,
            next: AtomicUsize::new(0),
            degraded,
        })
    }

    fn take(&self) -> parking_lot::MutexGuard<'_, Connection> {
        let count = self.conns.len();
        let start = self.next.fetch_add(1, Ordering::Relaxed) % count;
        for offset in 0..count {
            if let Some(guard) = self.conns[(start + offset) % count].try_lock() {
                return guard;
            }
        }
        self.conns[start].lock()
    }

    fn error(&self, what: &'static str, error: rusqlite::Error) -> StoreError {
        if backend::is_corrupt(&error) {
            self.degraded.degrade(DegradedReason::Corrupt);
        }
        SqliteSnafu {
            database: self.name.to_string(),
            what,
        }
        .into_error(error)
    }

    /// Runs one read.
    pub(crate) fn read<R>(
        &self,
        what: &'static str,
        read: impl FnOnce(&Connection) -> SqlResult<R>,
    ) -> Result<R> {
        let conn = self.take();
        read(&conn).map_err(|error| self.error(what, error))
    }

    /// Runs several reads in one read transaction, so they see one snapshot.
    pub(crate) fn snapshot<R>(&self, read: impl FnOnce(&Connection) -> Result<R>) -> Result<R> {
        let conn = self.take();
        backend::begin_read(&conn).map_err(|error| self.error("begin a read", error))?;
        let outcome = read(&conn);
        backend::end_read(&conn);
        if let Err(StoreError::Sqlite { error, .. }) = &outcome
            && backend::is_corrupt(error)
        {
            self.degraded.degrade(DegradedReason::Corrupt);
        }
        outcome
    }
}
