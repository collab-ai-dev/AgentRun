//! `SetOnlineMemory`: waits until the memory the VMM plugged is online in the guest, reading the
//! `System RAM (virtio_mem)` ranges of `/proc/iomem` every [`POLL`], at most [`WAIT_BOUND`], and
//! the state of the memory blocks they lie in; then commits every `System RAM` range to the DAMON
//! context the agent runs, raises `/dev/shm` to a quarter of the memory now (never lowers it; a
//! size the command line named stays), and writes `memory.max` of the workload again, and in a
//! sentry guest its `memory.high` ([`Resize`]).
//!
//! The kernel names a plugged range in its map when it adds the range's memory block, before it
//! puts the block's pages online: until then the guest's memory total does not count them, and a
//! bound taken from the total would be short by the block. The plugged ranges lie one level
//! down in the map, inside the range of the device that plugs them.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_guest_wire::AgentError;
use agentrun_guest_wire::operations::{SetOnlineMemoryRequest, SetOnlineMemoryResponse};

/// The kernel's map of the guest's physical memory.
pub const IOMEM: &str = "/proc/iomem";
/// The directory of the guest's memory blocks: its block size, and each block's state.
pub const MEMORY_BLOCKS: &str = "/sys/devices/system/memory";
/// The name of a range of plugged memory the guest put online.
pub const PLUGGED_RAM: &str = "System RAM (virtio_mem)";
/// How often the wait reads the map.
pub const POLL: Duration = Duration::from_millis(5);
/// How long the wait lasts at most.
pub const WAIT_BOUND: Duration = Duration::from_secs(10);

/// The ranges of an `iomem` map, at any depth, whose name `named` takes, as `[start, end)`.
fn ranges<'a>(
    iomem: &'a str,
    named: impl Fn(&str) -> bool + 'a,
) -> impl Iterator<Item = (u64, u64)> + 'a {
    iomem.lines().filter_map(move |line| {
        let (range, name) = line.split_once(" : ")?;
        named(name.trim()).then_some(())?;
        let (start, end) = range.trim().split_once('-')?;
        let start = u64::from_str_radix(start.trim(), 16).ok()?;
        let end = u64::from_str_radix(end.trim(), 16).ok()?;
        (end >= start).then_some(())?;
        Some((start, end.checked_add(1)?))
    })
}

/// The plugged memory an `iomem` map names, in bytes.
pub fn plugged_online(iomem: &str) -> u64 {
    ranges(iomem, |name| name == PLUGGED_RAM)
        .map(|(start, end)| end - start)
        .sum()
}

/// The bytes of the map's plugged ranges that lie in memory blocks of `blocks` whose state reads
/// `online`. `None` where the block size does not read: such a guest has no block to ask.
fn online_in_blocks(iomem: &str, blocks: &Path) -> Option<u64> {
    let size = std::fs::read_to_string(blocks.join("block_size_bytes")).ok()?;
    let size = u64::from_str_radix(size.trim().trim_start_matches("0x"), 16).ok()?;
    if size == 0 {
        return None;
    }
    let mut online = 0u64;
    for (start, end) in ranges(iomem, |name| name == PLUGGED_RAM) {
        for block in start / size..=(end - 1) / size {
            let state = std::fs::read_to_string(blocks.join(format!("memory{block}/state")));
            if state.is_ok_and(|state| state.trim() == "online") {
                let from = start.max(block.saturating_mul(size));
                let to = end.min(block.saturating_add(1).saturating_mul(size));
                online = online.saturating_add(to.saturating_sub(from));
            }
        }
    }
    Some(online)
}

/// The guest's memory map at a path.
#[derive(Debug)]
pub struct OnlineMemory {
    iomem: PathBuf,
    blocks: Option<PathBuf>,
    poll: Duration,
    bound: Duration,
}

impl OnlineMemory {
    /// The map at `iomem`, read every `poll`, at most `bound`.
    pub fn new(iomem: impl Into<PathBuf>, poll: Duration, bound: Duration) -> Self {
        OnlineMemory {
            iomem: iomem.into(),
            blocks: None,
            poll,
            bound,
        }
    }

