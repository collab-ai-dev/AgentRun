//! The export server's connections: a guest's NFS and MOUNT calls on the export port of its
//! gateway, served by the worker itself, past every policy.
//!
//! Each connection reads record-marked calls of at most 8 KiB and has at most 4 in flight; each
//! call is answered on the blocking pool, where at most 4 reads run in the process and 2 for one
//! execution, so a guest that reads hard cannot starve the worker's flows nor another guest's
//! reads. A reply leaves with its record marker in one write; replies leave in the order they
//! are ready, which RPC over TCP allows (the xid pairs them). A record past its bound ends the
//! connection, as does the admission's retirement.

use std::sync::{Arc, RwLock};

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{Semaphore, mpsc};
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
/// The reads one execution runs at once.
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
    /// The bound of the execution's reads.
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
        let (mut reader, mut writer) = tokio::io::split(client);
        let (replies, mut ready) = mpsc::channel::<Vec<u8>>(CALLS_PER_CONNECTION);
        let writing = tokio::spawn(async move {
            while let Some(reply) = ready.recv().await {
                if writer.write_all(&reply).await.is_err() {
                    return;
                }
            }
            let _ = writer.shutdown().await;
        });
        let in_flight = Arc::new(Semaphore::new(CALLS_PER_CONNECTION));
        let mut records = RecordReader::default();
        let mut buffer = vec![0u8; READ_BYTES];
        'connection: loop {
            let read = match reader.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(read) => read,
            };
            records.push(&buffer[..read]);
            loop {
                let record = match records.next_record() {
                    Ok(Some(record)) => record,
                    Ok(None) => break,
                    Err(_) => break 'connection,
                };
                let Ok(permit) = Arc::clone(&in_flight).acquire_owned().await else {
                    break 'connection;
                };
                let service = Arc::clone(&self.service);
                let execution = Arc::clone(&self.execution_reads);
                let key = self.key.clone();
                let replies = replies.clone();
                tokio::spawn(async move {
                    let _permit = permit;
                    let (Ok(_execution), Ok(_process)) = (
                        execution.acquire_owned().await,
                        Arc::clone(&service.reads).acquire_owned().await,
                    ) else {
                        return;
                    };
                    let answered =
                        tokio::task::spawn_blocking(move || service.answer(&key, &record)).await;
                    if let Ok(Some(reply)) = answered {
                        let _ = replies.send(reply).await;
                    }
                });
            }
        }
        drop(replies);
        // The calls in flight finish and their replies leave before the writer ends.
        let _ = Arc::clone(&in_flight)
            .acquire_many_owned(CALLS_PER_CONNECTION as u32)
            .await;
        let _ = writing.await;
    }
}

#[cfg(test)]
#[path = "exports.test.rs"]
mod tests;
