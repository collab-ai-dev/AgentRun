//! The simulated host: the VMM processes the backend started, its faults and its journal.
//!
//! A [`SimHost`] outlives the [`crate::SimBackend`] that started its processes, as a host outlives
//! a control process: a new backend over the same host (and system directory) is a restarted
//! node, which discovers and adopts the VMs still running.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use agentrun_error::Disposition;
use agentrun_identity::{BackendId, OperationId};
use agentrun_vmm_driver::discovery::{HostView, Presence};
use agentrun_vmm_driver::jail::run_dir::RunDir;
use agentrun_vmm_driver::{ExitSignal, ExitStatus, ExitWatch, FileIdentity};
use agentrun_vmm_ir::{OwnerManifest, VmDescription};
use parking_lot::{Condvar, Mutex};

use crate::fault::{Armed, Call, Fault};
use crate::guest::{GuestWorkload, Server, SimulatedGuest};

/// One driver call as the simulated host saw it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimEvent {
    pub call: &'static str,
    pub op: Option<OperationId>,
    pub backend_id: Option<BackendId>,
    /// None where the call succeeded.
    pub failed: Option<Disposition>,
}

/// The driver calls that the host remembers: a run of thousands of VMs keeps the last of them.
const EVENTS_KEPT: usize = 1 << 16;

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
    /// A capture of the VM was written: an image of every page is refused from then on.
    pub captured: bool,
    /// Whether an earlier capture ran before the one that holds the VM: a VM run again stands
    /// there once more.
    pub captured_before: bool,
    /// The VM's rounds.
    pub rounds: SimRounds,
}

/// What a VM's rounds hold, as the real backends keep it: the rounds taken since the journal was
/// last given back, the journal's sets on disk, a harvest whose answer never came, and whether
/// the rounds ended as failed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct SimRounds {
    pub taken: u32,
    pub journal: Vec<PathBuf>,
    pub unsettled: bool,
    pub failed: bool,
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
    /// When the process started.
    began: Instant,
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
    /// The last [`EVENTS_KEPT`] driver calls.
    events: Mutex<VecDeque<SimEvent>>,
    breakpoints: Mutex<Vec<Breakpoint>>,
    workload: Mutex<Option<Arc<dyn GuestWorkload>>>,
    /// The pages each next round copies, by VM (none: any VM), oldest first.
    round_pages: Mutex<Vec<(Option<BackendId>, u64)>>,
    /// The bytes in use of the host's filesystems, as a scenario filled them.
    disk_used: Mutex<Option<u64>>,
    /// The thousandths of one CPU that each guest uses.
    work_permille: AtomicU64,
}

/// The size of each filesystem of the simulated host: 1 TiB.
pub const SIM_DISK_BYTES: u64 = 1 << 40;

/// Which edge of a driver call a [`Breakpoint`] stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    /// The call's entry, before it does anything.
    Entry,
    /// The call's return, after its effect and before its caller sees the answer.
    Return,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Armed,
    Holding,
    Released,
}

#[derive(Debug)]
struct BreakState {
    call: &'static str,
    edge: Edge,
    vm: Option<BackendId>,
    phase: Mutex<Phase>,
    changed: Condvar,
}

/// A breakpoint at a driver call, as a debugger sets one at a VMM driver operation: the first
/// thread that reaches the call's edge stops there and is held until [`Breakpoint::release`].
/// A thread never released never runs again, as the thread of a process killed at the
/// breakpoint.
#[derive(Clone, Debug)]
pub struct Breakpoint {
    state: Arc<BreakState>,
}

impl Breakpoint {
    /// The driver call it names.
    pub fn call(&self) -> &'static str {
        self.state.call
    }

    /// Waits until a thread stopped at the breakpoint; false if none did within `timeout`.
    pub fn wait_held(&self, timeout: Duration) -> bool {
        let mut phase = self.state.phase.lock();
        if *phase == Phase::Armed {
            let _ = self.state.changed.wait_for(&mut phase, timeout);
        }
        *phase != Phase::Armed
    }

    /// Whether a thread stopped at the breakpoint.
    pub fn held(&self) -> bool {
        *self.state.phase.lock() != Phase::Armed
    }

    /// Lets the held thread (and every later one) go on.
    pub fn release(&self) {
        *self.state.phase.lock() = Phase::Released;
        self.state.changed.notify_all();
    }

    fn stop_here(&self) {
        let mut phase = self.state.phase.lock();
        *phase = Phase::Holding;
        self.state.changed.notify_all();
        while *phase == Phase::Holding {
            self.state.changed.wait(&mut phase);
        }
    }
}