    /// The same wait, which also asks the memory blocks at `blocks` whether each plugged range
    /// is online.
    #[must_use]
    pub fn with_blocks(mut self, blocks: impl Into<PathBuf>) -> Self {
        self.blocks = Some(blocks.into());
        self
    }

    /// The plugged memory online: what the map names and, once that is enough, what of it lies
    /// in blocks the kernel has put online.
    fn online(&self, map: &str, wanted: u64) -> u64 {
        let named = plugged_online(map);
        if wanted == 0 || named < wanted {
            return named;
        }
        self.blocks
            .as_deref()
            .and_then(|blocks| online_in_blocks(map, blocks))
            .unwrap_or(named)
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
            let online = self.online(&map, wanted);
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

/// Ranges at most this far apart are one reclaim range.
pub const RANGE_JOIN: u64 = 1 << 30;

/// The `System RAM` ranges of an `iomem` map (the boot memory's, and the plugged ranges inside
/// their device's range) as `[start, end)`, in order, ranges at most [`RANGE_JOIN`] apart joined.
pub fn reclaim_ranges(iomem: &str) -> Vec<(u64, u64)> {
    let mut ranges: Vec<(u64, u64)> =
        ranges(iomem, |name| name.starts_with("System RAM")).collect();
    ranges.sort_unstable();
    let mut joined: Vec<(u64, u64)> = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        match joined.last_mut() {
            Some(last) if start <= last.1.saturating_add(RANGE_JOIN) => last.1 = last.1.max(end),
            _ => joined.push((start, end)),
        }
    }
    joined
}

/// What a resize wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Applied {
    /// The workload's limit written, where the agent holds the workload cgroup.
    pub limit: Option<u64>,
    /// The ranges written to the agent's DAMON context.
    pub reclaim_ranges: u32,
}

/// What the guest does once its plugged memory is online: the files it reads and writes.
#[derive(Clone, Debug)]
pub struct Resize {
    /// `/proc/meminfo`.
    pub meminfo: PathBuf,
    /// `/proc/iomem`.
    pub iomem: PathBuf,
    /// The workload cgroup, where the agent made it.
    pub workload: Option<PathBuf>,
    /// `/dev/shm`, unless the command line named its size.
    pub shm: Option<PathBuf>,
    /// DAMON's sysfs administration directory.
    pub damon: PathBuf,
    /// What the pacer and a capture's stop share: no two of them write the context at once.
    pub reclaim: std::sync::Arc<crate::reclaim::ReclaimHold>,
    /// Whether this is a sentry guest, which also writes the soft limit.
    pub sentry: bool,
}

impl Resize {
    /// The guest's own files: the workload cgroup only where the agent is process 1 (it made
    /// it), `/dev/shm` only where the command line named no size.
    pub fn of_guest(
        pid1: bool,
        sentry: bool,
        shm_named: bool,
        reclaim: std::sync::Arc<crate::reclaim::ReclaimHold>,
    ) -> Resize {
        Resize {
            meminfo: "/proc/meminfo".into(),
            iomem: IOMEM.into(),
            workload: pid1.then(|| crate::cgroup::WORKLOAD.into()),
            shm: (!shm_named).then(|| "/dev/shm".into()),
            damon: "/sys/kernel/mm/damon/admin".into(),
            reclaim,
            sentry,
        }
    }

