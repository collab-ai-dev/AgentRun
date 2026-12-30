//! Ending a whole session. An interactive shell gives each of its jobs a process group of its own,
//! so a signal to the group of a session's leader leaves the jobs in the background running.
//!
//! The kernel has no call for it: the processes of `/proc` are read, and each one of the session is
//! ended by a pidfd that was opened before its session was read. A process that got SIGKILL starts
//! no other, so the reading is over once it finds no new one.

use std::collections::HashSet;
use std::path::Path;

/// The readings at most. Each one but the last found a process born since the one before.
const READINGS: usize = 32;

/// The state and the session that `/proc/PID/stat` tells of a process.
fn session_of(stat: &str) -> Option<(char, i32)> {
    // The name stands in parentheses, and may hold spaces and parentheses itself.
    let (_, after) = stat.rsplit_once(')')?;
    let mut fields = after.split_ascii_whitespace();
    let state = fields.next()?.chars().next()?;
    // The parent and the group come between.
    let session = fields.nth(2)?.parse().ok()?;
    Some((state, session))
}

/// Ends every process of `session` with `end`, which answers whether it ended one. The session's
/// leader must be unreaped: its PID is then no other session's.
fn end_members(proc_dir: &Path, session: i32, mut end: impl FnMut(i32) -> bool) -> usize {
    let mut ended = HashSet::new();
    for _ in 0..READINGS {
        let Ok(entries) = std::fs::read_dir(proc_dir) else {
            break;
        };
        let before = ended.len();
        for entry in entries.flatten() {
            let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse().ok())
            else {
                continue;
            };
            if !ended.contains(&pid) && is_member(proc_dir, pid, session) && end(pid) {
                ended.insert(pid);
            }
        }
        if ended.len() == before {
            break;
        }
    }
    ended.len()
}

/// Whether `pid` runs in `session`: a process that ended and waits for its parent does not.
fn is_member(proc_dir: &Path, pid: i32, session: i32) -> bool {
    std::fs::read_to_string(proc_dir.join(pid.to_string()).join("stat"))
        .ok()
        .and_then(|stat| session_of(&stat))
        .is_some_and(|(state, of)| of == session && !matches!(state, 'Z' | 'X'))
}

/// Sends SIGKILL to every process of the session that the unreaped `leader` leads. Answers how
/// many it ended.
pub fn kill(leader: rustix::process::Pid) -> usize {
    let proc_dir = Path::new("/proc");
    let session = leader.as_raw_nonzero().get();
    end_members(proc_dir, session, |pid| end_one(proc_dir, pid, session))
}

/// Ends `pid` where it is still the process of `session` that was read.
#[cfg(target_os = "linux")]
fn end_one(proc_dir: &Path, pid: i32, session: i32) -> bool {
    use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};

    // The PID may be another process's by now: the descriptor holds the one that is looked at.
    Pid::from_raw(pid)
        .and_then(|process| pidfd_open(process, PidfdFlags::empty()).ok())
        .is_some_and(|held| {
            is_member(proc_dir, pid, session) && pidfd_send_signal(held, Signal::KILL).is_ok()
        })
}

/// No other kernel has a pidfd: there a kill reaches the leader's group.
#[cfg(not(target_os = "linux"))]
fn end_one(_proc_dir: &Path, _pid: i32, _session: i32) -> bool {
    false
}

#[cfg(test)]
#[path = "session.test.rs"]
mod tests;
