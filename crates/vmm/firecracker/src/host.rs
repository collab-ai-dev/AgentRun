//! The node's host: VMM processes spawned into their cgroup leaves through the spawn block, the
//! stock of pre-spawned processes, the leaves' files, and the owners of lent files.
//!
//! Everything here acts on Linux: off Linux a spawn answers `unsupported` and the `/proc` and
//! cgroup reads find nothing, so the crate builds and its logic is tested everywhere.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::fs::{DirBuilderExt, FileExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_error::Disposition;
use agentrun_identity::{BackendId, BackendKind, ProcessEpoch};
use agentrun_telemetry::FailureTracker;
use agentrun_vmm_driver::discovery::{
    HostView, PoolLeftover, parse_start_ticks, parse_status_uid, remove_run_dir,
};
use agentrun_vmm_driver::jail::account::{AccountConfig, VmmAccount, share_file};
use agentrun_vmm_driver::jail::capture_dir::{self, CAPTURE_DIR};
use agentrun_vmm_driver::jail::cgroup::{
    CgroupLeaf, CgroupTree, CpuShare, LeafKeeper, cpu_max, left_by_others,
};
use agentrun_vmm_driver::jail::ruleset::{RulesetInputs, RulesetPlan, negotiate};
use agentrun_vmm_driver::jail::run_dir::{API_SOCKET, RunDir, VMS_DIR};
use agentrun_vmm_driver::pool::{
    BuildOutcome, HotPace, PoolConfig, PoolMarker, ProcessPool, Reservation, Take,
};
use agentrun_vmm_driver::spawn::{SpawnDiagnostics, spawn_wait_error, wait_for_api_socket};
use agentrun_vmm_driver::{DriverError, ExitSignal, ExitWatch, FileIdentity, VmUsage};
use agentrun_vmm_ir::{JailNetwork, JailShape, OwnerManifest};
use parking_lot::Mutex;
use tokio::runtime::Handle;

use crate::process::{Adopted, LaunchRequest, Launched, VmmHost, VmmProcess};
use crate::spawn::{SpawnBlock, SpawnInputs, execute};

/// How long a refill pass sleeps when it has nothing to build.
const REFILL_IDLE: Duration = Duration::from_millis(20);

/// The node host's settings.
#[derive(Clone, Debug)]
pub struct NodeHostConfig {
    pub system_dir: PathBuf,
    pub binary: PathBuf,
    pub cgroups: CgroupTree,
    pub account: AccountConfig,
    /// The kernel's Landlock ABI.
    pub landlock_abi: u32,
    /// The ruleset's grants other than the run and delta directories.
    pub ruleset: RulesetInputs,
    /// Each data directory's delta root, the first data directory's first: a VMM spawned before
    /// its VM is known gets `vms/<backend id>` in each, with its `capture/`, and reads and writes
    /// only those.
    pub delta_roots: Vec<PathBuf>,
    /// The node's empty network namespace.
    pub netns: PathBuf,
    pub max_sandbox_connections: u64,
    /// `--direct-io-block-devices`.
    pub direct_io: bool,
    pub pool: PoolConfig,
    /// The shapes the stock keeps: a jail's shape takes only inline spawns.
    pub stock: Vec<JailShape>,
    /// The threads that can spawn at once.
    pub spawn_threads: usize,
    /// The empty leaves kept ready for inline spawns (`pool.process.ready_leaves`).
    pub ready_leaves: usize,
    /// The wait for a new process's socket.
    pub api_ready: Duration,
    /// Whether the node runs as user 0 and gives lent files to VMM accounts.
    pub change_owners: bool,
}

/// A VMM process this node spawned or adopted, watched through its pidfd.
#[derive(Debug)]
pub struct NodeProcess {
    pid: u32,
    start_ticks: u64,
    pidfd: OwnedFd,
    signal: ExitSignal,
    killed: AtomicBool,
}

impl NodeProcess {
    /// A process of `pidfd`, whose exit a task on `runtime` watches.
    pub fn watch(
        pid: u32,
        start_ticks: u64,
        pidfd: OwnedFd,
        runtime: &Handle,
    ) -> io::Result<Arc<Self>> {
        let (signal, _) = ExitSignal::new();
        let process = Arc::new(NodeProcess {
            pid,
            start_ticks,
            pidfd,
            signal,
            killed: AtomicBool::new(false),
        });
        watch_exit(&process, runtime)?;
        Ok(process)
    }

    #[cfg(target_os = "linux")]
    fn fire(&self, status: Option<agentrun_vmm_driver::ExitStatus>) {
        use agentrun_vmm_driver::ExitStatus;
        let status = status.unwrap_or(if self.killed.load(Ordering::Relaxed) {
            ExitStatus::KILLED
        } else {
            ExitStatus::Exited(-1)
        });
        self.signal.fire(status);
    }
}