/// The hosts of this process, by the system directory of the node that runs on each.
static SHARED: OnceLock<Mutex<HashMap<PathBuf, SimHost>>> = OnceLock::new();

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

    /// The host of the node whose system directory is `system_dir`, the same one for every
    /// control process of this OS process: a control process that stops and starts again
    /// within one process (a restart) finds the VMs its predecessor left running.
    pub fn shared(system_dir: &Path) -> SimHost {
        let hosts = SHARED.get_or_init(|| Mutex::new(HashMap::new()));
        hosts
            .lock()
            .entry(system_dir.to_path_buf())
            .or_default()
            .clone()
    }

    /// Runs `workload` behind the agent port of every guest this host starts from now on, in
    /// place of the built-in agent that runs no workload, and behind the forward port where the
    /// workload serves forwards.
    pub fn run_workload(&self, workload: Arc<dyn GuestWorkload>) {
        *self.inner.workload.lock() = Some(workload);
    }

    pub(crate) fn workload(&self) -> Option<Arc<dyn GuestWorkload>> {
        self.inner.workload.lock().clone()
    }

    /// Stops the next driver call named `call` (`create`, `restore`, `adopt`, `suspend`,
    /// `snapshot`, `checkpoint`, `checkpoint_held`, `resume_held`, `resize`, `kill`, `end`) at
    /// `edge`, of any VM where `vm` is none.
    pub fn break_at(&self, call: &'static str, edge: Edge, vm: Option<BackendId>) -> Breakpoint {
        let breakpoint = Breakpoint {
            state: Arc::new(BreakState {
                call,
                edge,
                vm,
                phase: Mutex::new(Phase::Armed),
                changed: Condvar::new(),
            }),
        };
        self.inner.breakpoints.lock().push(breakpoint.clone());
        breakpoint
    }

    /// A driver call reached `edge`: a breakpoint armed there holds the thread.
    pub(crate) fn reach(&self, call: &'static str, edge: Edge, vm: Option<BackendId>) {
        let hit = {
            let mut breakpoints = self.inner.breakpoints.lock();
            let index = breakpoints.iter().position(|breakpoint| {
                let state = &breakpoint.state;
                state.call == call
                    && state.edge == edge
                    && (state.vm.is_none() || state.vm == vm)
                    && *state.phase.lock() == Phase::Armed
            });
            index.map(|index| breakpoints.remove(index))
        };
        if let Some(breakpoint) = hit {
            breakpoint.stop_here();
        }
    }

    /// Fills each filesystem of the host to `used` bytes of its [`SIM_DISK_BYTES`], as a filler
    /// file would; none empties them again.
    pub fn fill_disk(&self, used: Option<u64>) {
        *self.inner.disk_used.lock() = used.map(|used| used.min(SIM_DISK_BYTES));
    }

    /// A filesystem of the host, as its measurement reads it: its size and the bytes still
    /// available. The host's filesystems are empty until a scenario fills them.
    pub fn disk(&self) -> (u64, u64) {
        let used = self.inner.disk_used.lock().unwrap_or(0);
        (SIM_DISK_BYTES, SIM_DISK_BYTES - used)
    }

    /// Has every guest of the host use `permille` thousandths of one CPU since its VMM started, as
    /// the VMM's usage states it. Until a scenario says so they use none.
    pub fn work(&self, permille: u64) {
        self.inner.work_permille.store(permille, Ordering::Relaxed);
    }

    /// The CPU time that the VMM of `process` has used.
    pub(crate) fn cpu_usec(&self, process: &SimProcess) -> u64 {
        let ran = u64::try_from(process.began.elapsed().as_micros()).unwrap_or(u64::MAX);
        let permille = self.inner.work_permille.load(Ordering::Relaxed);
        ran.saturating_mul(permille) / 1_000
    }

    /// Scripts the pages the next rounds copy, one value a round, for one VM or (none) any: the
    /// guest's write rate as the rounds see it. A round with no scripted value copies the
    /// default: an eighth of the guest's pages at its first round, 64 pages at each later one.
    pub fn script_rounds(&self, vm: Option<BackendId>, pages: &[u64]) {
        self.inner
            .round_pages
            .lock()
            .extend(pages.iter().map(|pages| (vm, *pages)));
    }

    pub(crate) fn take_round_pages(&self, vm: BackendId) -> Option<u64> {
        let mut scripted = self.inner.round_pages.lock();
        let index = scripted
            .iter()
            .position(|(for_vm, _)| for_vm.is_none() || *for_vm == Some(vm))?;
        Some(scripted.remove(index).1)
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

    /// The driver calls so far, in order: the last 65,536 of them.
    pub fn events(&self) -> Vec<SimEvent> {
        self.inner.events.lock().iter().cloned().collect()
    }

    pub(crate) fn record(
        &self,
        call: &'static str,
        op: Option<OperationId>,
        backend_id: Option<BackendId>,
        failed: Option<Disposition>,
    ) {
        let mut events = self.inner.events.lock();
        if events.len() == EVENTS_KEPT {
            events.pop_front();
        }
        events.push_back(SimEvent {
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

    /// The VMM process is stopped (`SIGSTOP`): its guest's vCPUs run no more and its agent
    /// answers nothing, until [`SimHost::continue_vmm`]; its state is unchanged.
    pub fn stop_vmm(&self, backend_id: BackendId) -> bool {
        match self.find(backend_id) {
            Some(process) if !process.exited() => {
                process.guest.set_running(false);
                true
            }
            _ => false,
        }
    }

    /// The stopped VMM process runs again (`SIGCONT`): its guest runs where its VM does.
    pub fn continue_vmm(&self, backend_id: BackendId) -> bool {
        match self.find(backend_id) {
            Some(process) if !process.exited() => {
                process
                    .guest
                    .set_running(process.vm_state() == VmState::Running);
                true
            }
            _ => false,
        }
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

    fn process_of(&self, backend_id: BackendId) -> Option<Arc<SimProcess>> {
        let processes = self.inner.processes.lock();
        processes
            .values()
            .find(|process| process.backend_id == backend_id && !process.exited())
            .cloned()
    }

    /// Whether a process of `backend_id` lives, as the leaf of a real one tells it.
    pub(crate) fn in_leaf(&self, backend_id: BackendId) -> Presence {
        match self.process_of(backend_id) {
            Some(_) => Presence::There,
            None => Presence::NotThere,
        }
    }

    /// Ends the process of `backend_id`, whatever names it.
    pub(crate) fn end_leaf(&self, backend_id: BackendId) {
        if let Some(process) = self.process_of(backend_id) {
            process.exit(ExitStatus::KILLED);
            self.reap(process.pid);
        }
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
                captured: false,
                captured_before: false,
                rounds: SimRounds::default(),
            }),
            began: Instant::now(),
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
