//! The SDK daemon's cgroup as the agent core stops it: the kernel's cgroup freezer. A process
//! that is stopped there looks like any sleeping one (state `S`); `cgroup.events` of the group
//! says `frozen 1`.

use std::io;
use std::path::PathBuf;

use agentrun_agent_core::DaemonGroup;

/// The cgroup of the SDK daemon.
#[derive(Clone, Debug)]
pub struct SdkGroup {
    cgroup: PathBuf,
    processes: PathBuf,
}

impl SdkGroup {
    /// The guest's own.
    pub fn of_guest() -> SdkGroup {
        SdkGroup {
            cgroup: agentrun_guest_wire::boot::SDK_CGROUP.into(),
            processes: "/proc".into(),
        }
    }

    fn freeze(&self, word: &str) -> io::Result<()> {
        std::fs::write(self.cgroup.join("cgroup.freeze"), word)
    }

    /// Whether `pid` holds an inotify handle with a watch; an error where that cannot be read.
    fn watches(&self, pid: u32) -> io::Result<bool> {
        for entry in std::fs::read_dir(self.processes.join(pid.to_string()).join("fdinfo"))? {
            match std::fs::read_to_string(entry?.path()) {
                Ok(text) if text.lines().any(|line| line.starts_with("inotify ")) => {
                    return Ok(true);
                }
                Ok(_) => {}
                // Closed since the directory was read.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(false)
    }
}

impl DaemonGroup for SdkGroup {
    fn stop(&self) -> io::Result<()> {
        self.freeze("1")
    }

    fn go_on(&self) -> io::Result<()> {
        self.freeze("0")
    }

    fn is_quiet(&self, pid: u32) -> bool {
        // A process of the sentry has no PID of the guest, and is in no cgroup of it.
        if pid == 0 {
            return false;
        }
        let alone = std::fs::read_to_string(self.cgroup.join("cgroup.procs"))
            .is_ok_and(|held| held.split_ascii_whitespace().eq([pid.to_string().as_str()]));
        alone && self.watches(pid).is_ok_and(|watches| !watches)
    }
}

#[cfg(test)]
#[path = "sdk_group.test.rs"]
mod tests;
