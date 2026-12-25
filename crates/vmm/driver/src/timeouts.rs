//! The bounds of each VMM request, per backend.
//!
//! A snapshot's create and load, and a round's copy, are bounded by the larger of a floor and
//! the guest's memory at 64 MiB/s (a bound, not a measured rate): a fixed wait would give up on a
//! VMM still writing.

use std::time::Duration;

use agentrun_vmm_ir::Backend;

/// The rate a snapshot's bound assumes.
pub const SNAPSHOT_BYTES_PER_SEC: u64 = 64 << 20;

/// How long a killed VMM has to exit before a kill answers `still_running`.
pub const KILL_EXIT_BOUND: Duration = Duration::from_secs(2);

/// How long a pause whose disk seal failed waits for its VMM's exit before it judges the VMM
/// alive: a VMM that died there leaves its writer for the node to seal.
pub const SEAL_EXIT_WAIT: Duration = Duration::from_secs(2);

/// How often the driver logs a VMM still alive after a checkpoint's `SIGKILL`.
pub const CHECKPOINT_SURVIVOR_LOG_EVERY: Duration = Duration::from_secs(30);

/// How long the driver waits for a guest to plug a grow's memory, polling every 5 ms.
pub const RESIZE_POLL: Duration = Duration::from_millis(5);

/// How long a shrink waits for the guest to give back more before it answers what the guest kept.
///
/// A guest gives memory back a whole 128 MiB block at a time, and the VMM counts none of the block
/// until the guest has moved every page out of it: a block full of file cache is 32,768 pages, each
/// copied to a page the host may first have to provide, or read from a device that has not fetched
/// it. Twice what the start-up proof allows an empty block, so a slow host is waited out and a
/// guest that can free nothing more is still answered well within the resize's own deadline.
pub const UNPLUG_STALL: Duration = Duration::from_secs(10);

/// A backend's request bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timeouts {
    /// One control request, a dirty-page harvest among them.
    pub control: Duration,
    /// The request that starts a booted guest. Within it the VMM reads the guest's kernel, tens of
    /// megabytes, from the node's disk where the page cache does not hold it.
    pub boot: Duration,
    /// The floor of a snapshot's create or load and of a round's copy.
    pub snapshot_floor: Duration,
    /// A pause or a resume.
    pub pause_resume: Duration,
    /// The socket of a new or stocked process.
    pub api_ready: Duration,
    /// A kill's exit.
    pub kill_exit: Duration,
}

impl Timeouts {
    /// Firecracker's bounds: a pause or resume waits 35 s, above Firecracker's own 30 s vCPU
    /// acknowledgement wait; a socket 2 s (Firecracker listens about 1 ms after `exec`).
    pub const FIRECRACKER: Timeouts = Timeouts {
        control: Duration::from_secs(2),
        boot: Duration::from_secs(10),
        snapshot_floor: Duration::from_secs(120),
        pause_resume: Duration::from_secs(35),
        api_ready: Duration::from_secs(2),
        kill_exit: KILL_EXIT_BOUND,
    };

    /// Cloud Hypervisor's bounds, with the socket's at its default
    /// (`vmm.cloud_hv.api_ready_timeout_ms`, 15,000).
    pub const CLOUD_HYPERVISOR: Timeouts = Timeouts {
        control: Duration::from_secs(10),
        boot: Duration::from_secs(10),
        snapshot_floor: Duration::from_secs(10),
        pause_resume: Duration::from_secs(10),
        api_ready: Duration::from_secs(15),
        kill_exit: KILL_EXIT_BOUND,
    };

    /// The simulated backend's bounds: Firecracker's, which its callers are tested against.
    pub const SIMULATED: Timeouts = Timeouts::FIRECRACKER;

    /// The bounds of a backend.
    pub const fn of(backend: Backend) -> Timeouts {
        match backend {
            Backend::Firecracker => Timeouts::FIRECRACKER,
            Backend::CloudHypervisor => Timeouts::CLOUD_HYPERVISOR,
            Backend::Simulated => Timeouts::SIMULATED,
        }
    }

    /// Cloud Hypervisor's bounds with a configured socket wait.
    pub const fn cloud_hypervisor(api_ready: Duration) -> Timeouts {
        Timeouts {
            api_ready,
            ..Timeouts::CLOUD_HYPERVISOR
        }
    }

    /// The bound of a snapshot's create or load, or a round's copy, for a guest of
    /// `memory_bytes`: the larger of the floor and the memory at 64 MiB/s, rounded up to whole
    /// seconds.
    pub fn snapshot(&self, memory_bytes: u64) -> Duration {
        let secs = memory_bytes.div_ceil(SNAPSHOT_BYTES_PER_SEC);
        self.snapshot_floor.max(Duration::from_secs(secs))
    }
}

#[cfg(test)]
#[path = "timeouts.test.rs"]
mod tests;
