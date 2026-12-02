//! The diagnostics store: what guests recorded for diagnosis, in `diagnostics.sqlite` of the
//! system directory, apart from the node stores. No hot path reads or writes it.
//!
//! - WAL, `synchronous=OFF`, a 16 MiB journal, its own layout number: a file of another layout,
//!   or one that does not open as a database, is removed with its `-wal` and `-shm` and made
//!   again, since what it holds is only for diagnosis.
//! - One writer thread fed by a queue of [`DIAGNOSTICS_QUEUE`] batches: a full queue drops the
//!   batch, counts it and leaves it unconfirmed, so the guest offers it again. The writer writes
//!   everything pending in one transaction, trims each sandbox to its latest samples, events and
//!   sentry reports, then confirms each batch it wrote.
//! - Retention, every [`RETENTION_PERIOD`]: rows older than the retention go, 2,000 a statement
//!   and at most 256 statements; then, while the used pages exceed the store's bound, the oldest
//!   2,000 of each table, up to 256 times. It never vacuums.
//! - Bodies are JSON compressed with zstd at level 1, decoded to at most 1 MiB.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use parking_lot::Mutex;
use rusqlite::Connection;
use snafu::ResultExt;

use crate::backend::diagnostics_sql as sql;
use crate::error::{DecodeBodySnafu, IoSnafu, Result, SqliteSnafu};

/// The diagnostics store's layout number.
pub const DIAGNOSTICS_LAYOUT: i64 = 1;

/// The batches the writer's queue holds.
pub const DIAGNOSTICS_QUEUE: usize = 256;

/// How often the writer runs the retention.
pub const RETENTION_PERIOD: Duration = Duration::from_secs(60);

/// The most bytes a body decodes to.
pub const MAX_DIAGNOSTICS_BODY: usize = 1 << 20;

/// The most decoded JSON one read answers.
pub const MAX_READ_BYTES: usize = 6 << 20;

/// The rows one retention statement deletes.
const RETENTION_BATCH: i64 = 2_000;

/// The statements of one retention step.
const RETENTION_STATEMENTS: usize = 256;

/// The database's name for errors.
const DATABASE: &str = "diagnostics";

/// The store's file name in the system directory.
pub const DIAGNOSTICS_FILE: &str = "diagnostics.sqlite";

/// What the store keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiagnosticsLimits {
    /// Timer samples kept a sandbox.
    pub keep_samples: u32,
    /// Event samples kept a sandbox.
    pub keep_events: u32,
    /// Sentry reports kept a sandbox.
    pub keep_sentries: u32,
    /// How long a row is kept.
    pub retention: Duration,
    /// The most bytes the store's used pages hold.
    pub max_bytes: u64,
}

impl Default for DiagnosticsLimits {
    fn default() -> Self {
        DiagnosticsLimits {
            keep_samples: 60,
            keep_events: 8,
            keep_sentries: 64,
            retention: Duration::from_secs(72 * 3_600),
            max_bytes: 1_024 << 20,
        }
    }
}

/// One sample a guest recorded, as the drain hands it to the writer.
#[derive(Clone, Debug, PartialEq)]
pub struct SampleRecord {
    /// The sandbox.
    pub sandbox_id: String,
    /// The run whose agent recorded it.
    pub execution_id: String,
    /// The owner.
    pub tenant_id: String,
    /// The guest's time of the sample, Unix milliseconds by the guest's clock.
    pub guest_ms: i64,
    /// The agent's sequence of the sample.
    pub seq: i64,
    /// Whether an event (the guest's OOM handling) took it, rather than the timer.
    pub event: bool,
    /// When the node stored it, Unix milliseconds.
    pub stored_ms: i64,
    /// What the sandbox was sold as.
    pub instance: serde_json::Value,
    /// The sample.
    pub body: serde_json::Value,
}

/// One sentry report, as the drain hands it to the writer.
#[derive(Clone, Debug, PartialEq)]
pub struct SentryRecord {
    /// The sandbox.
    pub sandbox_id: String,
    /// The owner.
    pub tenant_id: String,
    /// When the node stored it, Unix milliseconds.
    pub stored_ms: i64,
    /// The report.
    pub body: serde_json::Value,
}

/// What one drain of a guest found, and what to run once it is written.
pub struct DiagnosticsBatch {
    /// The samples.
    pub samples: Vec<SampleRecord>,
    /// The sentry reports.
    pub sentries: Vec<SentryRecord>,
    /// Runs once the batch's rows were appended (the guest's offer then advances).
    pub confirm: Option<Box<dyn FnOnce() + Send>>,
}

