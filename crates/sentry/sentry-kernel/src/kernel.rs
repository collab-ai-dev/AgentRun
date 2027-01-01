//! The kernel object: one for the sentry. It holds the host, the dispatch table, the table of
//! tasks, the sentry's process 1, the first namespaces, the statistics, the event listeners, the
//! held gates of spawns, and each subsystem's sentry-wide part.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use crate::account::{CallTotals, ExitKind};
use crate::lock::Lock;
use crate::log::LogSink;
use crate::map::{FastMap, fast_map};
use crate::platform::{Errno, Host, SysResult, monotonic_ns};
use crate::refusal::Refusals;
use crate::spawn::Gate;
use crate::sys::CallTable;
use crate::task::{
    Credentials, ExitStatus, PidNamespace, Process, ProcessInit, ProcessState, Rlimits, Table,
};
use crate::{exec, fs, futex, io, ipc, mm, net, proc, pseudo, ptrace, signals, time};

/// What the core tells its listeners.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KernelEvent {
    /// A spawned process's program is about to run.
    Started { pid: i32 },
    /// A process the sentry's process 1 reaped.
    Exited { pid: i32, status: ExitStatus },
}

/// A receiver of the core's events: the control channel and the first thread register one.
pub trait Listener: Send + Sync + fmt::Debug {
    fn event(&self, event: &KernelEvent);
}

/// The kernel's statistics: atomics a call adds to with no lock.
#[derive(Debug)]
pub struct Stats {
    /// Exits by kind; system call exits are added once in 256 calls of a thread.
    pub exits: [AtomicU64; 5],
    pub refusals: Refusals,
    pub processes_started: AtomicU64,
    pub threads_started: AtomicU64,
    pub stuck_found: AtomicU64,
    pub calls: CallTotals,
}

impl Default for Stats {
    fn default() -> Stats {
        Stats {
            exits: std::array::from_fn(|_| AtomicU64::new(0)),
            refusals: Refusals::default(),
            processes_started: AtomicU64::new(0),
            threads_started: AtomicU64::new(0),
            stuck_found: AtomicU64::new(0),
            calls: CallTotals::default(),
        }
    }
}

impl Stats {
    /// Adds `n` exits of `kind`.
    pub fn exit(&self, kind: ExitKind, n: u64) {
        self.exits[kind as usize].fetch_add(n, Ordering::Relaxed);
    }

    /// The exits of `kind` so far.
    pub fn exits(&self, kind: ExitKind) -> u64 {
        self.exits[kind as usize].load(Ordering::Relaxed)
    }
}

/// What the kernel is made with.
#[derive(Debug)]
pub struct KernelConfig {
    pub log: Arc<dyn LogSink>,
    /// Whether each record lock of a real descriptor is kept in the guest kernel as well, so
    /// that a process outside the sentry excludes the tenants and they exclude it. A launcher
    /// whose tenant files nothing outside its sentry locks turns it off.
    pub guest_record_locks: bool,
    /// What the start leaves open of the guest's sockets.
    pub features: net::Features,
}

/// The kernel object.
pub struct Kernel {
    host: Arc<dyn Host>,
    log: Arc<dyn LogSink>,
    calls: CallTable,
    /// The table, under one lock held briefly.
    pub table: Lock<Table>,
    init: Arc<Process>,
    boot_ns: u64,
    pub stats: Stats,
    listeners: Lock<Vec<Arc<dyn Listener>>>,
    first_pidns: Arc<PidNamespace>,
    pidns_live: Arc<AtomicUsize>,
    first_rlimits: Rlimits,
    held: Lock<FastMap<i32, Arc<Gate>>>,
    // The subsystems' sentry-wide parts.
    pub proc: proc::KernelPart,
    pub exec: exec::KernelPart,
    pub mm: mm::KernelPart,
    pub fs: fs::KernelPart,
    pub signals: signals::KernelPart,
    pub time: time::KernelPart,
    pub futex: futex::KernelPart,
    pub ptrace: ptrace::KernelPart,
    pub io: io::KernelPart,
    pub pseudo: pseudo::KernelPart,
    pub net: net::KernelPart,
    pub ipc: ipc::KernelPart,
}

impl Kernel {
    /// The kernel over `host`, with every subsystem's arms.
    pub fn new(host: Arc<dyn Host>, config: KernelConfig) -> SysResult<Arc<Kernel>> {
        Kernel::with_calls(host, config, CallTable::build())
    }