#[cfg(target_os = "linux")]
fn watch_exit(process: &Arc<NodeProcess>, runtime: &Handle) -> io::Result<()> {
    use tokio::io::Interest;
    use tokio::io::unix::AsyncFd;
    let fd = process.pidfd.try_clone()?;
    let watched = Arc::clone(process);
    let _guard = runtime.enter();
    #[allow(unsafe_code)]
    // SAFETY: `fd` is an `OwnedFd` the `AsyncFd` takes ownership of: it stays open and names the
    // same pidfd until the `AsyncFd` drops it, and `as_raw_fd` always answers that number.
    let fd = unsafe { AsyncFd::register_with_interest(fd, Interest::READABLE) }
        .map_err(io::Error::from)?;
    runtime.spawn(async move {
        let _ = fd.readable().await;
        // The reap is a blocking call even once the pidfd is readable (the kernel's release of
        // the task): it runs on a blocking thread, never on a runtime worker.
        let pidfd = fd.into_inner();
        let status = tokio::task::spawn_blocking(move || reap(pidfd.as_fd()))
            .await
            .ok()
            .flatten();
        watched.fire(status);
    });
    Ok(())
}

/// Reaps the process of `pidfd`: its status, or none where it is no child of this process (an
/// adopted VMM) or was reaped already.
#[cfg(target_os = "linux")]
fn reap(pidfd: BorrowedFd<'_>) -> Option<agentrun_vmm_driver::ExitStatus> {
    let status = rustix::process::waitid(
        rustix::process::WaitId::PidFd(pidfd),
        rustix::process::WaitIdOptions::EXITED,
    )
    .ok()??;
    status
        .exit_status()
        .map(agentrun_vmm_driver::ExitStatus::Exited)
        .or_else(|| {
            status
                .terminating_signal()
                .map(agentrun_vmm_driver::ExitStatus::Signaled)
        })
}

#[cfg(not(target_os = "linux"))]
fn watch_exit(process: &Arc<NodeProcess>, runtime: &Handle) -> io::Result<()> {
    let _ = (process, runtime);
    Err(unsupported_io())
}

#[cfg(not(target_os = "linux"))]
fn unsupported_io() -> io::Error {
    io::Error::new(
        io::ErrorKind::Unsupported,
        "a VMM process runs only on Linux",
    )
}

impl VmmProcess for NodeProcess {
    fn pid(&self) -> u32 {
        self.pid
    }

    fn start_ticks(&self) -> u64 {
        self.start_ticks
    }

    fn kill(&self) -> io::Result<()> {
        self.killed.store(true, Ordering::Relaxed);
        #[cfg(target_os = "linux")]
        {
            rustix::process::pidfd_send_signal(&self.pidfd, rustix::process::Signal::KILL)
                .map_err(io::Error::from)
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err(unsupported_io())
        }
    }

    fn exit(&self) -> ExitWatch {
        self.signal.watch()
    }

    fn exit_fd(&self) -> Option<BorrowedFd<'_>> {
        Some(self.pidfd.as_fd())
    }

    fn take_fd(&self, number: i32) -> io::Result<OwnedFd> {
        #[cfg(target_os = "linux")]
        {
            rustix::process::pidfd_getfd(
                &self.pidfd,
                number,
                rustix::process::PidfdGetfdFlags::empty(),
            )
            .map_err(io::Error::from)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = number;
            Err(unsupported_io())
        }
    }

    fn set_oom_score_adj(&self, score: i32) -> io::Result<()> {
        fs::write(
            format!("/proc/{}/oom_score_adj", self.pid),
            score.to_string(),
        )
    }
}

/// The host as `/proc` shows it; off Linux it finds no process.
#[derive(Clone, Copy, Debug, Default)]
pub struct ProcView;