impl std::fmt::Debug for DiagnosticsBatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiagnosticsBatch")
            .field("samples", &self.samples.len())
            .field("sentries", &self.sentries.len())
            .finish_non_exhaustive()
    }
}

/// A stored sample as a read answers it.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredSample {
    /// The run whose agent recorded it.
    pub execution_id: String,
    /// When the node stored it.
    pub stored_ms: i64,
    /// What the sandbox was sold as.
    pub instance: serde_json::Value,
    /// The sample.
    pub body: serde_json::Value,
}

/// A stored sentry report as a read answers it.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredSentry {
    /// When the node stored it.
    pub stored_ms: i64,
    /// The report.
    pub body: serde_json::Value,
}

/// A range read of one sandbox.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiagnosticsRange {
    /// The samples, by the guest's time and sequence.
    pub samples: Vec<StoredSample>,
    /// The sentry reports, by the time stored.
    pub sentries: Vec<StoredSentry>,
    /// More matched than the read answers.
    pub truncated: bool,
}

enum Message {
    Batch(DiagnosticsBatch),
    Retain { now_ms: i64 },
    Flush(SyncSender<()>),
}

/// The diagnostics store: the writer's queue and a reading connection.
pub struct DiagnosticsStore {
    path: PathBuf,
    queue: SyncSender<Message>,
    reader: Mutex<Connection>,
    dropped: AtomicU64,
    writer: Option<JoinHandle<()>>,
}

impl std::fmt::Debug for DiagnosticsStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiagnosticsStore")
            .field("path", &self.path)
            .field("dropped", &self.dropped.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

fn sqlite(what: &'static str) -> SqliteSnafu<String, &'static str> {
    SqliteSnafu {
        database: DATABASE.to_owned(),
        what,
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Removes the store's file with its `-wal` and `-shm`.
fn remove_files(path: &Path) -> Result<()> {
    for suffix in ["", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        let file = PathBuf::from(name);
        match std::fs::remove_file(&file) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).context(IoSnafu {
                    what: "remove the diagnostics store",
                    path: file,
                });
            }
        }
    }
    Ok(())
}

/// Opens the store's file, making it again where it is of another layout or unreadable.
fn open_connection(path: &Path) -> Result<Connection> {
    let opened = sql::open(path).and_then(|(conn, layout)| {
        let populated = sql::populated(&conn)?;
        Ok((conn, layout, populated))
    });
    let (conn, layout, populated) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "the diagnostics store is unreadable: it is made again");
            remove_files(path)?;
            let (conn, layout) = sql::open(path).context(sqlite("open"))?;
            (conn, layout, false)
        }
    };
    if populated && layout == DIAGNOSTICS_LAYOUT {
        return Ok(conn);
    }
    if populated {
        tracing::warn!(path = %path.display(), layout, "the diagnostics store is of another layout: it is made again");
        drop(conn);
        remove_files(path)?;
        let (conn, _) = sql::open(path).context(sqlite("open"))?;
        sql::create(&conn, DIAGNOSTICS_LAYOUT).context(sqlite("create the schema"))?;
        return Ok(conn);
    }
    sql::create(&conn, DIAGNOSTICS_LAYOUT).context(sqlite("create the schema"))?;
    Ok(conn)
}

/// A body as JSON compressed with zstd at level 1.
fn encode(table: &'static str, value: &serde_json::Value) -> Result<Vec<u8>> {
    let json = serde_json::to_vec(value).context(crate::error::EncodeBodySnafu { table })?;
    zstd::bulk::compress(&json, 1).context(crate::error::CompressSnafu { table })
}

/// A body decoded, at most [`MAX_DIAGNOSTICS_BODY`] bytes; answers the value and its JSON's
/// length.
fn decode(table: &'static str, bytes: &[u8]) -> Result<(serde_json::Value, usize)> {
    let json = zstd::bulk::decompress(bytes, MAX_DIAGNOSTICS_BODY)
        .context(crate::error::DecompressSnafu { table })?;
    let value = serde_json::from_slice(&json).context(DecodeBodySnafu { table })?;
    Ok((value, json.len()))
}

