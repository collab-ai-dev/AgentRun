//! A process: what other processes see of it with no lock, and its state under one lock.

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use super::cred::Credentials;
use super::pidns::PidNamespace;
use super::rlimit::{RLIMIT_DATA, RLIMIT_FSIZE, RLIMIT_NOFILE, Rlimits};
use super::thread::Thread;
use crate::lock::Lock;
use crate::{exec, fs, futex, io, ipc, mm, net, proc, pseudo, ptrace, signals, time};

/// How a process or a thread ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExitStatus {
    /// It exited with this code (its low 8 bits count).
    Exited(i32),
    /// A signal ended it, with a core or not.
    Signaled { signo: u32, core: bool },
}

impl ExitStatus {
    /// The status `wait4` answers.
    pub const fn wait_status(self) -> i32 {
        match self {
            ExitStatus::Exited(code) => (code & 0xff) << 8,
            ExitStatus::Signaled { signo, core } => {
                (signo as i32 & 0x7f) | if core { 0x80 } else { 0 }
            }
        }
    }
}

/// The type of the credential guard, a lock with no data: an exec's commit, an attach and the
/// checks of `process_vm_readv` and `process_vm_writev` hold it, so a check sees the old image's
/// state or the new one's, never a mix.
#[derive(Debug, Default)]
pub struct CredGuard;

/// Everything of a process that changes under its state lock.
#[derive(Debug)]
pub struct ProcessState {
    // Family.
    pub parent: Weak<Process>,
    pub children: Vec<Arc<Process>>,
    pub threads: Vec<Arc<Thread>>,
    pub creator_tid: i32,
    pub parent_exec_count: u64,
    pub subreaper: bool,
    // Job control.
    pub pgid: i32,
    pub sid: i32,
    // End.
    /// The zombie's status once the last thread ended.
    pub zombie: Option<ExitStatus>,
    /// "Exiting", with its status.
    pub exiting: Option<ExitStatus>,
    /// The thread that execs, 0 for none.
    pub exec_tid: i32,
    pub claimed: bool,
    pub reaped: bool,
    pub leader_ended: bool,
    /// The first thread's end waits for a tracer in another process than the parent: the parent
    /// hears of the end once the tracer's wait reaps it or the tracer ends.
    pub held_for_tracer: bool,
    /// The signal the parent gets at the end (`SIGCHLD`).
    pub exit_signal: u32,
    pub pdeath_signal: u32,
    // Image.
    pub comm: [u8; 16],
    pub dumpable: bool,
    /// The user namespace of the memory: the one an undumpable image's attach needs
    /// `CAP_SYS_PTRACE` over (none is the first).
    pub mm_userns: super::userns::NsRef,
    pub coredump_filter: u32,
    // Limits.
    pub rlimits: Rlimits,
    pub oom_score_adj: i16,
    pub oom_floor: i16,
    // Usage of ended threads.
    pub ended_user_ns: u64,
    pub ended_sys_ns: u64,
    /// The ended threads' precise run time, which the process's CPU clock adds.
    pub ended_run_ns: u64,
    pub ended_maxrss_kb: u64,
    /// The voluntary and involuntary context switches of the threads that ended on their own.
    pub ended_switches: [u64; 2],
    pub ended_io: [u64; 4],
    // The subsystems' parts under the state lock.
    pub proc: proc::StatePart,
    pub exec: exec::StatePart,
    pub mm: mm::StatePart,
    pub fs: fs::StatePart,
    pub signals: signals::StatePart,
    pub time: time::StatePart,
    pub futex: futex::StatePart,
    pub ptrace: ptrace::StatePart,
    pub io: io::StatePart,
    pub pseudo: pseudo::StatePart,
    pub net: net::StatePart,
    pub ipc: ipc::StatePart,
}