impl HostView for ProcView {
    fn start_ticks(&self, pid: u32) -> Option<u64> {
        parse_start_ticks(&fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
    }

    fn process_netns(&self, pid: u32) -> Option<FileIdentity> {
        FileIdentity::of_path(Path::new(&format!("/proc/{pid}/ns/net"))).ok()
    }

    fn process_uid(&self, pid: u32) -> Option<u32> {
        parse_status_uid(&fs::read_to_string(format!("/proc/{pid}/status")).ok()?)
    }
}

/// The node's host.
#[derive(Debug)]
pub struct NodeHost {
    config: NodeHostConfig,
    runtime: Handle,
    block: SpawnBlock,
    pool: Mutex<ProcessPool<Launched>>,
    /// The ready leaves and the retired ones, kept on a thread of their own (`fc-leaves`).
    leaves: Arc<LeafKeeper<CgroupLeaf>>,
    start: u64,
    sequence: Arc<AtomicU64>,
    view: ProcView,
    /// The refill's workers: each plans, builds and settles one unit at a time.
    refill: Mutex<Vec<JoinHandle<()>>>,
    stopping: Arc<AtomicBool>,
    me: Weak<NodeHost>,
    failures: FailureTracker,
    /// Where the jailed partitions' refill takes the network slots their processes are born
    /// holding; none until the node names it (a jailed build then waits).
    slots: std::sync::RwLock<Option<Arc<dyn agentrun_vmm_driver::SlotSource>>>,
}

impl NodeHost {
    /// A host of these settings. It takes the spawn block the process reserved at its start
    /// ([`SpawnBlock::reserve_at_start`]), else reserves it, so it is then made before the
    /// control process opens anything else.
    pub fn new(config: NodeHostConfig, runtime: Handle) -> Result<Arc<Self>, DriverError> {
        let block = match SpawnBlock::take_reserved(config.spawn_threads) {
            Some(block) => block,
            None => SpawnBlock::reserve(config.spawn_threads).map_err(|error| {
                DriverError::io("the spawn block", Disposition::NotApplied, error)
            })?,
        };
        negotiate(config.landlock_abi)?;
        let mut pool = ProcessPool::new(config.pool, &config.stock, Instant::now())?;
        // A pooled build takes no lock a start waits on (a jailed one takes its jail ready-made
        // from the slot stock, which paces its own builds): it shares only the CPUs.
        pool.pace_hot_work(HotPace::FreeCpus(
            std::thread::available_parallelism().map_or(1, std::num::NonZero::get),
        ));
        let epoch = ProcessEpoch::new_v7();
        let mut start = [0u8; 8];
        start.copy_from_slice(&epoch.as_bytes()[8..]);
        let start = u64::from_be_bytes(start);
        let sequence = Arc::new(AtomicU64::new(1));
        let leaves = {
            let sequence = Arc::clone(&sequence);
            let cgroups = config.cgroups.clone();
            // A ready leaf is named by the backend ID minted when it is made, and is plain.
            LeafKeeper::new(
                config.ready_leaves,
                Box::new(move || {
                    let id = mint_id(&sequence, start).map_err(io::Error::other)?;
                    let leaf = cgroups.leaf(id);
                    make_leaf(&leaf, false)?;
                    Ok((id, leaf))
                }),
                Box::new(remove_leaf_once),
            )
        };
        Ok(Arc::new_cyclic(|me| NodeHost {
            me: me.clone(),
            config,
            runtime,
            block,
            pool: Mutex::new(pool),
            leaves,
            start,
            sequence,
            view: ProcView,
            refill: Mutex::new(Vec::new()),
            stopping: Arc::new(AtomicBool::new(false)),
            failures: FailureTracker::new("the VMM stock's refill", Duration::from_secs(30)),
            slots: std::sync::RwLock::new(None),
        }))
    }

    fn mint(&self) -> Result<BackendId, DriverError> {
        mint_id(&self.sequence, self.start)
    }

    /// A ready leaf for an inline spawn and the backend ID it is named by; none where the
    /// stock is empty (the spawn makes its own).
    pub fn ready_leaf(&self) -> Option<(BackendId, CgroupLeaf)> {
        self.leaves.take()
    }

    /// The ready leaves.
    pub fn ready_leaves(&self) -> usize {
        self.leaves.ready()
    }

    /// The leaves waiting for removal.
    pub fn retired_leaves(&self) -> usize {
        self.leaves.retired()
    }

    /// One pass of the leaf keeper on the calling thread: at most one removal, then at most one
    /// make.
    pub fn leaf_pass(&self) -> bool {
        self.leaves.run_pass()
    }

    /// Retires the leaves another start of this backend left that no run directory names:
    /// recovery has removed the run directories of gone VMMs by now, and discovery adopts the
    /// rest.
    fn retire_leftover_leaves(&self) {
        let names = match self.config.cgroups.leaf_names() {
            Ok(names) => names,
            Err(error) => {
                tracing::warn!(%error, "the leaves a previous process left cannot be listed");
                return;
            }
        };
        let left = left_by_others(&names, BackendKind::Firecracker, self.start, |id| {
            RunDir::new(&self.config.system_dir, id).path().exists()
        });
        self.leaves.retire_left(
            left.into_iter()
                .map(|id| self.config.cgroups.leaf(id))
                .collect(),
        );
    }