    /// Commits the ranges, raises `/dev/shm` and writes the workload's limits for the memory
    /// now, and tells the memory guard its new base.
    pub fn apply(&self, guard: &crate::guard::GuardShared) -> Result<Applied, AgentError> {
        let internal = |what: &str, error: std::io::Error| {
            agentrun_agent_core::internal(format!("{what}: {error}"))
        };
        let meminfo = std::fs::read_to_string(&self.meminfo)
            .map_err(|error| internal("read the guest's memory", error))?;
        let (mem_total, _) = crate::metrics::mem_info(&meminfo);
        let reclaim_ranges = match std::fs::read_to_string(&self.iomem) {
            Ok(map) => self.commit_ranges(&reclaim_ranges(&map)),
            Err(_) => 0,
        };
        if let Some(shm) = &self.shm {
            raise_shm(shm, mem_total / 4);
        }
        let limit = match &self.workload {
            Some(workload) => {
                let limit = crate::guard::workload_limit(mem_total);
                let limits = crate::cgroup::limits(limit, self.sentry);
                let max = workload.join("memory.max");
                // What a rescue raised stays until the guard took the new base: a lower limit
                // here would end a process for memory the guard had just found room for.
                let raised = guard
                    .rescued
                    .load(std::sync::atomic::Ordering::Acquire)
                    .then(|| std::fs::read_to_string(&max).ok()?.trim().parse().ok())
                    .flatten()
                    .unwrap_or(0);
                std::fs::write(&max, limits.max.max(raised).to_string())
                    .map_err(|error| internal("write the workload's memory.max", error))?;
                if let Some(high) = limits.high {
                    std::fs::write(workload.join("memory.high"), high.to_string())
                        .map_err(|error| internal("write the workload's memory.high", error))?;
                }
                *guard.resized.lock() = Some((limit, mem_total));
                Some(limit)
            }
            None => None,
        };
        Ok(Applied {
            limit,
            reclaim_ranges,
        })
    }

    /// Writes `ranges` as the regions of the agent's DAMON context, and commits them where the
    /// context runs: a stopped one starts again over the regions as they are written. Answers
    /// how many were written (0 where the agent has no context or a write fails).
    fn commit_ranges(&self, ranges: &[(u64, u64)]) -> u32 {
        let _switching = self.reclaim.switching.lock();
        let kdamonds = self.damon.join("kdamonds");
        let exists = std::fs::read_to_string(kdamonds.join("nr_kdamonds"))
            .is_ok_and(|text| text.trim().parse::<u32>().is_ok_and(|n| n >= 1));
        if !exists || ranges.is_empty() {
            return 0;
        }
        let running = std::fs::read_to_string(kdamonds.join("0/state"))
            .is_ok_and(|state| state.trim() == "on");
        let regions = kdamonds.join("0/contexts/0/targets/0/regions");
        let written = (|| {
            std::fs::write(regions.join("nr_regions"), ranges.len().to_string())?;
            for (index, (start, end)) in ranges.iter().enumerate() {
                let region = regions.join(index.to_string());
                std::fs::create_dir_all(&region)?;
                std::fs::write(region.join("start"), start.to_string())?;
                std::fs::write(region.join("end"), end.to_string())?;
            }
            if running {
                std::fs::write(kdamonds.join("0/state"), "commit")?;
            }
            Ok::<(), std::io::Error>(())
        })();
        match written {
            Ok(()) => u32::try_from(ranges.len()).unwrap_or(u32::MAX),
            Err(error) => {
                crate::log::line(&format!("the plugged memory's reclaim ranges: {error}"));
                0
            }
        }
    }
}

/// Raises the tmpfs at `shm` to `bytes` (page aligned) where it is smaller; never lowers it.
#[cfg(target_os = "linux")]
fn raise_shm(shm: &std::path::Path, bytes: u64) {
    let bytes = bytes - bytes % 4096;
    let Ok(stat) = rustix::fs::statvfs(shm) else {
        return;
    };
    if stat.f_blocks.saturating_mul(stat.f_frsize) >= bytes {
        return;
    }
    let data = format!("size={bytes}");
    let remounted = rustix::mount::mount_remount(
        shm,
        rustix::mount::MountFlags::NOSUID | rustix::mount::MountFlags::NODEV,
        data.as_str(),
    );
    if let Err(error) = remounted {
        crate::log::line(&format!("/dev/shm is not raised to {bytes} bytes: {error}"));
    }
}

#[cfg(not(target_os = "linux"))]
fn raise_shm(_shm: &std::path::Path, _bytes: u64) {}

#[cfg(test)]
#[path = "memory.test.rs"]
mod tests;