impl DiagnosticsStore {
    /// Opens the store at `path` (made where absent, of another layout or unreadable) and
    /// starts its writer under `limits`.
    pub fn open(path: &Path, limits: DiagnosticsLimits) -> Result<DiagnosticsStore> {
        let writer_conn = open_connection(path)?;
        let (reader, _) = sql::open(path).context(sqlite("open a reader"))?;
        let (queue, received) = mpsc::sync_channel(DIAGNOSTICS_QUEUE);
        let writer = std::thread::Builder::new()
            .name("diagnostics-writer".to_owned())
            .spawn(move || write_loop(writer_conn, received, limits))
            .context(IoSnafu {
                what: "start the diagnostics writer",
                path: path.to_path_buf(),
            })?;
        Ok(DiagnosticsStore {
            path: path.to_path_buf(),
            queue,
            reader: Mutex::new(reader),
            dropped: AtomicU64::new(0),
            writer: Some(writer),
        })
    }

    /// The store's file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Hands a batch to the writer; `false` where the queue is full and the batch was dropped
    /// unconfirmed.
    pub fn offer(&self, batch: DiagnosticsBatch) -> bool {
        match self.queue.try_send(Message::Batch(batch)) {
            Ok(()) => true,
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
                false
            }
        }
    }

    /// The batches dropped for a full queue since the store opened.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Runs the retention now against `now_ms`, after what is queued.
    pub fn retain(&self, now_ms: i64) {
        let _ = self.queue.send(Message::Retain { now_ms });
    }

    /// Waits until everything queued before the call is written.
    pub fn flush(&self) {
        let (done, wait) = mpsc::sync_channel(1);
        if self.queue.send(Message::Flush(done)).is_ok() {
            let _ = wait.recv();
        }
    }

    /// Whether the store holds anything of `sandbox_id`.
    pub fn holds(&self, sandbox_id: &str) -> Result<bool> {
        sql::holds(&self.reader.lock(), sandbox_id).context(sqlite("read"))
    }

    /// The samples of `sandbox_id` whose guest time is within `[from_ms, to_ms]` and its sentry
    /// reports stored within it, oldest first, at most `limit` of each and
    /// [`MAX_READ_BYTES`] of decoded JSON in all; `truncated` where more matched.
    pub fn read(
        &self,
        sandbox_id: &str,
        from_ms: i64,
        to_ms: i64,
        limit: usize,
    ) -> Result<DiagnosticsRange> {
        let limit = limit.max(1);
        let most = i64::try_from(limit).unwrap_or(i64::MAX).saturating_add(1);
        let conn = self.reader.lock();
        let samples =
            sql::read_samples(&conn, sandbox_id, from_ms, to_ms, most).context(sqlite("read"))?;
        let sentries =
            sql::read_sentries(&conn, sandbox_id, from_ms, to_ms, most).context(sqlite("read"))?;
        drop(conn);
        let mut range = DiagnosticsRange {
            truncated: samples.len() > limit || sentries.len() > limit,
            ..DiagnosticsRange::default()
        };
        let mut bytes = 0usize;
        for sample in samples.into_iter().take(limit) {
            let (body, length) = decode("guest_samples", &sample.body)?;
            let instance: serde_json::Value =
                serde_json::from_str(&sample.instance).context(DecodeBodySnafu {
                    table: "guest_samples",
                })?;
            bytes = bytes.saturating_add(length + sample.instance.len());
            if bytes > MAX_READ_BYTES {
                range.truncated = true;
                return Ok(range);
            }
            range.samples.push(StoredSample {
                execution_id: sample.execution_id,
                stored_ms: sample.stored_ms,
                instance,
                body,
            });
        }
        for (stored_ms, body) in sentries.into_iter().take(limit) {
            let (body, length) = decode("sentry_reports", &body)?;
            bytes = bytes.saturating_add(length);
            if bytes > MAX_READ_BYTES {
                range.truncated = true;
                return Ok(range);
            }
            range.sentries.push(StoredSentry { stored_ms, body });
        }
        Ok(range)
    }
}

impl Drop for DiagnosticsStore {
    fn drop(&mut self) {
        // Closing the queue ends the writer once it wrote what is queued.
        let (closed, _) = mpsc::sync_channel(1);
        drop(std::mem::replace(&mut self.queue, closed));
        if let Some(writer) = self.writer.take()
            && writer.join().is_err()
        {
            tracing::error!("the diagnostics writer panicked");
        }
    }
}

