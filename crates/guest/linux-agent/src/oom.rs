//! OOM kills: the kernel logs each one to `/dev/kmsg`; the agent reads the log, and keeps a count
//! and the latest 32 for the guest's usage. Its memory guard's own kills join the same record.
//!
//! The log is read when it has something, and by the end of every leader that SIGKILL ended: the
//! kernel sends the signal before it writes the line, and the line may be read after the end is
//! seen. An end asks the record before it is told, while the leader is unreaped and its PID is no
//! other process's.

use std::collections::VecDeque;
use std::io::{ErrorKind, Read as _};
use std::time::{Duration, Instant};

pub use agentrun_guest_wire::operations::{OomKill, OomScope};
use parking_lot::Mutex;

/// The kills a record keeps.
pub const KEPT: usize = 32;
/// The log records one catch-up reads at most: a log that is written without an end holds no
/// process's end.
const CATCH_UP_MOST: usize = 4096;
/// The longest record of the kernel's log.
const LOG_RECORD_MAX: usize = 8192;
/// The longest command name kept, in characters.
pub const COMMAND_MAX: usize = 64;

/// Parses one `/dev/kmsg` record (`<prio>,<seq>,<time>,<flags>;<message>`) or a bare message:
/// a kill, or `None`.
pub fn parse_kill(record: &str, at_unix_ms: u64) -> Option<OomKill> {
    let message = record
        .split_once(';')
        .map_or(record, |(_, message)| message);
    let message = message.lines().next()?;
    let (before, after) = message.split_once("Killed process ")?;
    let scope = if before.contains("Memory cgroup out of memory") {
        OomScope::Cgroup
    } else {
        OomScope::Guest
    };
    let (pid, rest) = after.split_once(' ')?;
    let pid: u32 = pid.parse().ok()?;
    let rest = rest.strip_prefix('(')?;
    let close = rest.rfind(')')?;
    let process: String = rest[..close].chars().take(COMMAND_MAX).collect();
    let field = |name: &str| -> Option<u64> {
        let start = rest.find(name)? + name.len();
        let digits: String = rest[start..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        digits.parse().ok()
    };
    let rss_kib = [field("anon-rss:"), field("file-rss:"), field("shmem-rss:")];
    let rss_bytes = rss_kib
        .iter()
        .any(Option::is_some)
        .then(|| rss_kib.iter().flatten().sum::<u64>() * 1024);
    Some(OomKill {
        pid: u64::from(pid),
        process,
        at_unix_ms,
        scope,
        rss_bytes,
    })
}

/// The guest's OOM kills: a count and the latest kept, each with when it was recorded.
#[derive(Debug, Default)]
pub struct OomRecord {
    inner: Mutex<(u64, VecDeque<(OomKill, Instant)>)>,
    log: Option<Mutex<std::fs::File>>,
}

impl OomRecord {
    /// A record of what `log` tells: a descriptor that does not block and gives one log record to
    /// a read.
    pub fn reading(log: std::fs::File) -> OomRecord {
        OomRecord {
            log: Some(Mutex::new(log)),
            ..OomRecord::default()
        }
    }

    /// Records the kills that the kernel's log told since it was last read. Answers whether the
    /// log was read to its end.
    pub fn catch_up(&self) -> bool {
        let Some(log) = &self.log else {
            return true;
        };
        // Who comes second waits for the first: what that one read is recorded by then.
        let mut log = log.lock();
        let mut record = [0u8; LOG_RECORD_MAX];
        for _ in 0..CATCH_UP_MOST {
            match log.read(&mut record) {
                Ok(0) => return true,
                Ok(read) => {
                    let text = String::from_utf8_lossy(&record[..read]);
                    if let Some(kill) = parse_kill(&text, crate::unix_ms()) {
                        self.record(kill);
                    }
                }
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                // Records overwritten before they were read: the next read gives the oldest left.
                Err(error) if error.raw_os_error() == Some(libc::EPIPE) => {}
                // Its end, or a log that cannot be read.
                Err(_) => return true,
            }
        }
        false
    }

    /// Whether a kill of `pid` was recorded since `born`, the start of the process that has it.
    pub fn killed_since(&self, pid: u32, born: Instant) -> bool {
        let inner = self.inner.lock();
        (inner.1.iter()).any(|(kill, at)| kill.pid == u64::from(pid) && *at >= born)
    }

    /// Records a kill; answers whether it is one of its own. The kernel and the guard may end the
    /// same process at the same moment: that is one kill, the one recorded first.
    pub fn record(&self, kill: OomKill) -> bool {
        let mut inner = self.inner.lock();
        let recorded = |(kept, at): &(OomKill, Instant)| {
            kept.pid == kill.pid && at.elapsed() < crate::guard::EXIT_WAIT
        };
        if inner.1.iter().any(recorded) {
            return false;
        }
        inner.0 += 1;
        inner.1.push_back((kill, Instant::now()));
        while inner.1.len() > KEPT {
            inner.1.pop_front();
        }
        true
    }

    /// The process killed last, by the kernel or the guard, where that is less than `within` ago.
    pub fn killed_within(&self, within: Duration) -> Option<u32> {
        let inner = self.inner.lock();
        let (kill, at) = inner.1.back()?;
        (at.elapsed() < within)
            .then(|| u32::try_from(kill.pid).ok())
            .flatten()
    }

    /// The count and the latest kills, oldest first.
    pub fn snapshot(&self) -> (u64, Vec<OomKill>) {
        let inner = self.inner.lock();
        let kept = inner.1.iter().map(|(kill, _)| kill.clone());
        (inner.0, kept.collect())
    }
}

#[cfg(test)]
#[path = "oom.test.rs"]
mod tests;
