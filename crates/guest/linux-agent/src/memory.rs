//! `SetOnlineMemory`: waits until the memory the VMM plugged is online in the guest, reading the
//! `System RAM (virtio_mem)` ranges of `/proc/iomem` every [`POLL`], at most [`WAIT_BOUND`].

use std::path::PathBuf;
use std::time::{Duration, Instant};

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{SetOnlineMemoryRequest, SetOnlineMemoryResponse};

/// The kernel's map of the guest's physical memory.
pub const IOMEM: &str = "/proc/iomem";
/// The name of a range of plugged memory the guest put online.
pub const PLUGGED_RAM: &str = "System RAM (virtio_mem)";
/// How often the wait reads the map.
pub const POLL: Duration = Duration::from_millis(5);
/// How long the wait lasts at most.
pub const WAIT_BOUND: Duration = Duration::from_secs(10);

/// The plugged memory online in an `iomem` map, in bytes.
pub fn plugged_online(iomem: &str) -> u64 {
    iomem
        .lines()
        .filter_map(|line| {
            let (range, name) = line.split_once(" : ")?;
            (name.trim() == PLUGGED_RAM).then_some(())?;
            let (start, end) = range.trim().split_once('-')?;
            let start = u64::from_str_radix(start.trim(), 16).ok()?;
            let end = u64::from_str_radix(end.trim(), 16).ok()?;
            end.checked_sub(start)?.checked_add(1)
        })
        .sum()
}

/// The guest's memory map at a path.
#[derive(Debug)]
pub struct OnlineMemory {
    iomem: PathBuf,
    poll: Duration,
    bound: Duration,
}

impl OnlineMemory {
    /// The map at `iomem`, read every `poll`, at most `bound`.
    pub fn new(iomem: impl Into<PathBuf>, poll: Duration, bound: Duration) -> Self {
        OnlineMemory {
            iomem: iomem.into(),
            poll,
            bound,
        }
    }

    /// Waits until the request's plugged memory is online.
    pub fn wait(
        &self,
        request: &SetOnlineMemoryRequest,
    ) -> Result<SetOnlineMemoryResponse, AgentError> {
        let wanted = request.plugged_mib.saturating_mul(1 << 20);
        let deadline = Instant::now() + self.bound;
        loop {
            let map = std::fs::read_to_string(&self.iomem).map_err(|error| {
                agentrun_agent_core::internal(format!(
                    "cannot read {}: {error}",
                    self.iomem.display()
                ))
            })?;
            let online = plugged_online(&map);
            if online >= wanted {
                return Ok(SetOnlineMemoryResponse {
                    plugged_mib: online >> 20,
                    reclaim_ranges: 0,
                });
            }
            if Instant::now() >= deadline {
                return Err(agentrun_agent_core::internal(format!(
                    "{} MiB of plugged memory is online after {} s, not {}",
                    online >> 20,
                    self.bound.as_secs(),
                    request.plugged_mib
                )));
            }
            std::thread::sleep(self.poll);
        }
    }
}

#[cfg(test)]
#[path = "memory.test.rs"]
mod tests;
