//! The container's cgroup, version 2 with the cgroupfs driver: making its levels with their
//! controllers, writing its files, joining it, freezing and thawing it, and removing it.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::error::{Error, io, refused};
use crate::host::Host;
use crate::resources::CgroupWrite;

/// The controllers each level enables for the next where it offers them.
pub const CONTROLLERS: [&str; 5] = ["cpu", "cpuset", "io", "memory", "pids"];
/// How often a freeze polls `cgroup.events`, and a removal retries.
pub const POLL: Duration = Duration::from_millis(5);
/// How long a freeze or a thaw waits.
pub const FREEZE_WAIT: Duration = Duration::from_secs(10);
/// How long a removal retries.
pub const REMOVE_WAIT: Duration = Duration::from_secs(5);

/// The directory of a cgroup path below the hierarchy.
pub fn directory(root: &Path, path: &str) -> PathBuf {
    root.join(path.trim_start_matches('/'))
}

/// A container's cgroup.
pub struct Cgroup<'a> {
    host: &'a dyn Host,
    pub dir: PathBuf,
}

impl std::fmt::Debug for Cgroup<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cgroup").field("dir", &self.dir).finish()
    }
}

impl<'a> Cgroup<'a> {
    /// The cgroup at a directory.
    pub fn at(host: &'a dyn Host, dir: impl Into<PathBuf>) -> Cgroup<'a> {
        Cgroup {
            host,
            dir: dir.into(),
        }
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// Makes each level from the hierarchy's root down: each level enables the controllers it
    /// offers and has not enabled (errors ignored: the write of the controller's file reports
    /// the cause), then makes the next level.
    pub fn make(host: &'a dyn Host, root: &Path, path: &str) -> Result<Cgroup<'a>, Error> {
        let mut level = root.to_path_buf();
        for part in path.split('/').filter(|p| !p.is_empty()) {
            let offered = host
                .cgroup_read(&level.join("cgroup.controllers"))
                .unwrap_or_default();
            let enabled = host
                .cgroup_read(&level.join("cgroup.subtree_control"))
                .unwrap_or_default();
            for c in CONTROLLERS {
                let has = |text: &str| text.split_whitespace().any(|w| w == c);
                if has(&offered) && !has(&enabled) {
                    let _ =
                        host.cgroup_write(&level.join("cgroup.subtree_control"), &format!("+{c}"));
                }
            }
            level.push(part);
            match host.cgroup_make(&level) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
                Err(e) => return Err(io(format!("mkdir {}", level.display()), e)),
            }
        }
        Ok(Cgroup { host, dir: level })
    }

    /// Writes the resources in order; a `0` of `memory.swap.max` is skipped where the file does
    /// not exist.
    pub fn write(&self, writes: &[CgroupWrite]) -> Result<(), Error> {
        for w in writes {
            let path = self.file(&w.file);
            match self.host.cgroup_write(&path, &w.value) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::NotFound && w.skips_when_missing() => {}
                Err(e) => return Err(io(format!("write {} to {}", w.value, path.display()), e)),
            }
        }
        Ok(())
    }

    /// Moves a process into the cgroup.
    pub fn join(&self, pid: i32) -> Result<(), Error> {
        let path = self.file("cgroup.procs");
        self.host
            .cgroup_write(&path, &pid.to_string())
            .map_err(|e| io(format!("join {}", self.dir.display()), e))
    }

    /// Whether `cgroup.freeze` reads 1.
    pub fn frozen(&self) -> bool {
        self.host
            .cgroup_read(&self.file("cgroup.freeze"))
            .is_ok_and(|t| t.trim() == "1")
    }

    /// Freezes or thaws, and waits for `cgroup.events` to say so, polling every 5 ms for at most
    /// 10 s.
    pub fn set_frozen(&self, frozen: bool) -> Result<(), Error> {
        let value = if frozen { "1" } else { "0" };
        let path = self.file("cgroup.freeze");
        self.host
            .cgroup_write(&path, value)
            .map_err(|e| io(format!("write {}", path.display()), e))?;
        let want = format!("frozen {value}");
        let events = self.file("cgroup.events");
        let start = Instant::now();
        loop {
            if self
                .host
                .cgroup_read(&events)
                .is_ok_and(|t| t.lines().any(|l| l.trim() == want))
            {
                return Ok(());
            }
            if start.elapsed() >= FREEZE_WAIT {
                return Err(refused(format!(
                    "the cgroup {} did not {} within {} s",
                    self.dir.display(),
                    if frozen { "freeze" } else { "thaw" },
                    FREEZE_WAIT.as_secs()
                )));
            }
            std::thread::sleep(POLL);
        }
    }

    /// The PIDs of `cgroup.procs`.
    pub fn procs(&self) -> Result<Vec<i32>, Error> {
        let path = self.file("cgroup.procs");
        let text = match self.host.cgroup_read(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(io(format!("read {}", path.display()), e)),
        };
        Ok(text
            .split_whitespace()
            .filter_map(|w| w.parse().ok())
            .collect())
    }

    /// Removes the cgroup, retrying every 5 ms for 5 s; a missing directory is fine.
    pub fn remove(&self) -> Result<(), Error> {
        let start = Instant::now();
        loop {
            match self.host.cgroup_remove(&self.dir) {
                Ok(()) => return Ok(()),
                Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
                Err(e) => {
                    if start.elapsed() >= REMOVE_WAIT {
                        return Err(io(format!("remove {}", self.dir.display()), e));
                    }
                }
            }
            std::thread::sleep(POLL);
        }
    }
}
