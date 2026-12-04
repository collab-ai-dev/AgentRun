//! OOM kills: the kernel logs each one to `/dev/kmsg`; the agent reads the log, marks the leader
//! of the killed PID while it is unreaped, and keeps a count and the latest 32 for the guest's
//! usage. Its memory guard's own kills join the same record.

use std::collections::VecDeque;

pub use agentrun_guest_wire::operations::{OomKill, OomScope};
use parking_lot::Mutex;

/// The kills a record keeps.
pub const KEPT: usize = 32;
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

/// The guest's OOM kills: a count and the latest kept.
#[derive(Debug, Default)]
pub struct OomRecord {
    inner: Mutex<(u64, VecDeque<OomKill>)>,
}

impl OomRecord {
    /// Records a kill.
    pub fn record(&self, kill: OomKill) {
        let mut inner = self.inner.lock();
        inner.0 += 1;
        inner.1.push_back(kill);
        while inner.1.len() > KEPT {
            inner.1.pop_front();
        }
    }

    /// The count and the latest kills, oldest first.
    pub fn snapshot(&self) -> (u64, Vec<OomKill>) {
        let inner = self.inner.lock();
        (inner.0, inner.1.iter().cloned().collect())
    }
}

#[cfg(test)]
#[path = "oom.test.rs"]
mod tests;
