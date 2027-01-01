//! Ending a whole session. An interactive shell gives each of its jobs a process group of its own,
//! so a signal to the group of a session's leader leaves the jobs in the background running.
//! The same walk ends what a leader left in its group or session after it was reaped.
//!
//! The kernel has no call for it: the processes of `/proc` are read, and each one of the session is
//! ended by a pidfd that was opened before its session was read. A process that got SIGKILL starts
//! no other, so the reading is over once it finds no new one.

use std::collections::HashSet;
use std::path::Path;

/// The readings at most. Each one but the last found a process born since the one before.
const READINGS: usize = 32;

/// The state, the group and the session that `/proc/PID/stat` tells of a process.
fn session_of(stat: &str) -> Option<(char, i32, i32)> {
    // The name stands in parentheses, and may hold spaces and parentheses itself.
    let (_, after) = stat.rsplit_once(')')?;
    let mut fields = after.split_ascii_whitespace();
    let state = fields.next()?.chars().next()?;
    // The parent comes between.
    let group = fields.nth(1)?.parse().ok()?;
    let session = fields.next()?.parse().ok()?;
    Some((state, group, session))
}

/// The processes that `proc_dir` lists.
fn processes(proc_dir: &Path) -> impl Iterator<Item = i32> {
    std::fs::read_dir(proc_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
}

/// Ends every process of the group and the session of `leader` with `end`, which answers whether
/// it ended one. The leader must be unreaped or its PID nobody's ([`is_free`]): the number is
/// then no other group's.
fn end_members(proc_dir: &Path, leader: i32, mut end: impl FnMut(i32) -> bool) -> usize {
    let mut ended = HashSet::new();
    for _ in 0..READINGS {
        let before = ended.len();
        for pid in processes(proc_dir) {
            if !ended.contains(&pid) && is_member(proc_dir, pid, leader) && end(pid) {
                ended.insert(pid);
            }
        }
        if ended.len() == before {
            break;
        }
    }
    ended.len()
}

/// Whether `pid` runs in the group or the session of `leader`: a process that ended and waits for
/// its parent does not.
fn is_member(proc_dir: &Path, pid: i32, leader: i32) -> bool {
    std::fs::read_to_string(proc_dir.join(pid.to_string()).join("stat"))
        .ok()
        .and_then(|stat| session_of(&stat))
        .is_some_and(|(state, group, session)| {
            (group == leader || session == leader) && !matches!(state, 'Z' | 'X')
        })
}

/// Whether no process and no thread has the number. The kernel gives a number out again only
/// once no process has it as its own, its group's or its session's: where a group of that number
/// has a member and nobody is `pid`, the group is the one that a reaped leader left.
fn is_free(proc_dir: &Path, pid: i32) -> bool {
    !proc_dir.join(pid.to_string()).exists()
}

/// Sends SIGKILL to every process of the session that the unreaped `leader` leads. Answers how
/// many it ended.
pub fn kill(leader: rustix::process::Pid) -> usize {
    let proc_dir = Path::new("/proc");
    let leader = leader.as_raw_nonzero().get();
    end_members(proc_dir, leader, |pid| end_one(proc_dir, pid, leader))
}

/// Whether anything runs in the session of `leader`, which was reaped at this moment.
pub fn has_left(leader: rustix::process::Pid) -> bool {
    let proc_dir = Path::new("/proc");
    let leader = leader.as_raw_nonzero().get();
    processes(proc_dir).any(|pid| is_member(proc_dir, pid, leader))
}

/// Sends SIGKILL to every process that the reaped `leader` left in its group and its session.
/// Answers how many it ended: none where the leader's number is another's by now.
pub fn kill_left(leader: rustix::process::Pid) -> usize {
    let proc_dir = Path::new("/proc");
    let number = leader.as_raw_nonzero().get();
    end_members(proc_dir, number, |pid| {
        is_free(proc_dir, number) && end_one(proc_dir, pid, number)
    })
}

/// Ends `pid` where it is still the process of `leader` that was read.
#[cfg(target_os = "linux")]
fn end_one(proc_dir: &Path, pid: i32, leader: i32) -> bool {
    use rustix::process::{Pid, PidfdFlags, Signal, pidfd_open, pidfd_send_signal};

    // The PID may be another process's by now: the descriptor holds the one that is looked at.
    Pid::from_raw(pid)
        .and_then(|process| pidfd_open(process, PidfdFlags::empty()).ok())
        .is_some_and(|held| {
            is_member(proc_dir, pid, leader) && pidfd_send_signal(held, Signal::KILL).is_ok()
        })
}

/// No other kernel has a pidfd: there a kill reaches the leader's group.
#[cfg(not(target_os = "linux"))]
fn end_one(_proc_dir: &Path, _pid: i32, _leader: i32) -> bool {
    false
}

#[cfg(test)]
#[path = "session.test.rs"]
mod tests;
