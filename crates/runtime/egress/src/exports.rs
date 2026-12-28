//! The export server's connections: a guest's NFS and MOUNT calls on the export port of its
//! gateway, served by the worker itself, past every policy.
//!
//! Each connection reads record-marked calls of at most 8 KiB and has at most 4 in flight. A call
//! whose answer is short and in the host's memory is answered at once, on the thread of the
//! worker's flows, which have their turn after 8 of them in a row; every other call is answered on
//! the blocking pool, where at most 4 reads run in the process. So a guest that reads hard cannot
//! starve the worker's flows. One execution has at most 2 calls that read
//! or whose reply is not written yet: a guest that takes no reply holds up its own reads and
//! nobody else's, and no more than 2 replies of it exist. A reply leaves with its record marker
//! in one write; replies leave in the order they are ready, which RPC over TCP allows (the xid
//! pairs them). A connection whose guest takes nothing of a reply for 30 s ends, as does one with
//! a record past its bound, and as every one does at the admission's retirement; the calls and
//! their replies end with it. The guest's client connects again and repeats what it asked.
//!
//! A call reads the table that is served when it comes, and no image is read while the tables are
//! held: an admission that is made or ended meanwhile, which changes them, waits for no disk.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};

use futures_util::stream::{FuturesUnordered, StreamExt};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crate::admission::AdmissionKey;
use crate::export::ExportTables;
use crate::images::TableImages;
use crate::metrics::METRICS;
use crate::nfs::{ExportServer, procedure_of};
use crate::relay::{Broken, Moved};
use crate::rpc::{RecordReader, denied, parse_call};

/// The calls of one connection in flight.
pub const CALLS_PER_CONNECTION: usize = 4;
/// The reads the process runs at once.
pub const READS_PER_PROCESS: usize = 4;
/// The calls of one execution that read, or whose reply its guest did not take yet.
pub const READS_PER_EXECUTION: usize = 2;

/// The answers from the host's memory that a connection gives on the worker's thread before
/// another flow has its turn.
const HELD_IN_A_ROW: u32 = 8;

/// How long a guest may take nothing of a reply before its connection ends.
pub const REPLY_STALL: Duration = Duration::from_secs(30);

/// The worker's export server: the tables, and the bound of the process's reads.
#[derive(Debug)]
pub struct ExportService {
    /// The images and every admission's table.
    pub tables: RwLock<ExportTables>,
    reads: Arc<Semaphore>,
}

impl Default for ExportService {
    fn default() -> Self {
        ExportService {
            tables: RwLock::new(ExportTables::default()),
            reads: Arc::new(Semaphore::new(READS_PER_PROCESS)),
        }
    }
}

impl ExportService {
    /// A service holding nothing.
    pub fn new() -> Arc<Self> {
        Arc::new(ExportService::default())
    }

    /// Reads the tables; a poisoned lock is read as it stands, since each change is whole.
    pub fn read(&self) -> std::sync::RwLockReadGuard<'_, ExportTables> {
        self.tables
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Writes the tables.
    pub fn write(&self) -> std::sync::RwLockWriteGuard<'_, ExportTables> {
        self.tables
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Answers one call record of the admission `key`: the record-marked reply, or none for a
    /// record that names no call.
    pub fn answer(&self, key: &AdmissionKey, record: &[u8]) -> Option<Vec<u8>> {
        self.answer_since(key, record, Instant::now())
    }

    /// [`ExportService::answer`] of a call that came at `asked`.
    fn answer_since(&self, key: &AdmissionKey, record: &[u8], asked: Instant) -> Option<Vec<u8>> {
        match parse_call(record) {
            Ok(call) => {
                let table = self.read().table(key);
                let images = TableImages::new(&table);
                let reply = ExportServer::new(&table, &images).dispatch(&call);
                let series = METRICS.export_call_seconds.with(procedure_of(&call));
                series.observe_duration(asked.elapsed());
                Some(reply)
            }
            Err(refusal) => denied(refusal),
        }
    }

    /// The reply to a call that came at `asked`, where the host's memory holds what it reads and
    /// it takes no longer than a hand-over to another thread: it waits for nothing.
    fn answer_held(&self, key: &AdmissionKey, record: &[u8], asked: Instant) -> Option<Vec<u8>> {
        let call = parse_call(record).ok()?;
        let table = self.read().table(key);
        let missed = AtomicBool::new(false);
        let images = TableImages::held(&table, &missed);
        let reply = ExportServer::new(&table, &images).dispatch(&call);
        if missed.into_inner() {
            return None;
        }
        let series = METRICS.export_call_seconds.with(procedure_of(&call));
        series.observe_duration(asked.elapsed());
        Some(reply)
    }
}

