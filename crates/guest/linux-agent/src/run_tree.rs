//! A cgroup for a command whose end must reach everything it started.
//!
//! A kill of a command reaches its process group, or its terminal's session. A program that began
//! a session of its own is in neither, and keeps the port or the lock that the command's next run
//! needs. Such a command is born in a cgroup of its own below the workload's, which
//! `cgroup.kill` ends with whatever is forked meanwhile. The cgroup has no controller: the guest's
//! memory is counted and limited where it was.
//!
//! The guest's root may move a process out of its cgroup, or make the hierarchy take no process:
//! a kill then reaches what it reached without one.

use std::os::fd::OwnedFd;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use parking_lot::Mutex;

/// The start of the name of a command's cgroup.
const PREFIX: &str = "run-";
/// How many names in a row may be taken already.
const NAMES: usize = 16;
/// The first pause between two looks at a cgroup whose processes end. Each pause is twice the last.
const LOOK_FIRST: Duration = Duration::from_millis(1);
/// The longest pause between two looks.
const LOOK_MOST: Duration = Duration::from_millis(50);

/// The cgroups of commands below the workload's.
#[derive(Debug)]
pub struct RunTrees {
    workload: PathBuf,
    made: AtomicU64,
    /// Those whose command is forgotten and that still held a process then.
    left: Mutex<Vec<PathBuf>>,
}

impl RunTrees {
    /// The cgroups below `workload`.
    pub fn under(workload: &Path) -> Arc<RunTrees> {
        Arc::new(RunTrees {
            workload: workload.to_path_buf(),
            made: AtomicU64::new(0),
            left: Mutex::default(),
        })
    }

    /// Makes a cgroup, and opens the file through which a process enters it. Those that emptied
    /// since their command was forgotten go first.
    pub fn make(self: &Arc<Self>) -> std::io::Result<(RunTree, OwnedFd)> {
        self.left.lock().retain(|dir| !remove(dir));
        let mut tries = 0;
        let dir = loop {
            let number = self.made.fetch_add(1, Ordering::Relaxed);
            let dir = self.workload.join(format!("{PREFIX}{number}"));
            match std::fs::create_dir(&dir) {
                Ok(()) => break dir,
                Err(error)
                    if error.kind() == std::io::ErrorKind::AlreadyExists && tries < NAMES =>
                {
                    tries += 1;
                }
                Err(error) => return Err(error),
            }
        };
        let tree = RunTree {
            dir,
            trees: Arc::clone(self),
        };
        let door = std::fs::OpenOptions::new()
            .write(true)
            .open(tree.dir.join("cgroup.procs"))?;
        Ok((tree, door.into()))
    }
}

/// Removes the cgroup `dir` and those that its processes made below it. Whether it is gone: one
/// that holds a process stays.
fn remove(dir: &Path) -> bool {
    match std::fs::remove_dir(dir) {
        Ok(()) => return true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return true,
        Err(_) if holds_a_process(dir) => return false,
        Err(_) => {}
    }
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            remove(&entry.path());
        }
    }
    std::fs::remove_dir(dir).is_ok()
}

/// Whether a process runs in `dir` or below it. One that ended and waits for its parent does not.
fn holds_a_process(dir: &Path) -> bool {
    std::fs::read_to_string(dir.join("cgroup.events"))
        .is_ok_and(|events| events.lines().any(|line| line == "populated 1"))
}

/// The cgroup of one command. It is removed with this, or once its last process ended.
#[derive(Debug)]
pub struct RunTree {
    dir: PathBuf,
    trees: Arc<RunTrees>,
}

impl RunTree {
    /// Whether a process of the command runs.
    pub fn holds_a_process(&self) -> bool {
        holds_a_process(&self.dir)
    }

    /// Sends SIGKILL to every process of the command, and to what they fork meanwhile.
    pub fn kill(&self) -> std::io::Result<()> {
        std::fs::write(self.dir.join("cgroup.kill"), "1")
    }

    /// The CPU time of the command's processes, of those that ended as well. The kernel counts it
    /// without a controller.
    pub fn cpu_time(&self) -> Option<Duration> {
        let stat = std::fs::read_to_string(self.dir.join("cpu.stat")).ok()?;
        let used = (stat.lines()).find_map(|line| line.strip_prefix("usage_usec "))?;
        used.parse().ok().map(Duration::from_micros)
    }

    /// The command's cgroup, to wait for its end without holding the command.
    pub fn place(&self) -> PathBuf {
        self.dir.clone()
    }
}

impl Drop for RunTree {
    fn drop(&mut self) {
        if !remove(&self.dir) {
            self.trees.left.lock().push(std::mem::take(&mut self.dir));
        }
    }
}

/// Waits until no process runs in the cgroup `dir`, `most` at most. A killed process holds its
/// ports until the kernel took it down.
pub async fn emptied(dir: PathBuf, most: Duration) {
    let until = tokio::time::Instant::now() + most;
    let mut pause = LOOK_FIRST;
    while holds_a_process(&dir) && tokio::time::Instant::now() < until {
        tokio::time::sleep(pause).await;
        pause = (pause * 2).min(LOOK_MOST);
    }
}

#[cfg(test)]
#[path = "run_tree.test.rs"]
mod tests;
