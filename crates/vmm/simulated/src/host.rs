//! The simulated host: the VMM processes the backend started, its faults and its journal.
//!
//! A [`SimHost`] outlives the [`crate::SimBackend`] that started its processes, as a host outlives
//! a control process: a new backend over the same host (and system directory) is a restarted
//! node, which discovers and adopts the VMs still running.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use agentrun_error::Disposition;
use agentrun_identity::{BackendId, OperationId};
use agentrun_vmm_driver::discovery::HostView;
use agentrun_vmm_driver::jail::run_dir::RunDir;
use agentrun_vmm_driver::{ExitSignal, ExitStatus, ExitWatch, FileIdentity};
use agentrun_vmm_ir::{OwnerManifest, VmDescription};
use parking_lot::Mutex;

use crate::fault::{Armed, Call, Fault};
use crate::guest::{Server, SimulatedGuest};

/// One driver call as the simulated host saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimEvent {
    pub call: &'static str,
    pub op: Option<OperationId>,
    pub backend_id: Option<BackendId>,
    /// None where the call succeeded.
    pub failed: Option<Disposition>,
}

/// Where a simulated VM stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VmState {
    /// The vCPUs run.
    Running,
    /// Paused by `suspend` (or a pause whose outcome is unknown).
    Suspended,
    /// Restored, its vCPUs not yet run.
    Restored,
    /// Paused by a held checkpoint, or a capture whose resume failed.
    Held,
    /// A start whose request failed: the process lives and runs no guest.
    Unconfigured,
    /// The process exited.
    Exited,
}

#[derive(Debug)]
pub(crate) struct ProcState {
    pub vm: VmState,
    pub manifest: OwnerManifest,
}

/// One simulated VMM process.
#[derive(Debug)]
pub(crate) struct SimProcess {
    pub pid: u32,
    pub start_ticks: u64,
    pub backend_id: BackendId,
    pub run_dir: RunDir,
    pub netns: FileIdentity,
    pub guest: Arc<SimulatedGuest>,
    pub state: Mutex<ProcState>,
    exit: ExitSignal,
    servers: Mutex<Vec<Server>>,
}

impl SimProcess {
    /// The VM's state.
    pub fn vm_state(&self) -> VmState {
        self.state.lock().vm
    }

    /// Moves the VM to a state; the guest's vCPUs run exactly in `Running`.
    pub fn set_state(&self, vm: VmState) {
        self.state.lock().vm = vm;
        self.guest.set_running(vm == VmState::Running);
    }

    /// The VM's description.
    pub fn description(&self) -> VmDescription {
        self.state.lock().manifest.spec.clone()
    }

    /// The process exits: its sockets stop, its guest ends, its exit fires.
    pub fn exit(&self, status: ExitStatus) {
        for server in self.servers.lock().drain(..) {
            server.stop();
        }
        self.state.lock().vm = VmState::Exited;
        self.guest.end();
        self.exit.fire(status);
    }

    pub fn exited(&self) -> bool {
        self.exit.fired()
    }

    pub fn watch(&self) -> ExitWatch {
        self.exit.watch()
    }
}

#[derive(Debug, Default)]
struct Inner {
    processes: Mutex<HashMap<u32, Arc<SimProcess>>>,
    next_pid: AtomicU32,
    ticks: AtomicU64,
    faults: Mutex<Vec<Armed>>,
    events: Mutex<Vec<SimEvent>>,
}

/// The simulated host. Cloning it shares it.
#[derive(Clone, Debug)]
pub struct SimHost {
    inner: Arc<Inner>,
}

impl Default for SimHost {
    fn default() -> Self {
        SimHost::new()
    }
}

impl SimHost {
    /// An empty host.
    pub fn new() -> Self {
        let inner = Inner::default();
        inner.next_pid.store(10_000, Ordering::SeqCst);
        inner.ticks.store(1_000, Ordering::SeqCst);
        SimHost {
            inner: Arc::new(inner),
        }
    }

    /// Arms a fault for the next VM that makes its call.
    pub fn inject(&self, fault: Fault) {
        self.inner.faults.lock().push(Armed { fault, vm: None });
    }

    /// Arms a fault for one VM's next call of its kind.
    pub fn inject_for(&self, vm: BackendId, fault: Fault) {
        self.inner.faults.lock().push(Armed {
            fault,
            vm: Some(vm),
        });
    }

