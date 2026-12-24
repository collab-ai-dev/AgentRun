//! The audit file: one JSON line for each event, written by a thread of its own, so nobody who
//! records one waits for a disk.

use std::fs::{File, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use agentrun_metrics::{Counter, Descriptor};
use serde::Serialize;
use snafu::ResultExt;

use crate::error::{AuditFileSnafu, Error};
use crate::lossy::{LOSSY_QUEUE_EVENTS, LossyWriter};

/// The size at which an audit file is set aside and a new one begun.
pub const AUDIT_ROTATE_BYTES: u64 = 128 << 20;

/// The audit files that are kept, the one being written included.
pub const AUDIT_FILES_KEPT: u32 = 8;

/// `agentrun_audit_events_dropped_total`: events that found the queue to the file full, and those
/// of a write that failed.
pub static AUDIT_EVENTS_DROPPED: Counter = Counter::new(Descriptor::new(
    "agentrun_audit_events_dropped_total",
    "Audit events lost: the queue to the file was full, or the file took no write",
));

/// An audit file that is open.
#[derive(Debug)]
pub struct AuditLog {
    writer: LossyWriter,
}

impl AuditLog {
    /// Opens `file`, mode 0600, to append to it.
    pub fn open(file: &Path) -> Result<Self, Error> {
        let sink = Rotated::open(file, AUDIT_ROTATE_BYTES, AUDIT_FILES_KEPT)
            .context(AuditFileSnafu { path: file })?;
        Self::over(sink, LOSSY_QUEUE_EVENTS)
    }

    /// Writes to `sink` through a queue of `events`.
    pub fn over(sink: impl Write + Send + 'static, events: usize) -> Result<Self, Error> {
        let writer = LossyWriter::new(sink, events, &AUDIT_EVENTS_DROPPED)?;
        Ok(AuditLog { writer })
    }

    /// Records `event` as one line. It never waits: a queue that is full drops the event and
    /// counts it.
    pub fn record(&self, event: &impl Serialize) {
        let Ok(mut line) = serde_json::to_vec(event) else {
            AUDIT_EVENTS_DROPPED.inc();
            return;
        };
        line.push(b'\n');
        self.writer.enqueue(&line);
    }

    /// Writes what is queued and closes the file. What is recorded afterwards is lost and counted.
    pub fn stop(&self) {
        self.writer.stop();
    }
}

/// A file that is set aside when it is full: `<file>` becomes `<file>.1`, that `<file>.2`.
#[derive(Debug)]
struct Rotated {
    path: PathBuf,
    file: File,
    size: u64,
    rotate_bytes: u64,
    kept: u32,
    /// Whether the last write failed: the first of a run is logged.
    failing: bool,
}

impl Rotated {
    fn open(path: &Path, rotate_bytes: u64, kept: u32) -> io::Result<Self> {
        let file = append_to(path)?;
        Ok(Rotated {
            path: path.to_owned(),
            size: file.metadata()?.len(),
            file,
            rotate_bytes,
            kept,
            failing: false,
        })
    }

    fn aside(&self, n: u32) -> PathBuf {
        let mut name = self.path.clone().into_os_string();
        if n > 0 {
            name.push(format!(".{n}"));
        }
        PathBuf::from(name)
    }

    fn append(&mut self, lines: &[u8]) -> io::Result<()> {
        if self.size > 0 && self.size + lines.len() as u64 > self.rotate_bytes {
            for n in (0..self.kept.saturating_sub(1)).rev() {
                match std::fs::rename(self.aside(n), self.aside(n + 1)) {
                    Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                    _ => {}
                }
            }
            self.file = append_to(&self.path)?;
            self.size = 0;
        }
        self.file.write_all(lines)?;
        self.size += lines.len() as u64;
        Ok(())
    }
}

fn append_to(path: &Path) -> io::Result<File> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)
}

impl Write for Rotated {
    /// Takes whole lines, as the queue's thread hands them over. A write that fails loses them:
    /// the thread goes on, and so do those who record.
    fn write(&mut self, lines: &[u8]) -> io::Result<usize> {
        match self.append(lines) {
            Ok(()) => self.failing = false,
            Err(error) => {
                let lost = lines.iter().filter(|byte| **byte == b'\n').count();
                AUDIT_EVENTS_DROPPED.add(lost as u64);
                if !std::mem::replace(&mut self.failing, true) {
                    tracing::error!(path = %self.path.display(), %error, "the audit file takes no write");
                }
            }
        }
        Ok(lines.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
#[path = "audit.test.rs"]
mod tests;
