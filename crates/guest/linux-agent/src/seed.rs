//! The guest's side of a restore seed, and of a cold boot's machine ID: the machine ID file the
//! image's `/etc/machine-id` points at, the realtime clock, and the hold a capture's reclaim stop
//! leaves.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentrun_agent_state::SeedPlan;
use agentrun_guest_wire::AgentError;

/// The machine ID file.
pub const MACHINE_ID_FILE: &str = "/run/agentrun-agent/machine-id";

/// How long a workload that a capture stopped waits for the mounts of its restore: longer than a
/// node gives their servers to start.
const MOUNTS_BOUND: Duration = Duration::from_secs(60);

/// The machine ID of a UUID's text: its 32 hex digits, lowercase.
pub fn machine_id_of_uuid(uuid: &str) -> Option<String> {
    let digits: String = uuid
        .trim()
        .chars()
        .filter(|c| *c != '-')
        .map(|c| c.to_ascii_lowercase())
        .collect();
    (digits.len() == 32 && digits.bytes().all(|b| b.is_ascii_hexdigit())).then_some(digits)
}

/// Writes a machine ID file whole: a file beside it, renamed over it.
pub fn write_machine_id(path: &Path, id: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".new");
    let temporary = PathBuf::from(temporary);
    std::fs::write(&temporary, format!("{id}\n"))?;
    std::fs::rename(&temporary, path)
}

/// Sets the realtime clock.
#[cfg(target_os = "linux")]
pub fn set_clock(unix_nanos: u64) -> std::io::Result<()> {
    let time = rustix::time::Timespec {
        tv_sec: i64::try_from(unix_nanos / 1_000_000_000).unwrap_or(i64::MAX),
        tv_nsec: i64::try_from(unix_nanos % 1_000_000_000).unwrap_or(0),
    };
    rustix::time::clock_settime(rustix::time::ClockId::Realtime, time).map_err(Into::into)
}

/// Sets the realtime clock: this system lets no agent set it.
#[cfg(not(target_os = "linux"))]
pub fn set_clock(_unix_nanos: u64) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// What taking a seed touches.
#[derive(Debug)]
pub struct SeedTaker {
    /// The machine ID file.
    pub machine_id_file: PathBuf,
    /// Held by a capture's reclaim stop until the next seed.
    pub reclaim_hold: Arc<AtomicBool>,
    /// Whether the agent sets the realtime clock (it runs as the guest's PID 1).
    pub sets_clock: bool,
    /// The reclaim age the command line or a seed gave, which the reclaim pacer reads.
    pub reclaim_min_age_ms: Arc<parking_lot::Mutex<Option<u64>>>,
    /// The freezes a capture took, which a seed thaws.
    pub freezer: Arc<crate::freeze::Freezer>,
    /// The hold of the workload a capture took, which the mounts after a seed end.
    pub hold: Arc<crate::hold::WorkloadHold>,
}

impl SeedTaker {
    /// Takes a seed's plan: releases the reclaim hold with one store, thaws what a capture
    /// froze, sets the clock, writes the machine ID and keeps the reclaim age. A workload that a
    /// capture held stays so until the guest has its mounts, which come next.
    pub fn take(&self, plan: &SeedPlan) -> Result<(), AgentError> {
        match self.seed(plan) {
            Ok(()) => self.hold.release_within(MOUNTS_BOUND),
            // No mount follows a restore that failed.
            Err(error) => self.hold.release().and(Err(error)),
        }
    }

    fn seed(&self, plan: &SeedPlan) -> Result<(), AgentError> {
        self.reclaim_hold.store(false, Ordering::Relaxed);
        if self.freezer.holds() {
            self.freezer.thaw()?;
        }
        if let Some(clock) = plan.set_clock_unix_nanos
            && self.sets_clock
        {
            set_clock(clock).map_err(|error| {
                agentrun_agent_core::internal(format!("cannot set the clock: {error}"))
            })?;
        }
        if let Some(id) = &plan.write_machine_id {
            write_machine_id(&self.machine_id_file, id).map_err(|error| {
                agentrun_agent_core::internal(format!("cannot write the machine ID: {error}"))
            })?;
        }
        if let Some(age) = plan.reclaim_min_age_ms {
            *self.reclaim_min_age_ms.lock() = Some(age);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "seed.test.rs"]
mod tests;
