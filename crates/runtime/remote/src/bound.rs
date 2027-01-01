//! The process's bounds by construction: the most threads its configuration lets it run, and
//! its memory, a sum of terms each of which a setting bounds (it has no `MemoryMax`). No thread
//! count of the process derives from the host's cores.

use crate::error::{Result, StartSnafu};

const MIB: u64 = 1 << 20;
const KIB: u64 = 1 << 10;

/// The permits of the serving runtime's blocking threads, by class: the read engine's lanes
/// (reads that may wait, a warm's looks, cache writes) and the process's other classes.
pub const WAITING_READ_THREADS: u64 = agentrun_remote_reads::WAITING_READ_THREADS as u64;
pub const GUEST_CACHE_WRITES: u64 = agentrun_remote_reads::GUEST_CACHE_WRITES as u64;
pub const BACKGROUND_CACHE_WRITES: u64 = agentrun_remote_reads::BACKGROUND_CACHE_WRITES as u64;
pub const BACKGROUND_CACHE_LOOKS: u64 = agentrun_remote_reads::CACHE_LOOKS as u64;
pub const WHOLE_FILE_FETCHES: u64 = 32;
pub const RECORD_JOBS: u64 = 32;
pub const HANDOFF_STEPS: u64 = agentrun_publication::runner::HANDOFF_STEPS as u64;
/// The background runtime's blocking threads: what the steps of its publications read, write and
/// compress. Work past them queues.
pub const BACKGROUND_BLOCKING: u64 = 16;
/// The device reads' runtime's blocking threads: a check of a run against its object's record.
/// Work past them queues.
pub const DEVICE_READS_BLOCKING: u64 = 8;
/// Blocking threads beyond the sum of the classes.
pub const BLOCKING_SPARE: u64 = 8;
/// The block-file pool's threads: one for each of its places, and one for each founding that
/// traded its place.
pub const BLOCK_FILE_THREADS: u64 =
    (crate::backing::BLOCK_FILE_PLACES + crate::backing::FOUNDING_PLACES) as u64;
/// Prefault threads beyond the reads the node keeps in flight.
pub const PREFAULT_SPARE: u64 = 8;

/// The settings the bounds are computed from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BoundSettings {
    /// `remote.serving_threads`.
    pub serving_threads: u64,
    /// `remote.background_threads`.
    pub background_threads: u64,
    /// `remote.device_ring_threads` (0 means 64).
    pub device_ring_threads: u64,
    /// `remote.device_io_threads`.
    pub device_io_threads: u64,
    /// `remote.device_read_threads`: the device reads' runtime.
    pub device_read_threads: u64,
    /// `remote.waiting_read_threads`.
    pub waiting_read_threads: u64,
    /// `remote_block.range_provider.limits.max_requests`: the peer serves.
    pub peer_serves: u64,
    /// The serving runtime's blocking threads as configured; 0 is the default.
    pub blocking_threads: u64,
    /// `node.max_sandboxes`: the most memory devices that are played back, and compressed
    /// generations that are open.
    pub max_sandboxes: u64,
    /// Queues of a device, for the refill threads.
    pub device_queues: u64,
    /// `machine.max_vcpus`.
    pub max_vcpus: u64,
    /// `snapshot.encode_threads`.
    pub encode_threads: u64,
    /// The prefault reads the node keeps in flight.
    pub prefault_threads_node: u64,
    /// A thread's stack size, in bytes.
    pub stack_bytes: u64,
    /// `remote.decoded_cache_mib`.
    pub decoded_cache_mib: u64,
    /// `remote.chain_index_mib`.
    pub chain_index_mib: u64,
    /// `remote.window_budget_mib`.
    pub window_budget_mib: u64,
    /// `remote.background_budget`.
    pub background_budget: u64,
    /// `remote.demand_ceiling`.
    pub demand_ceiling: u64,
}

impl Default for BoundSettings {
    fn default() -> Self {
        BoundSettings {
            serving_threads: 16,
            background_threads: 2,
            device_ring_threads: 64,
            device_io_threads: 64,
            device_read_threads: 64,
            waiting_read_threads: WAITING_READ_THREADS,
            peer_serves: 32,
            blocking_threads: 0,
            max_sandboxes: 1_000,
            device_queues: 4,
            max_vcpus: 32,
            encode_threads: 4,
            prefault_threads_node: 32,
            stack_bytes: 2 * MIB,
            decoded_cache_mib: 128,
            chain_index_mib: 1_024,
            window_budget_mib: 512,
            background_budget: 128,
            demand_ceiling: 1024,
        }
    }
}

