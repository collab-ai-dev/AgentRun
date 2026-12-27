//! The export server's connections: a guest's NFS and MOUNT calls on the export port of its
//! gateway, served by the worker itself, past every policy.
//!
//! Each connection reads record-marked calls of at most 8 KiB and has at most 4 in flight; each
//! call is answered on the blocking pool, where at most 4 reads run in the process, so a guest
//! that reads hard cannot starve the worker's flows. One execution has at most 2 calls that read
//! or whose reply is not written yet: a guest that takes no reply holds up its own reads and
//! nobody else's, and no more than 2 replies of it exist. A reply leaves with its record marker
//! in one write; replies leave in the order they are ready, which RPC over TCP allows (the xid
//! pairs them). A record past its bound ends the connection, as does the admission's retirement;
//! the calls and their replies end with it.

use std::sync::{Arc, RwLock};

use futures_util::stream::{FuturesUnordered, StreamExt};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::Semaphore;
use tokio_util::sync::CancellationToken;

use crate::admission::AdmissionKey;
use crate::export::ExportTables;
use crate::images::TableImages;
use crate::nfs::ExportServer;
use crate::rpc::{RecordReader, denied, parse_call};

/// The calls of one connection in flight.
pub const CALLS_PER_CONNECTION: usize = 4;
/// The reads the process runs at once.
pub const READS_PER_PROCESS: usize = 4;
/// The calls of one execution that read, or whose reply its guest did not take yet.
pub const READS_PER_EXECUTION: usize = 2;

/// The bytes one socket read takes.
const READ_BYTES: usize = 16 * 1024;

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
        match parse_call(record) {
            Ok(call) => {
                let tables = self.read();
                let images = TableImages::new(&tables);
                Some(ExportServer::new(&tables, key, &images).dispatch(&call))
            }
            Err(refusal) => denied(refusal),
        }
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
    /// Serves `client` until it closes, breaks a bound, or the connection is cut.
    pub async fn serve<C>(self, client: C)
    where
        C: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let cut = self.cut.clone();
        tokio::select! {
            () = self.run(client) => {}
            () = cut.cancelled() => {}
        }
    }

    async fn run<C>(self, client: C)
    where
        C: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let (mut reader, writer) = tokio::io::split(client);
        let writer = tokio::sync::Mutex::new(writer);
        // The calls are this future's own: whoever drops it drops them, their replies and the
        // socket.
        let mut calls = FuturesUnordered::new();
        let mut records = RecordReader::default();
        let mut buffer = vec![0u8; READ_BYTES];
        'connection: loop {
            while calls.len() < CALLS_PER_CONNECTION {
                match records.next_record() {
                    Ok(Some(record)) => calls.push(self.call(record, &writer)),
                    Ok(None) => break,
                    Err(_) => break 'connection,
                }
            }
            tokio::select! {
                read = reader.read(&mut buffer), if calls.len() < CALLS_PER_CONNECTION => {
                    match read {
                        Ok(0) | Err(_) => break,
                        Ok(read) => records.push(&buffer[..read]),
                    }
                }
                Some(()) = calls.next(), if !calls.is_empty() => {}
            }
        }
        // The calls that were read are answered before the connection ends.
        while calls.next().await.is_some() {}
        let _ = writer.lock().await.shutdown().await;
    }

    /// Answers one call and writes its reply.
    async fn call<W>(&self, record: Vec<u8>, writer: &tokio::sync::Mutex<W>)
    where
        W: AsyncWrite + Unpin,
    {
        // The execution's place first: one that waits for its own guest holds none of the
        // process's.
        let (Ok(execution), Ok(process)) = (
            Arc::clone(&self.execution_reads).acquire_owned().await,
            Arc::clone(&self.service.reads).acquire_owned().await,
        ) else {
            return;
        };
        let (service, key) = (Arc::clone(&self.service), self.key.clone());
        let answered = tokio::task::spawn_blocking(move || {
            let reply = service.answer(&key, &record);
            // The process's place is the read's, which goes on where the connection is dropped;
            // the execution's is the reply's.
            drop(process);
            (reply, execution)
        })
        .await;
        if let Ok((Some(reply), _execution)) = answered {
            let _ = writer.lock().await.write_all(&reply).await;
        }
    }
}

#[cfg(test)]
#[path = "exports.test.rs"]
mod tests;
