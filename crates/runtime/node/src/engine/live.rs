//! Live sandboxes: the VM handles the node holds, and the launches each VMM holds until it exits.
//!
//! A handle is filed while no operation holds it; an operation takes it for its call and files it
//! again where the VM may still exist. A launch (its launch ledger lease, its host memory
//! reservation, what the start laid out) is the VMM's until the VMM exits: a release worker gives
//! it back then, never before.

use agentrun_identity::{BackendId, ExecutionGeneration, SandboxId};
use agentrun_launch::{LaunchLease, MemoryReservation};
use ahash::AHashMap;
use parking_lot::Mutex;

/// A VM handle the node holds, with the run it belongs to.
#[derive(Debug)]
pub struct LiveVm<V> {
    /// The handle.
    pub vm: V,
    /// The VMM.
    pub backend_id: BackendId,
    /// The row's execution generation the VM was started at.
    pub generation: ExecutionGeneration,
}

/// What a VMM holds until it exits.
#[derive(Debug)]
pub struct Launch {
    /// The sandbox the launch started.
    pub sandbox: SandboxId,
    /// Its launch ledger lease.
    pub lease: Option<LaunchLease>,
    /// Its host memory reservation, while held.
    pub reservation: Option<MemoryReservation>,
    /// Whether the VMM exited.
    pub exited: bool,
}

/// The handles and launches.
#[derive(Debug)]
pub struct Live<V> {
    vms: Mutex<AHashMap<SandboxId, LiveVm<V>>>,
    launches: Mutex<AHashMap<BackendId, Launch>>,
}

impl<V> Default for Live<V> {
    fn default() -> Self {
        Live {
            vms: Mutex::new(AHashMap::new()),
            launches: Mutex::new(AHashMap::new()),
        }
    }
}

impl<V> Live<V> {
    /// Files a handle. A handle already filed for the sandbox is given back: a caller files
    /// only after it took the one before.
    pub fn file(&self, sandbox: SandboxId, vm: LiveVm<V>) -> Option<LiveVm<V>> {
        self.vms.lock().insert(sandbox, vm)
    }

    /// Takes the sandbox's handle out for a call.
    pub fn take(&self, sandbox: &SandboxId) -> Option<LiveVm<V>> {
        self.vms.lock().remove(sandbox)
    }

    /// The VMM whose handle is filed for the sandbox.
    pub fn filed(&self, sandbox: &SandboxId) -> Option<(BackendId, ExecutionGeneration)> {
        self.vms
            .lock()
            .get(sandbox)
            .map(|live| (live.backend_id, live.generation))
    }

    /// Runs `f` on the filed handle of the sandbox, under the registry's lock: only for a call
    /// that does not block.
    pub fn with<R>(&self, sandbox: &SandboxId, f: impl FnOnce(&LiveVm<V>) -> R) -> Option<R> {
        self.vms.lock().get(sandbox).map(f)
    }

    /// The sandboxes whose handles are filed.
    pub fn sandboxes(&self) -> Vec<(SandboxId, BackendId, ExecutionGeneration)> {
        self.vms
            .lock()
            .iter()
            .map(|(sandbox, live)| (*sandbox, live.backend_id, live.generation))
            .collect()
    }

    /// Records the launch a started VMM holds.
    pub fn launched(&self, backend_id: BackendId, launch: Launch) {
        self.launches.lock().insert(backend_id, launch);
    }

    /// Marks a VMM exited and takes its launch out for its release.
    pub fn exited(&self, backend_id: &BackendId) -> Option<Launch> {
        self.launches.lock().remove(backend_id).map(|mut launch| {
            launch.exited = true;
            launch
        })
    }

    /// Runs `f` on a VMM's launch.
    pub fn with_launch<R>(
        &self,
        backend_id: &BackendId,
        f: impl FnOnce(&mut Launch) -> R,
    ) -> Option<R> {
        self.launches.lock().get_mut(backend_id).map(f)
    }

    /// The count of launches held.
    pub fn launch_count(&self) -> usize {
        self.launches.lock().len()
    }

    /// The VMMs whose launches are held.
    pub fn launches(&self) -> Vec<(BackendId, SandboxId)> {
        self.launches
            .lock()
            .iter()
            .map(|(backend, launch)| (*backend, launch.sandbox))
            .collect()
    }
}

#[cfg(test)]
#[path = "live.test.rs"]
mod tests;