impl BoundSettings {
    fn ring_threads(&self) -> u64 {
        if self.device_ring_threads == 0 {
            64
        } else {
            self.device_ring_threads
        }
    }

    /// What the indexes of all open disk chains may take.
    pub fn chain_index_bytes(&self) -> u64 {
        self.chain_index_mib.saturating_mul(MIB)
    }

    /// The serving runtime's blocking threads by default: the sum of the permit classes they
    /// serve, plus 8, so a permit never waits for a thread.
    pub fn default_blocking_threads(&self) -> u64 {
        self.waiting_read_threads
            + GUEST_CACHE_WRITES
            + BACKGROUND_CACHE_WRITES
            + BACKGROUND_CACHE_LOOKS
            + WHOLE_FILE_FETCHES
            + self.peer_serves
            + RECORD_JOBS
            + HANDOFF_STEPS
            + BLOCKING_SPARE
    }

    /// The serving runtime's blocking threads: the setting, refused below the default.
    pub fn blocking_threads(&self) -> Result<u64> {
        let floor = self.default_blocking_threads();
        if self.blocking_threads == 0 {
            return Ok(floor);
        }
        if self.blocking_threads < floor {
            return StartSnafu {
                reason: format!(
                    "{} blocking threads are fewer than the {floor} the permit classes need",
                    self.blocking_threads
                ),
            }
            .fail();
        }
        Ok(self.blocking_threads)
    }
}

/// The threads that keep devices started ahead, one for each of the two kinds, and the one that
/// stops what gone processes left on the host.
pub const AHEAD_THREADS: u64 = 3;
/// The threads that there is one of: for the count of the host's devices, the size of its
/// filesystems, the origin's credentials, and the removal of an earlier boot's stores.
pub const SINGLE_THREADS: u64 = 4;
/// The kinds of shared devices, each of which has its threads that stop devices.
const SHARED_KINDS: u64 = 3;

/// The device stock's refill threads: one a shape, at most two more shapes than the queues a
/// device of `device_queues` queues on a guest of `max_vcpus` uses.
pub fn refill_threads(device_queues: u64, max_vcpus: u64) -> u64 {
    2 + device_queues.min(max_vcpus)
}

/// The threads that play memory devices back, one a device: the one term whose stacks are small.
const PLAYBACKS: &str = "memory devices played back";

/// The process's thread bound: the sum of its terms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadBound {
    pub terms: Vec<(&'static str, u64)>,
}

impl ThreadBound {
    /// The bound of `settings`.
    pub fn of(settings: &BoundSettings) -> Result<Self> {
        let rings = settings.ring_threads();
        let terms = vec![
            ("serving runtime workers", settings.serving_threads),
            (
                "serving runtime blocking threads",
                settings.blocking_threads()?,
            ),
            (
                "background runtime",
                settings.background_threads + BACKGROUND_BLOCKING,
            ),
            ("ring threads, two each", 2 * rings),
            ("device I/O pool", settings.device_io_threads),
            (
                "device reads' runtime",
                settings.device_read_threads + DEVICE_READS_BLOCKING,
            ),
            ("control ring", 1),
            ("closing thread", 1),
            (
                "refill threads",
                refill_threads(settings.device_queues, settings.max_vcpus),
            ),
            (
                "devices started ahead: one a kind; and the sweep",
                AHEAD_THREADS,
            ),
            (
                "threads that take a gone process's devices back",
                crate::driver::RECOVERY_THREADS as u64,
            ),
            ("encode threads", settings.encode_threads),
            (
                "prefault threads",
                settings.prefault_threads_node + PREFAULT_SPARE,
            ),
            ("block-file threads", BLOCK_FILE_THREADS),
            (
                "threads that found an open's images",
                crate::driver::IMAGE_THREADS as u64,
            ),
            (
                "threads that stop shared devices",
                SHARED_KINDS * crate::driver::instances::STOP_THREADS as u64,
            ),
            ("one for each of four jobs", SINGLE_THREADS),
            (PLAYBACKS, settings.max_sandboxes),
        ];
        Ok(ThreadBound { terms })
    }

    /// The bound.
    pub fn total(&self) -> u64 {
        self.terms.iter().map(|(_, n)| n).sum()
    }

    /// Refuses the start where a host limit (`kernel.pid_max`, `kernel.threads-max`, a
    /// cgroup's `pids.max` or an ancestor's) is lower than the bound.
    pub fn check(&self, limits: &[(String, u64)]) -> Result<()> {
        let total = self.total();
        for (name, limit) in limits {
            if *limit < total {
                return StartSnafu {
                    reason: format!(
                        "{name} is {limit}, lower than the {total} threads this process may run"
                    ),
                }
                .fail();
            }
        }
        Ok(())
    }
}

