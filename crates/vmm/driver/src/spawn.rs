//! The wait for a new VMM's API socket, and what a failed wait records.
//!
//! The wait polls a connect at 50 µs, doubling to 2 ms, until the deadline; a process that exits
//! fails the wait at once with its status. (On Linux the backend also wakes the wait with the
//! process's pidfd and an inotify watch of the socket's directory; the schedule here is the
//! fallback for a socket that exists but refuses connections.) A failed wait answers
//! `not_applied`, retryable after the time waited.

use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::error::{DriverError, Result};
use crate::exit::ExitStatus;
use crate::pool::spawn_wait_failed;

/// The first poll interval.
pub const POLL_FIRST: Duration = Duration::from_micros(50);
/// The longest poll interval.
pub const POLL_MAX: Duration = Duration::from_millis(2);

/// The poll intervals of a spawn wait: 50 µs, doubling to 2 ms.
#[derive(Clone, Copy, Debug)]
pub struct PollSchedule {
    next: Duration,
}

impl Default for PollSchedule {
    fn default() -> Self {
        PollSchedule { next: POLL_FIRST }
    }
}

impl Iterator for PollSchedule {
    type Item = Duration;

    fn next(&mut self) -> Option<Duration> {
        let current = self.next;
        self.next = (current * 2).min(POLL_MAX);
        Some(current)
    }
}

/// Waits until the API socket at `path` accepts a connection, the process exits (`exited`
/// answers its status), or `bound` passes since `started`.
pub fn wait_for_api_socket(
    path: &Path,
    started: Instant,
    bound: Duration,
    mut exited: impl FnMut() -> Option<ExitStatus>,
) -> Result<UnixStream> {
    let deadline = started.checked_add(bound).unwrap_or(started);
    let mut schedule = PollSchedule::default();
    loop {
        if let Ok(stream) = UnixStream::connect(path) {
            return Ok(stream);
        }
        if let Some(status) = exited() {
            return Err(spawn_wait_failed(
                started.elapsed(),
                format!("the VMM {status} before its socket listened"),
            ));
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(spawn_wait_failed(
                started.elapsed(),
                format!("the socket did not listen within {} ms", bound.as_millis()),
            ));
        }
        let pause = schedule.next().unwrap_or(POLL_MAX);
        std::thread::sleep(pause.min(deadline - now));
    }
}

/// The most bytes read of each diagnostic file.
pub const DIAGNOSTIC_READ_BYTES: u64 = 512;
/// The most threads whose state and stack a failed wait records.
pub const DIAGNOSTIC_THREADS: usize = 8;
/// How much of the VMM's log a failed wait records.
pub const DIAGNOSTIC_LOG_BYTES: u64 = 2 << 10;

/// What a failed spawn wait records: each entry a source and what it read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SpawnDiagnostics {
    pub entries: Vec<(String, String)>,
}

impl SpawnDiagnostics {
    /// One line of every entry, for a single log record.
    pub fn render(&self) -> String {
        let mut out = String::new();
        for (source, text) in &self.entries {
            if !out.is_empty() {
                out.push_str("; ");
            }
            out.push_str(source);
            out.push('=');
            out.push_str(text.trim());
        }
        out
    }

    /// Reads the process's `stat`, `wchan`, `schedstat` and `status`, the states and stacks of up
    /// to 8 threads, the leaf's `cpu.stat` and `memory.events`, the host's pressure and the end
    /// of the VMM's log, each read bounded.
    #[cfg(target_os = "linux")]
    pub fn collect(pid: u32, leaf: Option<&Path>, log: Option<&Path>) -> Self {
        use std::path::PathBuf;

        let mut out = SpawnDiagnostics::default();
        let proc_dir = PathBuf::from(format!("/proc/{pid}"));
        for name in ["stat", "wchan", "schedstat", "status"] {
            out.read(
                &format!("proc.{name}"),
                &proc_dir.join(name),
                DIAGNOSTIC_READ_BYTES,
            );
        }
        if let Ok(tasks) = std::fs::read_dir(proc_dir.join("task")) {
            for task in tasks.flatten().take(DIAGNOSTIC_THREADS) {
                let tid = task.file_name().to_string_lossy().into_owned();
                out.read(
                    &format!("task.{tid}.stat"),
                    &task.path().join("stat"),
                    DIAGNOSTIC_READ_BYTES,
                );
                out.read(
                    &format!("task.{tid}.stack"),
                    &task.path().join("stack"),
                    DIAGNOSTIC_READ_BYTES,
                );
            }
        }
        if let Some(leaf) = leaf {
            out.read(
                "leaf.cpu.stat",
                &leaf.join("cpu.stat"),
                DIAGNOSTIC_READ_BYTES,
            );
            out.read(
                "leaf.memory.events",
                &leaf.join("memory.events"),
                DIAGNOSTIC_READ_BYTES,
            );
        }
        for resource in ["cpu", "memory", "io"] {
            out.read(
                &format!("pressure.{resource}"),
                Path::new(&format!("/proc/pressure/{resource}")),
                DIAGNOSTIC_READ_BYTES,
            );
        }
        if let Some(log) = log {
            out.read("vmm.log", log, DIAGNOSTIC_LOG_BYTES);
        }
        out
    }

    /// Off Linux there is no `/proc` or cgroup to read: only the log's end.
    #[cfg(not(target_os = "linux"))]
    pub fn collect(pid: u32, leaf: Option<&Path>, log: Option<&Path>) -> Self {
        let _ = (pid, leaf);
        let mut out = SpawnDiagnostics::default();
        if let Some(log) = log {
            out.read("vmm.log", log, DIAGNOSTIC_LOG_BYTES);
        }
        out
    }

    fn read(&mut self, source: &str, path: &Path, max: u64) {
        if let Ok(text) = crate::vmm_log::read_tail(path, max)
            && !text.is_empty()
        {
            self.entries.push((source.to_string(), text));
        }
    }
}

/// A failed wait's error with its diagnostics in the reason.
pub fn spawn_wait_error(error: DriverError, diagnostics: &SpawnDiagnostics) -> DriverError {
    match error {
        DriverError::Failed {
            operation,
            disposition,
            reason,
            retry_after,
            location,
        } => DriverError::Failed {
            operation,
            disposition,
            reason: format!("{reason} [{}]", diagnostics.render()),
            retry_after,
            location,
        },
        other => other,
    }
}

#[cfg(test)]
#[path = "spawn.test.rs"]
mod tests;