/// What one export connection is served for.
#[derive(Clone, Debug)]
pub struct ExportConnection {
    /// The service.
    pub service: Arc<ExportService>,
    /// The admission whose table answers.
    pub key: AdmissionKey,
    /// The bound of the execution's reads and of its replies on the way.
    pub execution_reads: Arc<Semaphore>,
    /// Ends the connection.
    pub cut: CancellationToken,
}

impl ExportConnection {
    /// Serves `client` until it closes, breaks a bound, or the connection is cut, and counts in
    /// `moved` what it sent and took. The error says how the connection broke.
    pub async fn serve<C>(self, client: C, moved: &Moved) -> Result<(), Broken>
    where
        C: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let cut = self.cut.clone();
        tokio::select! {
            served = self.run(client, moved) => served,
            () = cut.cancelled() => Err(Broken::Cut),
        }
    }

    async fn run<C>(self, client: C, moved: &Moved) -> Result<(), Broken>
    where
        C: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let (mut reader, writer) = tokio::io::split(client);
        let writer = tokio::sync::Mutex::new(writer);
        // The calls are this future's own: whoever drops it drops them, their replies and the
        // socket.
        let held = AtomicU32::new(0);
        let mut calls = FuturesUnordered::new();
        let mut records = RecordReader::default();
        'connection: loop {
            if held.load(Ordering::Relaxed) >= HELD_IN_A_ROW {
                held.store(0, Ordering::Relaxed);
                tokio::task::yield_now().await;
            }
            while calls.len() < CALLS_PER_CONNECTION {
                match records.next_record() {
                    Ok(Some(record)) => calls.push(self.call(record, &writer, &held, moved)),
                    Ok(None) => break,
                    Err(_) => break 'connection,
                }
            }
            tokio::select! {
                read = reader.read_buf(records.room()), if calls.len() < CALLS_PER_CONNECTION => {
                    match read {
                        Ok(count) if count > 0 => moved.up.fetch_add(count as u64, Ordering::Relaxed),
                        _ => break,
                    };
                }
                Some(taken) = calls.next(), if !calls.is_empty() => taken?,
            }
        }
        // The calls that were read are answered before the connection ends.
        while let Some(taken) = calls.next().await {
            taken?;
        }
        let _ = writer.lock().await.shutdown().await;
        Ok(())
    }

    /// Answers one call and writes its reply; the error ends the connection.
    async fn call<W>(
        &self,
        record: Vec<u8>,
        writer: &tokio::sync::Mutex<W>,
        held: &AtomicU32,
        moved: &Moved,
    ) -> Result<(), Broken>
    where
        W: AsyncWrite + Unpin,
    {
        let asked = Instant::now();
        // The execution's place first: one that waits for its own guest holds none of the
        // process's.
        let Ok(execution) = Arc::clone(&self.execution_reads).acquire_owned().await else {
            return Err(Broken::Reset);
        };
        // An answer that is in memory takes less than its way to another thread and back.
        let waited = asked.elapsed();
        if let Some(reply) = self.service.answer_held(&self.key, &record, asked) {
            METRICS.export_wait_seconds.observe_duration(waited);
            held.fetch_add(1, Ordering::Relaxed);
            return write_reply(&mut *writer.lock().await, &reply, REPLY_STALL, moved).await;
        }
        let Ok(process) = Arc::clone(&self.service.reads).acquire_owned().await else {
            return Err(Broken::Reset);
        };
        METRICS
            .export_wait_seconds
            .observe_duration(asked.elapsed());
        let (service, key) = (Arc::clone(&self.service), self.key.clone());
        let answered = tokio::task::spawn_blocking(move || {
            let reply = service.answer_since(&key, &record, asked);
            // The process's place is the read's, which goes on where the connection is dropped;
            // the execution's is the reply's.
            drop(process);
            (reply, execution)
        })
        .await;
        match answered {
            Ok((Some(reply), _execution)) => {
                write_reply(&mut *writer.lock().await, &reply, REPLY_STALL, moved).await
            }
            Ok((None, _)) => Ok(()),
            Err(_) => Err(Broken::Reset),
        }
    }
}

/// Writes `reply` to its guest. One that takes a part goes on for as long as the next part takes
/// less than `stall`.
async fn write_reply<W>(
    writer: &mut W,
    reply: &[u8],
    stall: Duration,
    moved: &Moved,
) -> Result<(), Broken>
where
    W: AsyncWrite + Unpin,
{
    let mut left = reply;
    while !left.is_empty() {
        match tokio::time::timeout(stall, writer.write(left)).await {
            Ok(Ok(written)) if written > 0 => {
                moved.down.fetch_add(written as u64, Ordering::Relaxed);
                left = &left[written..];
            }
            Ok(_) => return Err(Broken::Reset),
            Err(_) => return Err(Broken::Stalled),
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "exports.test.rs"]
mod tests;