/// The writer: everything pending in one transaction, then the retention when it is due.
fn write_loop(mut conn: Connection, received: Receiver<Message>, limits: DiagnosticsLimits) {
    let mut next_retention = Instant::now() + RETENTION_PERIOD;
    loop {
        let wait = next_retention.saturating_duration_since(Instant::now());
        let first = match received.recv_timeout(wait) {
            Ok(message) => Some(message),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let mut batches = Vec::new();
        let mut flushes = Vec::new();
        let mut retain_at = None;
        let mut take = |message: Message| match message {
            Message::Batch(batch) => batches.push(batch),
            Message::Retain { now_ms } => retain_at = Some(now_ms),
            Message::Flush(done) => flushes.push(done),
        };
        if let Some(message) = first {
            take(message);
        }
        while let Ok(message) = received.try_recv() {
            take(message);
        }
        if !batches.is_empty() {
            match write_batches(&mut conn, &batches, &limits) {
                Ok(()) => {
                    for batch in batches {
                        if let Some(confirm) = batch.confirm {
                            confirm();
                        }
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "a write of the diagnostics store failed: its batches stay unconfirmed");
                }
            }
        }
        if retain_at.is_some() || Instant::now() >= next_retention {
            let now = retain_at.unwrap_or_else(now_ms);
            if let Err(error) = retain(&conn, now, &limits) {
                tracing::warn!(%error, "the diagnostics store's retention failed");
            }
            next_retention = Instant::now() + RETENTION_PERIOD;
        }
        for done in flushes {
            let _ = done.send(());
        }
    }
}

fn write_batches(
    conn: &mut Connection,
    batches: &[DiagnosticsBatch],
    limits: &DiagnosticsLimits,
) -> Result<()> {
    let txn = conn.transaction().context(sqlite("begin"))?;
    let mut touched_samples = ahash::AHashSet::new();
    let mut touched_sentries = ahash::AHashSet::new();
    for batch in batches {
        for sample in &batch.samples {
            let body = encode("guest_samples", &sample.body)?;
            let instance =
                serde_json::to_string(&sample.instance).context(crate::error::EncodeBodySnafu {
                    table: "guest_samples",
                })?;
            sql::insert_sample(
                &txn,
                &sql::SampleInsert {
                    sandbox_id: &sample.sandbox_id,
                    execution_id: &sample.execution_id,
                    tenant_id: &sample.tenant_id,
                    guest_ms: sample.guest_ms,
                    seq: sample.seq,
                    event: sample.event,
                    stored_ms: sample.stored_ms,
                    instance: &instance,
                    body: &body,
                },
            )
            .context(sqlite("insert a sample"))?;
            touched_samples.insert((sample.sandbox_id.clone(), sample.event));
        }
        for sentry in &batch.sentries {
            let body = encode("sentry_reports", &sentry.body)?;
            sql::insert_sentry(
                &txn,
                &sentry.sandbox_id,
                &sentry.tenant_id,
                sentry.stored_ms,
                &body,
            )
            .context(sqlite("insert a sentry report"))?;
            touched_sentries.insert(sentry.sandbox_id.clone());
        }
    }
    for (sandbox, event) in &touched_samples {
        let keep = if *event {
            limits.keep_events
        } else {
            limits.keep_samples
        };
        sql::trim_samples(&txn, sandbox, *event, i64::from(keep.max(1)))
            .context(sqlite("trim samples"))?;
    }
    for sandbox in &touched_sentries {
        sql::trim_sentries(&txn, sandbox, i64::from(limits.keep_sentries.max(1)))
            .context(sqlite("trim sentry reports"))?;
    }
    txn.commit().context(sqlite("commit"))
}

/// Deletes what is past the retention, then the oldest while the store is above its bound.
fn retain(conn: &Connection, now_ms: i64, limits: &DiagnosticsLimits) -> Result<()> {
    let retention = i64::try_from(limits.retention.as_millis()).unwrap_or(i64::MAX);
    let before = now_ms.saturating_sub(retention);
    for _ in 0..RETENTION_STATEMENTS {
        let deleted =
            sql::delete_older(conn, before, RETENTION_BATCH).context(sqlite("expire rows"))?;
        if deleted == 0 {
            break;
        }
    }
    for _ in 0..RETENTION_STATEMENTS {
        if sql::used_bytes(conn).context(sqlite("measure"))? <= limits.max_bytes {
            break;
        }
        if sql::delete_oldest(conn, RETENTION_BATCH).context(sqlite("shed rows"))? == 0 {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "diagnostics.test.rs"]
mod tests;