    /// Spawns one process of a shape, with these TAP queues, and waits for its socket. An
    /// inline spawn takes a ready leaf and its backend ID where the stock has one (`inline`);
    /// a refill's build mints its own ID and makes its own leaf.
    fn spawn(
        &self,
        shape: JailShape,
        taps: &[BorrowedFd<'_>],
        chain_dir: Option<&Path>,
        deadline: Instant,
        inline: bool,
    ) -> Result<Launched, DriverError> {
        let not_applied = |what: &str, error: io::Error| {
            DriverError::io(
                "the VMM's spawn",
                Disposition::NotApplied,
                io::Error::new(error.kind(), format!("{what}: {error}")),
            )
        };
        let ready = if inline { self.ready_leaf() } else { None };
        let ready_leaf = ready.is_some();
        let (backend_id, leaf) = match ready {
            Some(ready) => ready,
            None => {
                let backend_id = self.mint()?;
                (backend_id, self.config.cgroups.leaf(backend_id))
            }
        };
        let run_dir = RunDir::new(&self.config.system_dir, backend_id);
        // A process made for no start's own chain directory gets `vms/<backend id>` of every
        // delta root, made here: a start that takes it lays its disks out in one of them.
        let own_dirs = match chain_dir {
            Some(_) => Vec::new(),
            None => own_delta_dirs(&self.config.delta_roots, backend_id),
        };
        // A failed spawn's leaf is retired, never reused: a killed process whose exit was not
        // seen gives it 5 s to empty.
        let undo = |process: Option<&dyn VmmProcess>| {
            let killed = process.is_some_and(|process| {
                let _ = process.kill();
                process.exit().wait(Duration::from_secs(2)).is_none()
            });
            let _ = run_dir.remove();
            self.leaves.retire(leaf.clone(), killed);
            for dir in &own_dirs {
                remove_chain_dir(dir);
            }
        };
        run_dir
            .create(None)
            .map_err(|error| not_applied("make the run directory", error))?;
        if let Err(error) = make_own_dirs(&own_dirs) {
            undo(None);
            return Err(not_applied("make the VMM's own directories", error));
        }
        // A ready leaf is plain: a resizable VM's adds its threaded `vcpus` child before the
        // VMM is in it.
        let made = if ready_leaf {
            if shape.resizable {
                make_vcpus(&leaf)
            } else {
                Ok(())
            }
        } else {
            make_leaf(&leaf, shape.resizable)
        };
        if let Err(error) = made {
            undo(None);
            return Err(not_applied("make the cgroup leaf", error));
        }
        let opened = (|| -> io::Result<(File, Option<File>)> {
            let memory_max = OpenOptions::new().write(true).open(leaf.memory_max())?;
            let vcpus = if shape.resizable {
                Some(OpenOptions::new().write(true).open(leaf.vcpu_threads())?)
            } else {
                None
            };
            Ok((memory_max, vcpus))
        })();
        let (memory_max, vcpus) = match opened {
            Ok(files) => files,
            Err(error) => {
                undo(None);
                return Err(not_applied("open the leaf's files", error));
            }
        };
        let mut gives: Vec<BorrowedFd<'_>> = taps.to_vec();
        if let Some(vcpus) = &vcpus {
            gives.push(vcpus.as_fd());
        }
        let mut ruleset = self.config.ruleset.clone();
        ruleset.run_dir = run_dir.path().to_path_buf();
        // The VM's chain directory where the start names one, else the process's own in every
        // delta root: no other VM's directory. The VMM makes no file in a `capture/`: it opens
        // what the node links there, which the delta directory's grant covers.
        match chain_dir {
            Some(dir) => ruleset.delta_dir = Some(dir.to_path_buf()),
            None => {
                ruleset.delta_dir = own_dirs.first().cloned();
                ruleset.other_delta_dirs = own_dirs.iter().skip(1).cloned().collect();
            }
        }
        let abi = negotiate(self.config.landlock_abi)?;
        let spawned = (|| {
            let given = self
                .block
                .give(&gives, deadline)
                .map_err(|error| not_applied("lease spawn slots", error))?;
            let plan = SpawnInputs {
                binary: self.config.binary.clone(),
                backend_id,
                run_dir: &run_dir,
                leaf: &leaf,
                netns: self.config.netns.clone(),
                ruleset: RulesetPlan::new(abi, &ruleset),
                account: self.config.account,
                max_sandbox_connections: self.config.max_sandbox_connections,
                slots: given.slots().to_vec(),
                tap_queues: taps.len(),
                vcpu_cgroup: vcpus.is_some(),
                direct_io: self.config.direct_io,
            }
            .plan()?;
            let spawned = execute(&plan).map_err(|error| not_applied("spawn", error))?;
            drop(given);
            Ok::<_, DriverError>(spawned)
        })();
        let spawned = match spawned {
            Ok(spawned) => spawned,
            Err(error) => {
                undo(None);
                return Err(error);
            }
        };
        let started = Instant::now();
        let pid = spawned.pid;
        let start_ticks = self.view.start_ticks(pid).unwrap_or(0);
        let process: Arc<dyn VmmProcess> =
            match NodeProcess::watch(pid, start_ticks, spawned.pidfd, &self.runtime) {
                Ok(process) => process,
                Err(error) => {
                    undo(None);
                    return Err(not_applied("watch the VMM's exit", error));
                }
            };
        let socket = run_dir.vmm_dir().join(API_SOCKET);
        let watch = process.exit();
        let waited = wait_for_api_socket(
            &socket,
            started,
            self.config.api_ready,
            process.exit_fd(),
            || watch.status(),
        );
        if let Err(error) = waited {
            let diagnostics = SpawnDiagnostics::collect(
                pid,
                Some(leaf.path()),
                Some(&run_dir.vmm_dir().join("vmm.log")),
            );
            undo(Some(process.as_ref()));
            return Err(spawn_wait_error(error, &diagnostics));
        }
        let account = if self.config.change_owners {
            Some(self.config.account.account(pid)?)
        } else {
            None
        };
        Ok(Launched {
            backend_id,
            run_dir,
            leaf,
            process,
            memory_max: Some(memory_max),
            account,
            pooled: false,
            oom_score_adj: 0,
            own_dirs,
            slot: None,
        })
    }

    /// Builds one stocked process and marks its run directory.
    fn build(
        &self,
        shape: JailShape,
        slot: Option<&agentrun_vmm_driver::PooledSlot>,
    ) -> Result<Launched, DriverError> {
        let deadline = Instant::now() + self.config.api_ready;
        let taps: Vec<BorrowedFd<'_>> = slot.iter().map(|slot| slot.queue.as_fd()).collect();
        let mut launched = self.spawn(shape, &taps, None, deadline, false)?;
        launched.slot = slot.map(|slot| slot.token);
        let marker = PoolMarker {
            pid: launched.process.pid(),
            start_ticks: launched.process.start_ticks(),
            jail: shape,
        };
        let written = serde_json::to_vec(&marker)
            .map_err(io::Error::other)
            .and_then(|bytes| fs::write(launched.run_dir.pool_marker(), bytes));
        if let Err(error) = written {
            self.end_units(vec![launched]);
            return Err(DriverError::io(
                "the stock's marker",
                Disposition::NotApplied,
                error,
            ));
        }
        launched.pooled = true;
        Ok(launched)
    }

    /// One unit of the refill: plans one build, builds it and settles it. False where nothing
    /// is to build now.
    pub fn refill_one(&self) -> bool {
        let Some(reservation) = self.pool.lock().plan_build(Instant::now()) else {
            return false;
        };
        self.build_and_settle(reservation);
        true
    }

    fn build_and_settle(&self, reservation: Reservation) {
        let started = Instant::now();
        let shape = reservation.shape();
        // A jailed process is born holding a ready slot's TAP queue; with none ready its
        // partition backs off and looks again, and nothing is reported as a failure.
        let network = if shape.network == JailNetwork::Jailed {
            match self.slot_source().and_then(|source| source.take_ready()) {
                Some(slot) => Some(slot),
                None => {
                    self.pool
                        .lock()
                        .settle(reservation, BuildOutcome::Deferred, Instant::now());
                    return;
                }
            }
        } else {
            None
        };
        let outcome = match self.build(shape, network.as_ref()) {
            Ok(slot) => {
                self.failures.success();
                BuildOutcome::Built {
                    slot,
                    took: started.elapsed(),
                }
            }
            Err(error) => {
                self.failures.failure(&error);
                if let Some(slot) = &network {
                    self.slot_returned(slot.token);
                }
                BuildOutcome::Failed
            }
        };
        // The process holds its own copy of the queue now.
        drop(network);
        let back = self
            .pool
            .lock()
            .settle(reservation, outcome, Instant::now());
        if let Some(unit) = back {
            self.end_units(vec![unit]);
        }
    }

    /// The refill's housekeeping: ends what is past its target. The leaves are the keeper's.
    pub fn keep_house(&self) {
        let surplus = self.pool.lock().tick(Instant::now());
        self.end_units(surplus);
    }

    /// Ends units together: every `SIGKILL` first, then every wait, since processes with a KVM
    /// VM exit only once the kernel has torn their VMs down and processes killed together share
    /// that wait. Each unit's run directory goes with it, and its leaf is retired.
    fn end_units(&self, units: Vec<Launched>) {
        for unit in &units {
            let _ = unit.process.kill();
        }
        for unit in units {
            let exited = unit.process.exit().wait(Duration::from_secs(2)).is_some();
            let _ = unit.run_dir.remove();
            self.leaves.retire(unit.leaf.clone(), !exited);
            for dir in &unit.own_dirs {
                remove_chain_dir(dir);
            }
            // A pooled process killed with no VM sent nothing on its queue: its slot goes back
            // to the stock at its kill.
            if let Some(token) = unit.slot {
                self.slot_returned(token);
            }
        }
    }

    /// The source of the jailed partitions' slots, where the node named one.
    fn slot_source(&self) -> Option<Arc<dyn agentrun_vmm_driver::SlotSource>> {
        self.slots
            .read()
            .ok()
            .and_then(|source| source.as_ref().map(Arc::clone))
    }

    /// One pass of the refill: builds what the stock lacks now, each build settled as it ends,
    /// then keeps house and runs one pass of the leaf keeper.
    pub fn refill_pass(&self) -> bool {
        let reservations = self.pool.lock().plan_builds(Instant::now());
        let built = !reservations.is_empty();
        std::thread::scope(|scope| {
            for reservation in reservations {
                scope.spawn(move || self.build_and_settle(reservation));
            }
        });
        self.keep_house();
        self.leaves.run_pass();
        built
    }

    /// Ends the stock and stops the refill.
    pub fn shutdown(&self) {
        self.stopping.store(true, Ordering::Relaxed);
        let workers = std::mem::take(&mut *self.refill.lock());
        for handle in workers {
            let _ = handle.join();
        }
        let units = self.pool.lock().drain();
        self.end_units(units);
        // The keeper stops after the stock ended, then removes what it holds.
        self.leaves.stop();
        self.leaves.drain();
    }
}

/// The backend ID of the next VMM of the start `start`.
fn mint_id(sequence: &AtomicU64, start: u64) -> Result<BackendId, DriverError> {
    let sequence = sequence.fetch_add(1, Ordering::SeqCst);
    BackendId::new(BackendKind::Firecracker, start, sequence)
        .map_err(|error| DriverError::unsupported("a backend ID", error.to_string()))
}

/// The directories of its own a VMM spawned before its VM is known gets: `vms/<backend id>` of
/// each delta root, in the roots' order.
pub(crate) fn own_delta_dirs(delta_roots: &[PathBuf], backend_id: BackendId) -> Vec<PathBuf> {
    delta_roots
        .iter()
        .map(|root| root.join(VMS_DIR).join(backend_id.to_string()))
        .collect()
}

/// Makes a VMM's own directories before its spawn names them, each with its parents, mode
/// `0755` (`vms/` of a delta root is made with the first: a node's first spawn, a start-up
/// proof, comes before any VM's chain), and in each its `capture/`, this process's alone.
pub(crate) fn make_own_dirs(dirs: &[PathBuf]) -> io::Result<()> {
    for dir in dirs {
        fs::DirBuilder::new()
            .mode(0o755)
            .recursive(true)
            .create(dir)?;
        capture_dir::make(&dir.join(CAPTURE_DIR))?;
    }
    Ok(())
}

/// Which of a process's own directories `own` its VM is laid out in: the one that is its chain
/// directory `chain`, else the first where the VM has no writer; `None` where the chain is in
/// none of them. A chain named through another path or a link still matches: each is compared
/// by device and inode.
pub(crate) fn kept_own_dir(own: &[PathBuf], chain: Option<&Path>) -> Option<usize> {
    use std::os::unix::fs::MetadataExt;
    let Some(chain) = chain else {
        return (!own.is_empty()).then_some(0);
    };
    let identity = |path: &Path| fs::metadata(path).ok().map(|meta| (meta.dev(), meta.ino()));
    let chain = identity(chain)?;
    own.iter().position(|dir| identity(dir) == Some(chain))
}

/// Removes a process's own chain directory and what a start laid out in it.
pub(crate) fn remove_chain_dir(dir: &Path) {
    match fs::remove_dir_all(dir) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            tracing::warn!(dir = %dir.display(), %error, "a VMM's chain directory was not removed");
        }
    }
}