/// The host's limits on threads, read from the kernel and the process's cgroup and its
/// ancestors. Empty off Linux.
pub fn host_thread_limits() -> Vec<(String, u64)> {
    #[cfg(target_os = "linux")]
    {
        let mut limits = Vec::new();
        for path in ["/proc/sys/kernel/pid_max", "/proc/sys/kernel/threads-max"] {
            if let Some(value) = read_number(std::path::Path::new(path)) {
                limits.push((path.to_string(), value));
            }
        }
        if let Ok(text) = std::fs::read_to_string("/proc/self/cgroup")
            && let Some(relative) = text.lines().find_map(|l| l.strip_prefix("0::"))
        {
            let mut dir =
                std::path::PathBuf::from("/sys/fs/cgroup").join(relative.trim_start_matches('/'));
            loop {
                let file = dir.join("pids.max");
                if let Some(value) = read_number(&file) {
                    limits.push((file.display().to_string(), value));
                }
                if dir == std::path::Path::new("/sys/fs/cgroup") || !dir.pop() {
                    break;
                }
            }
        }
        limits
    }
    #[cfg(not(target_os = "linux"))]
    {
        Vec::new()
    }
}

#[cfg(target_os = "linux")]
fn read_number(path: &std::path::Path) -> Option<u64> {
    let text = std::fs::read_to_string(path).ok()?;
    let text = text.trim();
    if text == "max" {
        return None;
    }
    text.parse().ok()
}

/// Kernel memory of a device's queues, in bytes: the most measured of a device of four queues.
const DEVICE_QUEUES_BYTES: u64 = 275 * KIB;

/// The process's memory bound: a sum of terms each of which a setting bounds. It lies far above
/// what the process keeps: no load has every term full at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryBound {
    pub terms: Vec<(&'static str, u64)>,
}

impl MemoryBound {
    /// The bound of `settings`.
    pub fn of(settings: &BoundSettings) -> Result<Self> {
        let playbacks = settings.max_sandboxes;
        let threads = ThreadBound::of(settings)?.total() - playbacks;
        let terms = vec![
            ("decoded block cache", settings.decoded_cache_mib * MIB),
            (
                "decode buffer pool",
                agentrun_layer_codec::DECODE_POOL_BYTES as u64,
            ),
            ("spare user-copy buffers", agentrun_ublk::SPARE_BYTES as u64),
            (
                "buffers of device reads that wait",
                crate::rooms::DETACHED_READ_BYTES,
            ),
            ("indexes of open disk chains", settings.chain_index_bytes()),
            (
                "first windows of guests' requests in flight",
                settings.demand_ceiling * 256 * KIB,
            ),
            (
                "documents in flight",
                crate::documents::DOCUMENT_BUDGET_KIB as u64 * KIB,
            ),
            (
                "write-behind rooms",
                agentrun_remote_reads::GUEST_WRITE_BEHIND
                    + agentrun_remote_reads::BACKGROUND_WRITE_BEHIND,
            ),
            ("window budget", settings.window_budget_mib * MIB),
            (
                "background requests in flight",
                settings.background_budget * 4 * MIB,
            ),
            (
                "device queues",
                settings.max_sandboxes * DEVICE_QUEUES_BYTES,
            ),
            (
                "prefault buffers",
                (settings.prefault_threads_node + PREFAULT_SPARE) * MIB,
            ),
            (
                "decoded memory frames",
                settings.max_sandboxes * 8 * 64 * KIB,
            ),
            (
                "frame pool for a handoff",
                HANDOFF_STEPS * settings.encode_threads * 64 * KIB * 2,
            ),
            (
                "thread stacks",
                threads * settings.stack_bytes
                    + playbacks * crate::driver::playback::PLAYBACK_STACK as u64,
            ),
        ];
        Ok(MemoryBound { terms })
    }

    /// The bound, in bytes.
    pub fn total(&self) -> u64 {
        self.terms.iter().map(|(_, n)| n).sum()
    }
}

/// The host's memory, in bytes; none off Linux.
pub fn host_memory() -> Option<u64> {
    #[cfg(target_os = "linux")]
    {
        let host = rustix::system::sysinfo();
        // The fields' widths are the target's.
        #[allow(clippy::unnecessary_fallible_conversions, clippy::useless_conversion)]
        let total = u64::try_from(host.totalram).ok()?;
        Some(total * u64::from(host.mem_unit))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

#[cfg(test)]
#[path = "bound.test.rs"]
mod tests;
