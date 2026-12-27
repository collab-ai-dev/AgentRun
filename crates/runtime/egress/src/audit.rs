//! Egress audit: a record of each decision and each flow's end, never a payload.
//!
//! A flow queues its record in a bounded queue and goes on; one thread a worker appends JSON
//! lines to `<file>.<worker id>` (mode 0600), up to 1,024 records a write, renaming the file to
//! `.1` past the rotation size. A record that finds the queue full is dropped and counted. A
//! flow that is not audited builds no record.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::net::IpAddr;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::thread::JoinHandle;
use std::time::Duration;

use serde::{Serialize, Serializer};
use tokio::time::Instant;

use crate::metrics::{AuditOutcome, METRICS};

/// The most records one write appends.
pub const RECORDS_PER_WRITE: usize = 1_024;

/// What a record is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditEvent {
    /// A decision on a flow, a request or a DNS answer.
    Decision,
    /// A flow's or a request's end.
    End,
}

/// The protocol a record is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditProtocol {
    Tcp,
    Tls,
    Http,
    Dns,
    Udp,
    Icmp,
}

/// A decision's outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AuditDecision {
    Allow,
    Deny,
    /// The flow bound refused it (`reason` `capacity`).
    Limited,
}

/// Who and what a record is about: the fields every record of an admission carries.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AuditSubject {
    pub sandbox: String,
    pub tenant: String,
    pub run: u64,
    pub admission: u64,
    pub policy: String,
}

/// The subject of an admission's records, which share it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subject(pub Arc<AuditSubject>);

impl Serialize for Subject {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

/// One audit record. No field holds a payload. The writer's thread makes text of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct AuditRecord {
    pub event: AuditEvent,
    pub protocol: AuditProtocol,
    /// Joins one flow's records.
    pub flow: u64,
    #[serde(flatten)]
    pub subject: Subject,
    /// Unix milliseconds.
    pub time: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub decision: Option<AuditDecision>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ip: Option<IpAddr>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sni: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ech: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// The path without its query.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// At `full`, the request's header names.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub headers: Option<Vec<String>>,
    /// A DNS answer's addresses.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answers: Option<Vec<IpAddr>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes_up: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bytes_down: Option<u64>,
    /// Milliseconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<u64>,
}

impl AuditRecord {
    /// A record of `event` with only its subject.
    pub fn new(
        event: AuditEvent,
        protocol: AuditProtocol,
        flow: u64,
        subject: Subject,
        time: i64,
    ) -> Self {
        AuditRecord {
            event,
            protocol,
            flow,
            subject,
            time,
            decision: None,
            reason: None,
            ip: None,
            port: None,
            name: None,
            sni: None,
            ech: None,
            method: None,
            path: None,
            headers: None,
            answers: None,
            status: None,
            bytes_up: None,
            bytes_down: None,
            duration: None,
        }
    }
}

/// The path of a worker's audit file.
pub fn audit_path(file: &Path, worker: &str) -> PathBuf {
    let mut name = file.as_os_str().to_owned();
    name.push(".");
    name.push(worker);
    PathBuf::from(name)
}

/// The audit's queue and its writer thread.
#[derive(Debug)]
pub struct AuditLog {
    queue: Option<SyncSender<AuditRecord>>,
    writer: Option<JoinHandle<()>>,
}

impl AuditLog {
    /// Opens `<file>.<worker>` and starts its writer, with a queue of `queue_records`.
    pub fn open(
        file: &Path,
        worker: &str,
        rotate_bytes: u64,
        queue_records: usize,
    ) -> io::Result<Self> {
        let path = audit_path(file, worker);
        let output = open_append(&path)?;
        let size = output.metadata()?.len();
        let (queue, records) = sync_channel(queue_records.max(1));
        let writer = std::thread::Builder::new()
            .name("egress-audit".into())
            .spawn(move || {
                write_loop(
                    records,
                    Output {
                        path,
                        file: output,
                        size,
                        rotate_bytes,
                        torn: false,
                    },
                )
            })?;
        Ok(AuditLog {
            queue: Some(queue),
            writer: Some(writer),
        })
    }

