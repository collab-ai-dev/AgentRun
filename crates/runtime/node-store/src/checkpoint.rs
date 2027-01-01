//! The checkpoint connection of each database.
//!
//! A second connection of each database runs `wal_checkpoint(PASSIVE)` every 5 s, and before that
//! where a log is at 4 MiB or more when a writer, every 256 holds, has its thread look. A log the pass emptied that is still
//! above 16 MiB is truncated once no start has run for a second. The connection has no busy
//! handler, and a pass syncs nothing: it runs at the writer's `synchronous` level.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};
use rusqlite::Connection;
use snafu::IntoError;

use crate::activity::StartActivity;
use crate::backend;
use crate::error::{Result, SqliteSnafu, StoreError};
use crate::metrics::METRICS;
use crate::writer::WAL_WAKE_BYTES;

/// The period of the checkpoint passes.
pub const CHECKPOINT_PERIOD: Duration = Duration::from_secs(5);
/// A log the pass emptied that is still above this size is truncated.
pub const TRUNCATE_ABOVE_BYTES: u64 = 16 << 20;
/// A truncate waits for starts to have been quiet this long.
pub const TRUNCATE_QUIET: Duration = Duration::from_secs(1);

/// What wakes the checkpoint thread before its period.
#[derive(Debug, Default)]
pub(crate) struct CheckpointSignal {
    woken: Mutex<Woken>,
    cond: Condvar,
}

/// Why the checkpoint thread wakes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
enum Woken {
    /// Its period ended.
    #[default]
    Period,
    /// A log may have grown past what a period may leave: the thread looks.
    Look,
    /// A pass is asked for.
    Pass,
}

impl CheckpointSignal {
    /// Wakes the checkpoint thread for a pass.
    pub(crate) fn wake(&self) {
        self.raise(Woken::Pass);
    }

    /// Has the checkpoint thread look at the size of each log.
    pub(crate) fn look(&self) {
        self.raise(Woken::Look);
    }

    fn raise(&self, why: Woken) {
        let mut woken = self.woken.lock();
        *woken = (*woken).max(why);
        drop(woken);
        self.cond.notify_all();
    }

    /// Waits for a wake, or until `until`; answers which it was.
    fn wait(&self, until: Instant) -> Woken {
        let mut woken = self.woken.lock();
        if *woken == Woken::Period {
            let _ = self.cond.wait_until(&mut woken, until);
        }
        std::mem::take(&mut *woken)
    }
}

/// What a truncate did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Truncate {
    /// Not attempted: the log is small, not emptied, or starts ran within the last second.
    NotDue,
    /// The log was truncated.
    Done,
    /// It met a reader or a writer and answered at once.
    Blocked,
}

/// One pass over one database's log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CheckpointOutcome {
    /// The database.
    pub database: String,
    /// The passive pass could not move every frame.
    pub busy: bool,
    /// Frames in the log.
    pub log_frames: i64,
    /// Frames moved into the database.
    pub checkpointed_frames: i64,
    /// What the truncate did.
    pub truncate: Truncate,
    /// The log's size after the pass.
    pub wal_bytes: u64,
}

/// The checkpoint connection of one database.
pub(crate) struct DatabaseCheckpointer {
    name: Arc<str>,
    path: PathBuf,
    wal_path: PathBuf,
    conn: Mutex<Connection>,
}

impl std::fmt::Debug for DatabaseCheckpointer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DatabaseCheckpointer")
            .field("name", &self.name)
            .finish_non_exhaustive()
    }
}

impl DatabaseCheckpointer {
    /// Opens the checkpoint connection at the writer's `synchronous` level.
    pub(crate) fn open(
        name: Arc<str>,
        path: &Path,
        wal_path: &Path,
        writer_synchronous: i64,
        journal_size_limit: i64,
    ) -> Result<Self> {
        let conn = backend::open_checkpointer(path, writer_synchronous, journal_size_limit)
            .map_err(|error| sql_error(&name, "open the checkpoint connection", error))?;
        Ok(DatabaseCheckpointer {
            name,
            path: path.to_path_buf(),
            wal_path: wal_path.to_path_buf(),
            conn: Mutex::new(conn),
        })
    }

    /// The database's name.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// The `synchronous` level of the checkpoint connection.
    pub(crate) fn synchronous(&self) -> Result<i64> {
        backend::synchronous(&self.conn.lock())
            .map_err(|error| sql_error(&self.name, "read the synchronous level", error))
    }

    fn bytes(&self) -> u64 {
        std::fs::metadata(&self.path).map_or(0, |meta| meta.len())
    }

    fn wal_bytes(&self) -> u64 {
        std::fs::metadata(&self.wal_path).map_or(0, |meta| meta.len())
    }

