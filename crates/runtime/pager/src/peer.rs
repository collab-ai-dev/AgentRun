//! The VMM the pager serves: who it must be, and the names its socket takes.

use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::error::{IoSnafu, PagerError, Result};

/// The process the control process expects at the socket: its pid, its start time (in clock
/// ticks since boot, field 22 of its `stat`) and its uid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerIdentity {
    pub pid: i32,
    pub start_time: u64,
    pub uid: u32,
}

impl PeerIdentity {
    /// Refuses a peer that is not the one expected: pid and uid from `SO_PEERCRED`, the start
    /// time from its `stat`.
    pub fn check(&self, pid: i32, uid: u32, start_time: u64) -> Result<()> {
        if (pid, uid, start_time) != (self.pid, self.uid, self.start_time) {
            return Err(PagerError::refused(
                "a peer",
                format!(
                    "pid {pid}, uid {uid}, start {start_time}; expected pid {}, uid {}, start {}",
                    self.pid, self.uid, self.start_time
                ),
            ));
        }
        Ok(())
    }
}

/// The start time in a `/proc/<pid>/task/<pid>/stat` line: field 22, counting the fields after
/// the last `)` (the command name may hold spaces and parentheses).
pub fn start_time_of(stat: &str) -> Option<u64> {
    let rest = &stat[stat.rfind(')')? + 1..];
    // The rest starts at field 3 (the state).
    rest.split_whitespace().nth(22 - 3)?.parse().ok()
}

/// Reads the start time of process `pid` from its main thread's `stat`.
pub fn read_start_time(pid: i32) -> Result<u64> {
    let path = format!("/proc/{pid}/task/{pid}/stat");
    let stat = std::fs::read_to_string(&path).context(IoSnafu {
        op: format!("read {path}"),
    })?;
    start_time_of(&stat).ok_or_else(|| PagerError::refused("a peer", format!("{path} unread")))
}

/// The staging name a socket is bound under before its rename: the final name with its last
/// byte replaced by `~`, or by `#` where it already ends in `~`, so it is never longer than the
/// final name.
pub fn staging_name(name: &str) -> String {
    let mut out: String = name.chars().collect();
    match out.pop() {
        Some('~') => out.push('#'),
        Some(_) => out.push('~'),
        None => out.push('~'),
    }
    out
}

#[cfg(test)]
#[path = "peer.test.rs"]
mod tests;
