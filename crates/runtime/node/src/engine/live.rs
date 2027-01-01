//! Live sandboxes: the VM handles the node holds, and the launches each VMM holds until it exits.
//!
//! A handle is filed while no operation holds it; an operation takes it for its call and files it
//! again where the VM may still exist. A launch (its launch ledger lease, its host memory
//! reservation, what the start laid out) is the VMM's until the VMM exits: a release worker gives
//! it back then, never before. A capture that ends its VMM holds the release until it sealed what
//! the VMM wrote: an exit during the seal only marks the launch, and the seal releases it.

use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use agentrun_guest_wire::operations::HookPoints;
use agentrun_identity::{BackendId, ExecutionGeneration, SandboxId};
use agentrun_launch::{LaunchLease, MemoryReservation};
use agentrun_node_store::SandboxRecord;
use ahash::AHashMap;
use parking_lot::{Condvar, Mutex};

/// A VM handle the node holds, with the run it belongs to.
#[derive(Debug)]
pub struct LiveVm<V> {
    /// The handle.
    pub vm: V,
    /// The VMM.
    pub backend_id: BackendId,
    /// The row's execution generation the VM was started at.
    pub generation: ExecutionGeneration,
    /// The hooks its guest holds, as the guest said once it was restored; none where the row
    /// knows them.
    pub hooks: Option<HookPoints>,
}

impl<V> LiveVm<V> {
    /// Writes into the record of its run which hooks its guest holds, where the guest said so.
    pub(crate) fn note_hooks(&self, record: &mut SandboxRecord) {
        if let Some(hooks) = self.hooks {
            record.before_checkpoint = hooks.before_checkpoint == Some(true);
            record.after_restore = hooks.after_restore == Some(true);
            record.after_restore_owed &= record.after_restore;
        }
    }
}

/// Whether a guest that said `said` of its hooks holds an `after_restore` hook, where the row says
/// `row` of it.
pub(crate) fn holds_after_restore(said: Option<HookPoints>, row: bool) -> bool {
    said.map_or(row, |hooks| hooks.after_restore == Some(true))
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
    /// The lease of the flat memory image the VMM maps.
    pub flat: Option<crate::flat::FlatLease>,
    /// Whether the VMM exited.
    pub exited: bool,
    /// Whether a seal holds the release: the capture's disks are still read from the layout.
    pub sealing: bool,
}

/// A filed handle. A call of its VMM holds this lock and not the registry's: a VMM that is slow
/// to answer holds up its own sandbox alone.
#[derive(Debug)]
struct Filed<V> {
    backend_id: BackendId,
    generation: ExecutionGeneration,
    /// None once an operation took the handle.
    vm: RwLock<Option<LiveVm<V>>>,
}

impl<V> Filed<V> {
    fn new(vm: LiveVm<V>) -> Arc<Self> {
        Arc::new(Filed {
            backend_id: vm.backend_id,
            generation: vm.generation,
            vm: RwLock::new(Some(vm)),
        })
    }

    /// Takes the handle out once the calls that run on it have ended.
    fn take(&self) -> Option<LiveVm<V>> {
        let mut vm = self.vm.write().unwrap_or_else(PoisonError::into_inner);
        vm.take()
    }
}

/// The handles and launches.
#[derive(Debug)]
pub struct Live<V> {
    vms: Mutex<AHashMap<SandboxId, Arc<Filed<V>>>>,
    launches: Mutex<AHashMap<BackendId, Launch>>,
    /// The launches taken out for their release that hold what they gave back still. Locked
    /// before `launches`.
    releasing: Mutex<AHashMap<BackendId, SandboxId>>,
    /// A release is over.
    released: Condvar,
    /// The VMMs that outlive their `SIGKILL`, each with when it was kept.
    outliving: Mutex<AHashMap<BackendId, (LiveVm<V>, Instant)>>,
}

impl<V> Default for Live<V> {
    fn default() -> Self {
        Live {
            vms: Mutex::new(AHashMap::new()),
            launches: Mutex::new(AHashMap::new()),
            releasing: Mutex::new(AHashMap::new()),
            released: Condvar::new(),
            outliving: Mutex::new(AHashMap::new()),
        }
    }
}

impl<V> Live<V> {
    /// Files a handle. A handle already filed for the sandbox is given back: a caller files
    /// only after it took the one before.
    pub fn file(&self, sandbox: SandboxId, vm: LiveVm<V>) -> Option<LiveVm<V>> {
        let before = self.vms.lock().insert(sandbox, Filed::new(vm));
        before.and_then(|filed| filed.take())
    }

    /// Takes the sandbox's handle out for a call. It waits for the calls of [`Live::with`] that
    /// run on it.
    pub fn take(&self, sandbox: &SandboxId) -> Option<LiveVm<V>> {
        let filed = self.vms.lock().remove(sandbox);
        filed.and_then(|filed| filed.take())
    }