fn make_leaf(leaf: &CgroupLeaf, resizable: bool) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        leaf.make(resizable)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (leaf, resizable);
        Err(unsupported_io())
    }
}

fn make_vcpus(leaf: &CgroupLeaf) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        leaf.make_vcpus()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = leaf;
        Err(unsupported_io())
    }
}

fn remove_leaf_once(leaf: &CgroupLeaf) -> io::Result<()> {
    #[cfg(target_os = "linux")]
    {
        leaf.remove()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = leaf;
        Ok(())
    }
}

fn kill_pidfd(pidfd: &OwnedFd) {
    #[cfg(target_os = "linux")]
    {
        let _ = rustix::process::pidfd_send_signal(pidfd, rustix::process::Signal::KILL);
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pidfd;
    }
}

fn open_pidfd(pid: u32) -> io::Result<OwnedFd> {
    #[cfg(target_os = "linux")]
    {
        let pid = i32::try_from(pid)
            .ok()
            .and_then(rustix::process::Pid::from_raw)
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        rustix::process::pidfd_open(pid, rustix::process::PidfdFlags::empty())
            .map_err(io::Error::from)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        Err(unsupported_io())
    }
}

fn read_key(text: &str, key: &str) -> Option<u64> {
    text.lines().find_map(|line| {
        let (name, value) = line.split_once(' ')?;
        (name == key).then(|| value.trim().parse().ok()).flatten()
    })
}