    /// The faults armed and not yet met.
    pub fn armed(&self) -> usize {
        self.inner.faults.lock().len()
    }

    pub(crate) fn take_fault(&self, call: Call, vm: Option<BackendId>) -> Option<Fault> {
        let mut faults = self.inner.faults.lock();
        let index = faults.iter().position(|armed| {
            armed.fault.applies_to(call) && (armed.vm.is_none() || armed.vm == vm)
        })?;
        Some(faults.remove(index).fault)
    }

    /// Every driver call so far, in order.
    pub fn events(&self) -> Vec<SimEvent> {
        self.inner.events.lock().clone()
    }

    pub(crate) fn record(
        &self,
        call: &'static str,
        op: Option<OperationId>,
        backend_id: Option<BackendId>,
        failed: Option<Disposition>,
    ) {
        self.inner.events.lock().push(SimEvent {
            call,
            op,
            backend_id,
            failed,
        });
    }

    /// The guest of a live VM.
    pub fn guest(&self, backend_id: BackendId) -> Option<Arc<SimulatedGuest>> {
        self.find(backend_id)
            .map(|process| Arc::clone(&process.guest))
    }

    /// The state of a VM whose process the host still holds.
    pub fn vm_state(&self, backend_id: BackendId) -> Option<VmState> {
        self.find(backend_id).map(|process| process.vm_state())
    }

    /// The backend IDs of the processes still running.
    pub fn live(&self) -> Vec<BackendId> {
        let mut live: Vec<BackendId> = self
            .inner
            .processes
            .lock()
            .values()
            .filter(|process| !process.exited())
            .map(|process| process.backend_id)
            .collect();
        live.sort();
        live
    }

    /// The VMM dies on its own (a crash): its exit fires and its run directory stays.
    pub fn crash(&self, backend_id: BackendId) -> bool {
        match self.find(backend_id) {
            Some(process) if !process.exited() => {
                process.exit(ExitStatus::Signaled(11));
                true
            }
            _ => false,
        }
    }

    fn find(&self, backend_id: BackendId) -> Option<Arc<SimProcess>> {
        self.inner
            .processes
            .lock()
            .values()
            .find(|process| process.backend_id == backend_id)
            .cloned()
    }

    pub(crate) fn process(&self, pid: u32) -> Option<Arc<SimProcess>> {
        self.inner.processes.lock().get(&pid).cloned()
    }

    /// Starts a process: a pid, start ticks, and its sockets' servers.
    pub(crate) fn spawn(
        &self,
        backend_id: BackendId,
        run_dir: RunDir,
        netns: FileIdentity,
        guest: Arc<SimulatedGuest>,
        servers: Vec<Server>,
        manifest: impl FnOnce(u32, u64) -> OwnerManifest,
    ) -> Arc<SimProcess> {
        let pid = self.inner.next_pid.fetch_add(1, Ordering::SeqCst);
        let start_ticks = self.inner.ticks.fetch_add(1, Ordering::SeqCst);
        let (exit, _) = ExitSignal::new();
        let process = Arc::new(SimProcess {
            pid,
            start_ticks,
            backend_id,
            run_dir,
            netns,
            guest,
            state: Mutex::new(ProcState {
                vm: VmState::Unconfigured,
                manifest: manifest(pid, start_ticks),
            }),
            exit,
            servers: Mutex::new(servers),
        });
        self.inner
            .processes
            .lock()
            .insert(pid, Arc::clone(&process));
        process
    }

    /// Forgets an exited process.
    pub(crate) fn reap(&self, pid: u32) {
        let mut processes = self.inner.processes.lock();
        if processes.get(&pid).is_some_and(|process| process.exited()) {
            processes.remove(&pid);
        }
    }

    pub(crate) fn view(&self) -> SimHostView<'_> {
        SimHostView { host: self }
    }
}

/// The host as discovery reads it.
#[derive(Debug)]
pub(crate) struct SimHostView<'a> {
    host: &'a SimHost,
}

impl HostView for SimHostView<'_> {
    fn start_ticks(&self, pid: u32) -> Option<u64> {
        self.host
            .process(pid)
            .filter(|process| !process.exited())
            .map(|process| process.start_ticks)
    }

    fn process_netns(&self, pid: u32) -> Option<FileIdentity> {
        self.host
            .process(pid)
            .filter(|process| !process.exited())
            .map(|process| process.netns)
    }

    fn process_uid(&self, _pid: u32) -> Option<u32> {
        None
    }
}