    /// The kernel over `host` with a dispatch table of the caller's.
    pub fn with_calls(
        host: Arc<dyn Host>,
        config: KernelConfig,
        calls: CallTable,
    ) -> SysResult<Arc<Kernel>> {
        let first_pidns = PidNamespace::first();
        let first_rlimits = Rlimits::first(host.launcher_rlimits());
        let mut init_state = ProcessState::new(1, 1, first_rlimits);
        init_state.set_comm(b"init");
        let init = Process::new(ProcessInit {
            id: 1,
            pidns: Arc::clone(&first_pidns),
            creds: Arc::new(Credentials::root()),
            state: init_state,
            mm: mm::ProcessPart::default(),
        });
        let boot_ns = monotonic_ns(&*host);
        let kernel = Arc::new(Kernel {
            proc: proc::KernelPart::new(&host)?,
            exec: exec::KernelPart::new(&host)?,
            mm: mm::KernelPart::new(&host)?,
            fs: {
                // The view reaches the sentry trees through the pseudo files.
                let fs = fs::KernelPart::new(&host)?;
                fs.set_trees(pseudo::trees());
                fs.set_lock_release(Box::new(io::fcntl::release_posix));
                fs
            },
            signals: {
                // The watcher's I/O events go to the files with `O_ASYNC`.
                let signals = signals::KernelPart::new(&host)?;
                signals.watcher.set_io(io::asyncio::io_event);
                signals
            },
            time: time::KernelPart::new(&host)?,
            futex: futex::KernelPart::new(&host)?,
            ptrace: ptrace::KernelPart::new(&host)?,
            io: io::KernelPart::new(&host, config.guest_record_locks)?,
            pseudo: pseudo::KernelPart::new(&host)?,
            net: net::KernelPart::new(&host, config.features)?,
            ipc: ipc::KernelPart::new(&host)?,
            host,
            log: config.log,
            calls,
            table: Lock::new(Table::new()),
            init,
            boot_ns,
            stats: Stats::default(),
            listeners: Lock::new(Vec::new()),
            first_pidns,
            pidns_live: Arc::new(AtomicUsize::new(0)),
            first_rlimits,
            held: Lock::new(fast_map()),
        });
        let _ = kernel.proc.me.set(Arc::downgrade(&kernel));
        Ok(kernel)
    }

    pub fn host(&self) -> &Arc<dyn Host> {
        &self.host
    }

    pub fn log(&self) -> &dyn LogSink {
        &*self.log
    }

    /// The dispatch table.
    pub fn calls(&self) -> &CallTable {
        &self.calls
    }

    /// The sentry's process 1: ID 1, group 1, session 1, root credentials, `comm` `init`; the
    /// parent of every spawned process, outside every view.
    pub fn init(&self) -> &Arc<Process> {
        &self.init
    }

    /// Monotonic nanoseconds at the start.
    pub fn boot_ns(&self) -> u64 {
        self.boot_ns
    }

    /// The monotonic time now.
    pub fn now_ns(&self) -> u64 {
        monotonic_ns(&*self.host)
    }

    pub fn first_pidns(&self) -> &Arc<PidNamespace> {
        &self.first_pidns
    }

    /// The count of live PID namespaces that processes made.
    pub fn pidns_live(&self) -> &Arc<AtomicUsize> {
        &self.pidns_live
    }

    /// The first limits of every spawned process.
    pub fn first_rlimits(&self) -> Rlimits {
        self.first_rlimits
    }

    /// Registers a listener of the core's events.
    #[track_caller]
    pub fn add_listener(&self, listener: Arc<dyn Listener>) {
        self.listeners.lock().push(listener);
    }

    /// Tells every listener: the list is cloned, then each is called with no lock held.
    #[track_caller]
    pub fn emit(&self, event: KernelEvent) {
        let listeners = self.listeners.lock().clone();
        for l in listeners {
            l.event(&event);
        }
    }

    /// Holds a spawned process's gate until [`Kernel::release`] or [`Kernel::drop_gate`].
    #[track_caller]
    pub(crate) fn hold(&self, pid: i32, gate: Arc<Gate>) {
        let old = self.held.lock().insert(pid, gate);
        drop(old);
    }

    /// `Release`: lets a held process run; `ESRCH` when the pid has no held gate.
    #[track_caller]
    pub fn release(&self, pid: i32) -> SysResult<()> {
        let gate = self.held.lock().remove(&pid).ok_or(Errno::ESRCH)?;
        gate.open(&*self.host);
        Ok(())
    }

    /// Drops a held process's gate (its tied connection left): the process ends by `SIGKILL`.
    #[track_caller]
    pub fn drop_gate(&self, pid: i32) -> bool {
        let gate = self.held.lock().remove(&pid);
        match gate {
            Some(g) => {
                g.close(&*self.host);
                true
            }
            None => false,
        }
    }
}

impl fmt::Debug for Kernel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Kernel")
            .field("calls", &self.calls)
            .field("boot_ns", &self.boot_ns)
            .finish()
    }
}