impl VmmHost for NodeHost {
    fn launch(&self, request: LaunchRequest<'_>) -> Result<Launched, DriverError> {
        // A pooled process reaches no chain directory of a VM's own.
        let stocked = request.tap_queues.is_empty()
            && request.shape.network == JailNetwork::Isolated
            && request.chain_dir.is_none();
        if stocked {
            if let Take::Slot(mut slot) = self.pool.lock().take(request.shape, Instant::now()) {
                if slot.process.exit().status().is_none() {
                    let _ = fs::remove_file(slot.run_dir.pool_marker());
                    slot.pooled = true;
                    return Ok(slot);
                }
                self.end_units(vec![slot]);
            }
        } else if !(request.shape.network == JailNetwork::Jailed && self.slot_source().is_some()) {
            // A start the stock cannot serve (TAP queues, a jailed shape, a chain directory of
            // its own) is a miss of its shape all the same; a jailed start's claim of a pooled
            // process counted its miss already.
            self.pool.lock().unserved(request.shape);
        }
        self.spawn(
            request.shape,
            &request.tap_queues,
            request.chain_dir.as_deref(),
            request.deadline,
            true,
        )
    }

    fn adopt(&self, manifest: &OwnerManifest, run_dir: &RunDir) -> Result<Adopted, DriverError> {
        let refuse = |reason: String| DriverError::AdoptionRefused {
            backend_id: manifest.backend_id.to_string(),
            reason,
            location: snafu::location!(),
        };
        let pidfd = open_pidfd(manifest.pid)
            .map_err(|error| refuse(format!("the pidfd does not open: {error}")))?;
        // The pidfd is of the manifest's process only where its start ticks still match.
        if self.view.start_ticks(manifest.pid) != Some(manifest.process_start_ticks) {
            return Err(refuse("the process is not the manifest's".into()));
        }
        let process = NodeProcess::watch(
            manifest.pid,
            manifest.process_start_ticks,
            pidfd,
            &self.runtime,
        )
        .map_err(|error| refuse(format!("the exit cannot be watched: {error}")))?;
        let leaf = self.config.cgroups.leaf(manifest.backend_id);
        let memory_max = OpenOptions::new().write(true).open(leaf.memory_max()).ok();
        let account = if self.config.change_owners {
            Some(self.config.account.account(manifest.pid)?)
        } else {
            None
        };
        let _ = run_dir;
        Ok(Adopted {
            process,
            leaf,
            memory_max,
            account,
        })
    }