    /// One pass: a passive checkpoint, then a truncate where it is due and allowed.
    pub(crate) fn pass(&self, truncate_allowed: bool) -> Result<CheckpointOutcome> {
        let conn = self.conn.lock();
        let started = Instant::now();
        let answer = backend::checkpoint_passive(&conn)
            .map_err(|error| sql_error(&self.name, "checkpoint", error))?;
        let emptied = !answer.busy && answer.log_frames == answer.checkpointed_frames;
        let mut truncate = Truncate::NotDue;
        if emptied && truncate_allowed && self.wal_bytes() > TRUNCATE_ABOVE_BYTES {
            let truncated = backend::checkpoint_truncate(&conn)
                .map_err(|error| sql_error(&self.name, "truncate the log", error))?;
            truncate = if truncated.busy {
                Truncate::Blocked
            } else {
                Truncate::Done
            };
        }
        METRICS
            .checkpoint_seconds
            .observe_duration(started.elapsed());
        Ok(CheckpointOutcome {
            database: self.name.to_string(),
            busy: answer.busy,
            log_frames: answer.log_frames,
            checkpointed_frames: answer.checkpointed_frames,
            truncate,
            wal_bytes: self.wal_bytes(),
        })
    }
}

fn sql_error(name: &str, what: &'static str, error: rusqlite::Error) -> StoreError {
    SqliteSnafu {
        database: name.to_string(),
        what,
    }
    .into_error(error)
}

/// Every database's checkpoint connection, and what the passes read.
#[derive(Debug)]
pub(crate) struct Checkpoints {
    pub(crate) databases: Vec<DatabaseCheckpointer>,
    pub(crate) activity: Arc<StartActivity>,
    pub(crate) signal: Arc<CheckpointSignal>,
}

impl Checkpoints {
    /// Whether a log is larger than what waits for the period.
    fn any_log_grew(&self) -> bool {
        self.databases
            .iter()
            .any(|database| database.wal_bytes() >= WAL_WAKE_BYTES)
    }

    /// One pass over every database.
    pub(crate) fn pass(&self) -> Result<Vec<CheckpointOutcome>> {
        let truncate_allowed = self.activity.quiet_for(TRUNCATE_QUIET, Instant::now());
        let mut outcomes = Vec::with_capacity(self.databases.len());
        let mut first_error = None;
        for database in &self.databases {
            match database.pass(truncate_allowed) {
                Ok(outcome) => outcomes.push(outcome),
                Err(error) => {
                    tracing::warn!(database = %database.name, %error, "a checkpoint pass failed");
                    first_error.get_or_insert(error);
                }
            }
        }
        let total: u64 = outcomes.iter().map(|outcome| outcome.wal_bytes).sum();
        METRICS
            .wal_bytes
            .set(i64::try_from(total).unwrap_or(i64::MAX));
        let databases: u64 = self.databases.iter().map(DatabaseCheckpointer::bytes).sum();
        METRICS
            .database_bytes
            .set(i64::try_from(databases).unwrap_or(i64::MAX));
        match first_error {
            Some(error) if outcomes.is_empty() => Err(error),
            _ => Ok(outcomes),
        }
    }
}

/// The thread that runs the checkpoint passes. Dropping the handle stops it.
#[derive(Debug)]
pub struct CheckpointerHandle {
    stop: Arc<AtomicBool>,
    signal: Arc<CheckpointSignal>,
    thread: Option<JoinHandle<()>>,
}

impl CheckpointerHandle {
    pub(crate) fn spawn(checkpoints: Arc<Checkpoints>) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let signal = Arc::clone(&checkpoints.signal);
        let thread_stop = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("store-checkpoint".to_owned())
            .spawn(move || {
                let mut due = Instant::now() + CHECKPOINT_PERIOD;
                while !thread_stop.load(Ordering::Acquire) {
                    let woken = checkpoints.signal.wait(due);
                    if thread_stop.load(Ordering::Acquire) {
                        break;
                    }
                    // A look that finds nothing puts no pass off.
                    if woken == Woken::Look && Instant::now() < due && !checkpoints.any_log_grew() {
                        continue;
                    }
                    due = Instant::now() + CHECKPOINT_PERIOD;
                    if let Err(error) = checkpoints.pass() {
                        tracing::warn!(%error, "the checkpoint pass failed");
                    }
                }
            })
            .map_err(|error| {
                crate::error::IoSnafu {
                    what: "start the checkpoint thread of",
                    path: PathBuf::from("store-checkpoint"),
                }
                .into_error(error)
            })?;
        Ok(CheckpointerHandle {
            stop,
            signal,
            thread: Some(thread),
        })
    }

    /// Wakes the thread for a pass now.
    pub fn wake(&self) {
        self.signal.wake();
    }
}

impl Drop for CheckpointerHandle {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.signal.wake();
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            tracing::warn!("the checkpoint thread panicked");
        }
    }
}