    /// The VMM whose handle is filed for the sandbox.
    pub fn filed(&self, sandbox: &SandboxId) -> Option<(BackendId, ExecutionGeneration)> {
        self.vms
            .lock()
            .get(sandbox)
            .map(|live| (live.backend_id, live.generation))
    }

    /// Runs `f` on the filed handle of the sandbox. The handle stays filed, and others read it
    /// meanwhile; whoever takes it waits for `f`.
    pub fn with<R>(&self, sandbox: &SandboxId, f: impl FnOnce(&LiveVm<V>) -> R) -> Option<R> {
        let filed = self.vms.lock().get(sandbox).map(Arc::clone)?;
        let vm = filed.vm.read().unwrap_or_else(PoisonError::into_inner);
        vm.as_ref().map(f)
    }

    /// How many handles are filed.
    pub fn len(&self) -> usize {
        self.vms.lock().len()
    }

    /// The sandboxes whose handles are filed.
    pub fn sandboxes(&self) -> Vec<(SandboxId, BackendId, ExecutionGeneration)> {
        self.vms
            .lock()
            .iter()
            .map(|(sandbox, live)| (*sandbox, live.backend_id, live.generation))
            .collect()
    }

    /// Keeps the handle of a VMM that has its `SIGKILL` and outlives it, until its exit, with
    /// the instant it was kept.
    pub fn outlive(&self, vm: LiveVm<V>) {
        self.outliving
            .lock()
            .insert(vm.backend_id, (vm, Instant::now()));
    }

    /// How many VMMs outlive their `SIGKILL` now, and how long the first of them has.
    pub fn outliving(&self) -> (usize, Duration) {
        let outliving = self.outliving.lock();
        let oldest = outliving.values().map(|(_, kept)| kept.elapsed()).max();
        (outliving.len(), oldest.unwrap_or_default())
    }

    /// Takes the kept handle of a VMM that outlived its `SIGKILL`, where `exited` says it ended,
    /// with how long it was kept.
    pub fn take_outliving(
        &self,
        backend_id: &BackendId,
        exited: impl FnOnce(&LiveVm<V>) -> bool,
    ) -> Option<(LiveVm<V>, Duration)> {
        let mut outliving = self.outliving.lock();
        if !exited(&outliving.get(backend_id)?.0) {
            return None;
        }
        outliving
            .remove(backend_id)
            .map(|(vm, kept)| (vm, kept.elapsed()))
    }

    /// Records the launch a started VMM holds.
    pub fn launched(&self, backend_id: BackendId, launch: Launch) {
        self.launches.lock().insert(backend_id, launch);
    }

    /// Marks a VMM exited and takes its launch out for its release, which [`Live::is_released`]
    /// ends; a launch a seal holds stays for the seal to release.
    pub fn exited(&self, backend_id: &BackendId) -> Option<Launch> {
        let mut releasing = self.releasing.lock();
        let mut launches = self.launches.lock();
        let launch = launches.get_mut(backend_id)?;
        launch.exited = true;
        if launch.sealing {
            return None;
        }
        releasing.insert(*backend_id, launch.sandbox);
        launches.remove(backend_id)
    }

    /// The launch that was taken out holds nothing any more.
    pub fn is_released(&self, backend_id: &BackendId) {
        self.releasing.lock().remove(backend_id);
        self.released.notify_all();
    }

    /// Waits until no launch of `sandbox` is held, at most to `until`; whether that is so.
    pub fn wait_released(&self, sandbox: &SandboxId, until: Instant) -> bool {
        let mut releasing = self.releasing.lock();
        loop {
            let held = releasing.values().any(|of| of == sandbox)
                || (self.launches.lock().values()).any(|launch| launch.sandbox == *sandbox);
            if !held {
                return true;
            }
            if self.released.wait_until(&mut releasing, until).timed_out() {
                return false;
            }
        }
    }

    /// Holds a VMM's launch release for a seal; `false` where no launch is held.
    pub fn hold_release(&self, backend_id: &BackendId) -> bool {
        self.launches
            .lock()
            .get_mut(backend_id)
            .map(|launch| launch.sealing = true)
            .is_some()
    }

    /// Ends a seal's hold: the launch of a VMM that exited meanwhile is taken out for its release.
    pub fn let_release(&self, backend_id: &BackendId) -> Option<Launch> {
        let mut releasing = self.releasing.lock();
        let mut launches = self.launches.lock();
        let launch = launches.get_mut(backend_id)?;
        launch.sealing = false;
        if !launch.exited {
            return None;
        }
        releasing.insert(*backend_id, launch.sandbox);
        launches.remove(backend_id)
    }

    /// Runs `f` on a VMM's launch.
    pub fn with_launch<R>(
        &self,
        backend_id: &BackendId,
        f: impl FnOnce(&mut Launch) -> R,
    ) -> Option<R> {
        self.launches.lock().get_mut(backend_id).map(f)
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