    fn view(&self) -> &dyn HostView {
        &self.view
    }

    fn set_memory_max(&self, leaf: &CgroupLeaf, file: Option<&File>, bytes: u64) -> io::Result<()> {
        match file {
            Some(file) => file.write_at(bytes.to_string().as_bytes(), 0).map(drop),
            None => fs::write(leaf.memory_max(), bytes.to_string()),
        }
    }

    fn memory_current(&self, leaf: &CgroupLeaf) -> io::Result<u64> {
        let text = fs::read_to_string(leaf.path().join("memory.current"))?;
        text.trim()
            .parse()
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidData))
    }

    fn set_vcpu_cap(&self, leaf: &CgroupLeaf, vcpus: u32) -> io::Result<()> {
        fs::write(leaf.vcpus().join("cpu.max"), cpu_max(vcpus))
    }

    fn write_share(&self, leaf: &CgroupLeaf, share: CpuShare) -> io::Result<()> {
        match share {
            CpuShare::Weight(weight) => {
                fs::write(leaf.path().join("cpu.weight"), weight.to_string())
            }
            CpuShare::Idle => fs::write(leaf.path().join("cpu.idle"), "1"),
        }
    }

    fn usage(&self, leaf: &CgroupLeaf) -> Option<VmUsage> {
        let cpu = fs::read_to_string(leaf.path().join("cpu.stat")).ok()?;
        Some(VmUsage {
            cpu_usec: read_key(&cpu, "usage_usec")?,
            memory_bytes: self.memory_current(leaf).ok()?,
        })
    }

    fn oom_kills(&self, leaf: &CgroupLeaf) -> Option<u64> {
        let events = fs::read_to_string(leaf.path().join("memory.events")).ok()?;
        read_key(&events, "oom_kill")
    }

    fn give(&self, path: &Path, account: Option<&VmmAccount>) -> io::Result<()> {
        if !self.config.change_owners {
            return Ok(());
        }
        let (uid, gid) = account.map_or((0, 0), |account| (account.uid, account.gid));
        std::os::unix::fs::lchown(path, Some(uid), Some(gid))
    }

    fn share(&self, path: &Path) -> io::Result<()> {
        // The group reads it; the owner writes it only where it wrote it before: a sealed file
        // stays without a write bit, which marks it as one that never changes. A file of the
        // group with that mode already (an earlier restore shared it) is left as it is.
        let group = self
            .config
            .change_owners
            .then_some(self.config.account.group_gid);
        share_file(path, group, |path, group| {
            std::os::unix::fs::lchown(path, None, Some(group))
        })
        .map(|_| ())
    }

    fn retire(&self, leaf: CgroupLeaf, killed: bool) {
        self.leaves.retire(leaf, killed);
    }

    fn reclaim(&self, leftovers: &[PoolLeftover]) -> Result<usize, DriverError> {
        let mut ended = 0;
        for leftover in leftovers {
            if let Some(marker) = leftover.marker
                && self.view.start_ticks(marker.pid) == Some(marker.start_ticks)
                && let Ok(pidfd) = open_pidfd(marker.pid)
            {
                kill_pidfd(&pidfd);
            }
            remove_run_dir(&leftover.run_dir).map_err(|error| {
                DriverError::io("reclaim_pool_leftovers", Disposition::Indeterminate, error)
            })?;
            self.retire(self.config.cgroups.leaf(leftover.backend_id), true);
            for dir in own_delta_dirs(&self.config.delta_roots, leftover.backend_id) {
                remove_chain_dir(&dir);
            }
            ended += 1;
        }
        Ok(ended)
    }

    fn begin_hot_work(&self) {
        self.pool.lock().begin_hot_work();
    }

    fn end_hot_work(&self) {
        self.pool.lock().end_hot_work(Instant::now());
    }

    fn end_stock(&self) {
        self.shutdown();
    }

    fn set_slot_source(&self, source: Arc<dyn agentrun_vmm_driver::SlotSource>) {
        if let Ok(mut slots) = self.slots.write() {
            *slots = Some(source);
        }
    }

    fn claim_jailed(&self, shape: JailShape) -> Option<Launched> {
        if shape.network != JailNetwork::Jailed {
            return None;
        }
        let Take::Slot(mut unit) = self.pool.lock().take(shape, Instant::now()) else {
            return None;
        };
        if unit.process.exit().status().is_some() {
            self.end_units(vec![unit]);
            return None;
        }
        let _ = fs::remove_file(unit.run_dir.pool_marker());
        unit.pooled = true;
        Some(unit)
    }

    fn slot_returned(&self, token: u64) {
        if let Some(source) = self.slot_source() {
            source.returned(token);
        }
    }

    fn start_refill(&self) -> Result<(), DriverError> {
        let mut refill = self.refill.lock();
        if !refill.is_empty() {
            return Ok(());
        }
        // Recovery's inventory has removed the run directories of gone VMMs: what another
        // start left with none is retired, and the keeper starts before the refill's workers.
        self.retire_leftover_leaves();
        self.leaves.start("fc-leaves").map_err(|error| {
            DriverError::io("start_pool_refill", Disposition::NotApplied, error)
        })?;
        // `refill_concurrency` workers, each planning, building and settling one unit, so no
        // slow build holds up the others; the first keeps house.
        let workers = self.config.pool.refill_concurrency.max(1);
        for index in 0..workers {
            let Some(worker) = self.me.upgrade() else {
                return Err(DriverError::unsupported(
                    "start_pool_refill",
                    "the host is being dropped",
                ));
            };
            let handle = std::thread::Builder::new()
                .name(format!("fc-stock-{index}"))
                .spawn(move || {
                    while !worker.stopping.load(Ordering::Relaxed) {
                        if index == 0 {
                            worker.keep_house();
                        }
                        if !worker.refill_one() {
                            std::thread::sleep(REFILL_IDLE);
                        }
                    }
                })
                .map_err(|error| {
                    DriverError::io("start_pool_refill", Disposition::NotApplied, error)
                })?;
            refill.push(handle);
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "host.test.rs"]
mod tests;