    /// Queues `record`; a full queue drops it and counts it.
    pub fn record(&self, record: AuditRecord) {
        let Some(queue) = &self.queue else { return };
        match queue.try_send(record) {
            Ok(()) => {}
            Err(TrySendError::Full(_) | TrySendError::Disconnected(_)) => {
                METRICS
                    .audit_records_total
                    .with(AuditOutcome::QueueFull)
                    .inc();
            }
        }
    }

    /// Stops the writer once it wrote what is queued.
    pub fn close(mut self) {
        self.queue.take();
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

impl Drop for AuditLog {
    fn drop(&mut self) {
        self.queue.take();
        if let Some(writer) = self.writer.take() {
            let _ = writer.join();
        }
    }
}

fn open_append(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)
}

/// How often the log says that the audit's file takes nothing.
const TELL_EVERY: Duration = Duration::from_secs(60);

struct Output {
    path: PathBuf,
    file: File,
    size: u64,
    rotate_bytes: u64,
    /// A write failed, maybe within a line: the next one begins a line of its own.
    torn: bool,
}

impl Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        if self.size > 0 && self.size + bytes.len() as u64 > self.rotate_bytes {
            let mut rotated = self.path.as_os_str().to_owned();
            rotated.push(".1");
            match std::fs::rename(&self.path, PathBuf::from(rotated)) {
                Ok(()) => {}
                // Somebody else took the file away, or no new one was begun after the last rename.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            self.file = open_append(&self.path)?;
            self.size = 0;
            self.torn = false;
        }
        if self.torn {
            self.file.write_all(b"\n")?;
        }
        self.torn = true;
        self.file.write_all(bytes)?;
        self.torn = false;
        self.size += bytes.len() as u64;
        Ok(())
    }
}

fn write_loop(records: Receiver<AuditRecord>, mut output: Output) {
    let mut batch = Vec::with_capacity(64 * 1024);
    let mut told: Option<std::time::Instant> = None;
    while let Ok(first) = records.recv() {
        batch.clear();
        let mut count = 0;
        let mut next = Some(first);
        while let Some(record) = next.take() {
            if serde_json::to_writer(&mut batch, &record).is_ok() {
                batch.push(b'\n');
                count += 1;
            }
            if count < RECORDS_PER_WRITE {
                next = records.try_recv().ok();
            }
        }
        match output.write(&batch) {
            Ok(()) => METRICS
                .audit_records_total
                .with(AuditOutcome::Written)
                .add(count as u64),
            Err(error) => {
                METRICS
                    .audit_records_total
                    .with(AuditOutcome::WriteFailed)
                    .add(count as u64);
                if told.is_none_or(|told| told.elapsed() >= TELL_EVERY) {
                    told = Some(std::time::Instant::now());
                    tracing::error!(%error, path = %output.path.display(), "the audit file takes nothing: its records are lost");
                }
            }
        }
    }
}

/// The denial log's bound of one admission: a bucket of 20 refilled at 10 a second. A
/// held-back denial is counted, and the next written line carries the count.
#[derive(Debug)]
pub struct DenialLog {
    tokens: f64,
    last: Instant,
    held_back: u64,
}

/// The denial log's burst.
pub const DENIAL_BURST: f64 = 20.0;
/// The denial log's refill a second.
pub const DENIAL_REFILL: f64 = 10.0;

impl DenialLog {
    /// A full bucket at `now`.
    pub fn new(now: Instant) -> Self {
        DenialLog {
            tokens: DENIAL_BURST,
            last: now,
            held_back: 0,
        }
    }

    /// Whether a denial at `now` is written: `Some(held back before it)`, or `None` (held back).
    pub fn admit(&mut self, now: Instant) -> Option<u64> {
        let elapsed = now.saturating_duration_since(self.last);
        self.last = now;
        self.tokens = (self.tokens + elapsed.as_secs_f64() * DENIAL_REFILL).min(DENIAL_BURST);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            Some(std::mem::take(&mut self.held_back))
        } else {
            self.held_back += 1;
            None
        }
    }
}

/// The refill interval of one token, for tests and callers that sleep.
pub const DENIAL_TOKEN: Duration = Duration::from_millis(100);

#[cfg(test)]
#[path = "audit.test.rs"]
mod tests;