impl ProcessState {
    /// A state with no family and the given job and limits.
    pub fn new(pgid: i32, sid: i32, rlimits: Rlimits) -> ProcessState {
        ProcessState {
            parent: Weak::new(),
            children: Vec::new(),
            threads: Vec::new(),
            creator_tid: 0,
            parent_exec_count: 0,
            subreaper: false,
            pgid,
            sid,
            zombie: None,
            exiting: None,
            exec_tid: 0,
            claimed: false,
            reaped: false,
            leader_ended: false,
            held_for_tracer: false,
            exit_signal: signals::SIGCHLD,
            pdeath_signal: 0,
            comm: [0; 16],
            dumpable: true,
            mm_userns: None,
            coredump_filter: 0x33,
            rlimits,
            oom_score_adj: 0,
            oom_floor: -1000,
            ended_user_ns: 0,
            ended_sys_ns: 0,
            ended_run_ns: 0,
            ended_maxrss_kb: 0,
            ended_switches: [0; 2],
            ended_io: [0; 4],
            proc: proc::StatePart::default(),
            exec: exec::StatePart::default(),
            mm: mm::StatePart::default(),
            fs: fs::StatePart::default(),
            signals: signals::StatePart::default(),
            time: time::StatePart::default(),
            futex: futex::StatePart::default(),
            ptrace: ptrace::StatePart::default(),
            io: io::StatePart::default(),
            pseudo: pseudo::StatePart::default(),
            net: net::StatePart::default(),
            ipc: ipc::StatePart::default(),
        }
    }

    /// The `comm` as bytes, up to its NUL.
    pub fn comm(&self) -> &[u8] {
        let end = self
            .comm
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.comm.len());
        &self.comm[..end]
    }

    /// Sets the `comm`, cut to 15 bytes.
    pub fn set_comm(&mut self, name: &[u8]) {
        self.comm = [0; 16];
        let n = name.len().min(15);
        self.comm[..n].copy_from_slice(&name[..n]);
    }

    /// Whether the attention flag must be set: the process is exiting, or a thread execs, or a
    /// stop holds it (the stop's part of the answer is the signals subsystem's).
    pub fn wants_attention(&self) -> bool {
        self.exiting.is_some() || self.exec_tid != 0 || self.signals.stopped()
    }
}

/// What a process's creation sets.
#[derive(Debug)]
pub struct ProcessInit {
    pub id: i32,
    pub pidns: Arc<PidNamespace>,
    pub creds: Arc<Credentials>,
    pub state: ProcessState,
    pub mm: mm::ProcessPart,
}

/// A process.
pub struct Process {
    id: i32,
    /// The state lock.
    pub state: Lock<ProcessState>,
    /// The first thread's credentials, as other processes' checks see them.
    creds: Lock<Arc<Credentials>>,
    parent_id: AtomicI32,
    attention: AtomicBool,
    later_look: AtomicBool,
    exec_count: AtomicU64,
    fsize: AtomicU64,
    data_soft: AtomicU64,
    nofile_soft: AtomicU64,
    pidns: Arc<PidNamespace>,
    /// The credential guard.
    pub cred_guard: Lock<CredGuard>,
    // The subsystems' parts read with no state lock.
    pub proc: proc::ProcessPart,
    pub exec: exec::ProcessPart,
    pub mm: mm::ProcessPart,
    pub fs: fs::ProcessPart,
    pub signals: signals::ProcessPart,
    pub time: time::ProcessPart,
    pub futex: futex::ProcessPart,
    pub ptrace: ptrace::ProcessPart,
    pub io: io::ProcessPart,
    pub pseudo: pseudo::ProcessPart,
    pub net: net::ProcessPart,
    pub ipc: ipc::ProcessPart,
}

impl Process {
    pub fn new(init: ProcessInit) -> Arc<Process> {
        let parent_id = init.state.parent.upgrade().map_or(0, |p| p.id());
        let limits = init.state.rlimits;
        let p = Process {
            id: init.id,
            creds: Lock::new(init.creds),
            parent_id: AtomicI32::new(parent_id),
            attention: AtomicBool::new(false),
            later_look: AtomicBool::new(false),
            exec_count: AtomicU64::new(0),
            fsize: AtomicU64::new(limits.get(RLIMIT_FSIZE).soft),
            data_soft: AtomicU64::new(limits.get(RLIMIT_DATA).soft),
            nofile_soft: AtomicU64::new(limits.get(RLIMIT_NOFILE).soft),
            pidns: init.pidns,
            cred_guard: Lock::new(CredGuard),
            state: Lock::new(init.state),
            proc: proc::ProcessPart::default(),
            exec: exec::ProcessPart::default(),
            mm: init.mm,
            fs: fs::ProcessPart::default(),
            signals: signals::ProcessPart::default(),
            time: time::ProcessPart::default(),
            futex: futex::ProcessPart::default(),
            ptrace: ptrace::ProcessPart::default(),
            io: io::ProcessPart::default(),
            pseudo: pseudo::ProcessPart::default(),
            net: net::ProcessPart::default(),
            ipc: ipc::ProcessPart::default(),
        };
        Arc::new(p)
    }

    pub fn id(&self) -> i32 {
        self.id
    }

    pub fn pidns(&self) -> &Arc<PidNamespace> {
        &self.pidns
    }

    /// The credentials other processes' checks see.
    #[track_caller]
    pub fn credentials(&self) -> Arc<Credentials> {
        Arc::clone(&self.creds.lock())
    }

    /// Sets the credentials other processes see (the leader's change); answers the old ones.
    #[track_caller]
    pub fn set_credentials(&self, creds: Arc<Credentials>) -> Arc<Credentials> {
        self.creds.swap(creds)
    }

    /// The parent's ID, which `getppid` reads with no lock.
    pub fn parent_id(&self) -> i32 {
        self.parent_id.load(Ordering::Acquire)
    }

    /// Written under the state lock with the parent reference.
    pub fn set_parent_id(&self, id: i32) {
        self.parent_id.store(id, Ordering::Release);
    }

    /// True exactly while the process is exiting, a thread execs, or a stop holds it. A thread's
    /// look at its signals takes the state lock only when it is set.
    pub fn attention(&self) -> bool {
        self.attention.load(Ordering::SeqCst)
    }

    /// Computes the flag again from the state, under the state lock, before the change
    /// interrupts the threads.
    pub fn update_attention(&self, state: &ProcessState) {
        self.attention
            .store(state.wants_attention(), Ordering::SeqCst);
    }

    /// Set while a later-look thread looks for a thread of the ending process in a killable
    /// sleep.
    pub fn later_look(&self) -> &AtomicBool {
        &self.later_look
    }

    /// The exec count: a registration keeps the count it saw; an exec invalidates it.
    pub fn exec_count(&self) -> u64 {
        self.exec_count.load(Ordering::Acquire)
    }

    pub fn bump_exec_count(&self) -> u64 {
        self.exec_count.fetch_add(1, Ordering::AcqRel) + 1
    }

    /// `RLIMIT_FSIZE`, read by every write with no lock.
    pub fn fsize_limit(&self) -> u64 {
        self.fsize.load(Ordering::Relaxed)
    }

    /// The soft `RLIMIT_DATA`, read by every map.
    pub fn data_limit(&self) -> u64 {
        self.data_soft.load(Ordering::Relaxed)
    }

    /// The soft `RLIMIT_NOFILE`, read by every open.
    pub fn nofile_limit(&self) -> u64 {
        self.nofile_soft.load(Ordering::Relaxed)
    }

    /// Stores the three limits the hot paths read, after a change of the state's limits.
    pub fn publish_limits(&self, limits: &Rlimits) {
        self.fsize
            .store(limits.get(RLIMIT_FSIZE).soft, Ordering::Relaxed);
        self.data_soft
            .store(limits.get(RLIMIT_DATA).soft, Ordering::Relaxed);
        self.nofile_soft
            .store(limits.get(RLIMIT_NOFILE).soft, Ordering::Relaxed);
    }

    /// The process's live threads, cloned under the state lock.
    #[track_caller]
    pub fn threads(&self) -> Vec<Arc<Thread>> {
        self.state.lock().threads.clone()
    }
}

impl fmt::Debug for Process {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Process").field("id", &self.id).finish()
    }
}
