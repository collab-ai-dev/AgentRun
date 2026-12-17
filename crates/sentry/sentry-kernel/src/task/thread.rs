//! A thread: its IDs, its wait, kick and end words, its credentials and work word, and the
//! subsystems' parts.

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, Weak};

use super::cred::{Credentials, ThreadCreds};
use super::oldspace::OldSpace;
use super::process::Process;
use crate::account::IoCounters;
use crate::lock::Lock;
use crate::platform::{HostFd, Space};
use crate::{exec, fs, futex, io, ipc, mm, net, proc, pseudo, ptrace, signals, time};

/// Park word: nothing pending.
pub const PARK_EMPTY: u32 = 0;
/// Park word: a wake came.
pub const PARK_NOTIFIED: u32 = 1;
/// Park word: the thread sleeps on the word.
pub const PARK_PARKED: u32 = 2;
/// Park word: the thread polls descriptors and its wake eventfd.
pub const PARK_POLLING: u32 = 3;

/// End word: no one made the thread's end yet.
pub const END_FREE: u8 = 0;
/// The thread makes its own end.
pub const END_HELD: u8 = 1;
/// Another thread made it, in its place.
pub const END_ELSEWHERE: u8 = 2;
/// Another thread checks whether it may.
pub const END_CLAIMING: u8 = 3;

/// The work word's low byte: the seccomp mode (0, 1 strict, 2 filter).
pub const WORK_SECCOMP_MASK: u32 = 0xff;
pub const SECCOMP_STRICT: u32 = 1;
pub const SECCOMP_FILTER: u32 = 2;
/// Traced.
pub const WORK_TRACED: u32 = 1 << 8;
/// The tracer asks syscall stops.
pub const WORK_SYSCALL_STOPS: u32 = 1 << 9;
/// `PTRACE_SYSEMU`.
pub const WORK_SYSEMU: u32 = 1 << 10;
/// A ptrace interrupt.
pub const WORK_PTRACE_INTERRUPT: u32 = 1 << 11;
/// Bits 8 to 11.
pub const WORK_TRACE_MASK: u32 = 0xf00;

/// The progress word's "in application" bit.
pub const IN_APPLICATION: u64 = 1;

/// The default timer slack, 50 us.
pub const DEFAULT_TIMER_SLACK_NS: u64 = 50_000;

/// The space a kick names: a type of its own, for the lock-order record.
#[derive(Default)]
pub struct SpaceRef(pub Option<Arc<dyn Space>>);

impl fmt::Debug for SpaceRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("SpaceRef")
            .field(&self.0.as_ref().map(|s| s.id()))
            .finish()
    }
}

/// A thread's last read of its CPU time, so no read gives less than the one before.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuKept {
    pub user_ns: u64,
    pub sys_ns: u64,
    /// The guest's own count of the thread's run time, which the CPU clocks answer; the pair
    /// above is counted at ticks and lags it for a thread that lived less than a tick.
    pub run_ns: u64,
}

/// What a thread's creation sets.
#[derive(Debug)]
pub struct ThreadInit {
    pub id: i32,
    pub process: Weak<Process>,
    pub start_ns: u64,
    pub creds: Arc<Credentials>,
    pub fs: fs::ThreadPart,
}

/// A thread.
pub struct Thread {
    id: AtomicI32,
    start_ns: u64,
    process: Lock<Weak<Process>>,
    pub(crate) park: AtomicU32,
    pub(crate) wake_fd: OnceLock<HostFd>,
    pub(crate) interrupted: AtomicBool,
    pub(crate) progress: AtomicU64,
    pub(crate) end: AtomicU8,
    pub(crate) last_cpu: Lock<CpuKept>,
    pub(crate) waiting: AtomicBool,
    /// The old address space of an exec.
    pub old_space: OldSpace,
    /// The process's stop waits for this thread; written under the state lock.
    pub stop_pending: AtomicBool,
    pub(crate) host_tid: AtomicI32,
    /// Policy (bits 0 to 7), real-time priority (8 to 15), nice (16 to 23), reset-on-fork (24),
    /// I/O priority (32 to 47).
    pub sched: AtomicU64,
    pub(crate) slack: AtomicU64,
    pub(crate) slack_default: AtomicU64,
    pub(crate) host_slack: AtomicU64,
    pub(crate) space: Lock<SpaceRef>,
    pub(crate) alive: AtomicBool,
    /// Read and write characters and calls; one writer.
    pub io_counts: IoCounters,
    /// The credentials, their ID and generation.
    pub creds: ThreadCreds,
    pub(crate) work: AtomicU32,
    pub(crate) allows_answered: AtomicBool,
    pub(crate) allows_files: AtomicBool,
    pub(crate) allows_write: AtomicBool,
    // The subsystems' parts.
    pub proc: proc::ThreadPart,
    pub exec: exec::ThreadPart,
    pub mm: mm::ThreadPart,
    pub fs: fs::ThreadPart,
    pub signals: signals::ThreadPart,
    pub time: time::ThreadPart,
    pub futex: futex::ThreadPart,
    pub ptrace: ptrace::ThreadPart,
    pub io: io::ThreadPart,
    pub pseudo: pseudo::ThreadPart,
    pub net: net::ThreadPart,
    pub ipc: ipc::ThreadPart,
}

impl Thread {
    pub fn new(init: ThreadInit) -> Arc<Thread> {
        Arc::new(Thread {
            id: AtomicI32::new(init.id),
            start_ns: init.start_ns,
            process: Lock::new(init.process),
            park: AtomicU32::new(PARK_EMPTY),
            wake_fd: OnceLock::new(),
            interrupted: AtomicBool::new(false),
            progress: AtomicU64::new(0),
            end: AtomicU8::new(END_FREE),
            last_cpu: Lock::new(CpuKept::default()),
            waiting: AtomicBool::new(false),
            old_space: OldSpace::default(),
            stop_pending: AtomicBool::new(false),
            host_tid: AtomicI32::new(0),
            sched: AtomicU64::new(0),
            slack: AtomicU64::new(DEFAULT_TIMER_SLACK_NS),
            slack_default: AtomicU64::new(DEFAULT_TIMER_SLACK_NS),
            host_slack: AtomicU64::new(DEFAULT_TIMER_SLACK_NS),
            space: Lock::new(SpaceRef(None)),
            alive: AtomicBool::new(true),
            io_counts: IoCounters::default(),
            creds: ThreadCreds::new(init.creds),
            work: AtomicU32::new(0),
            allows_answered: AtomicBool::new(false),
            allows_files: AtomicBool::new(false),
            allows_write: AtomicBool::new(false),
            proc: proc::ThreadPart::default(),
            exec: exec::ThreadPart::default(),
            mm: mm::ThreadPart::default(),
            fs: init.fs,
            signals: signals::ThreadPart::default(),
            time: time::ThreadPart::default(),
            futex: futex::ThreadPart::default(),
            ptrace: ptrace::ThreadPart::default(),
            io: io::ThreadPart::default(),
            pseudo: pseudo::ThreadPart::default(),
            net: net::ThreadPart::default(),
            ipc: ipc::ThreadPart::default(),
        })
    }

    /// The thread's ID; an exec from a thread that is not the first changes it to the process's.
    pub fn id(&self) -> i32 {
        self.id.load(Ordering::Acquire)
    }

    pub fn set_id(&self, id: i32) {
        self.id.store(id, Ordering::Release);
    }

    /// `CLOCK_BOOTTIME` nanoseconds at creation.
    pub fn start_ns(&self) -> u64 {
        self.start_ns
    }

    /// The thread's process, if it lives.
    #[track_caller]
    pub fn process(&self) -> Option<Arc<Process>> {
        self.process.lock().upgrade()
    }

    #[track_caller]
    pub fn set_process(&self, process: Weak<Process>) {
        drop(self.process.swap(process));
    }

    /// The host thread ID: 0 before the thread runs and after it ends.
    pub fn host_tid(&self) -> i32 {
        self.host_tid.load(Ordering::SeqCst)
    }

    /// Records the host thread ID; a sentry thread that takes the thread is also the one whose
    /// page counts the I/O the switcher answers for it.
    pub fn set_host_tid(&self, tid: i32) {
        self.host_tid.store(tid, Ordering::SeqCst);
        if tid > 0 {
            self.io_counts.page_owner.store(tid, Ordering::Relaxed);
        }
    }

    /// Whether the thread is in its application now.
    pub fn in_application(&self) -> bool {
        self.progress.load(Ordering::SeqCst) & IN_APPLICATION != 0
    }

    /// The progress word: bit 0 in the application, bits 32 to 63 the count of enters.
    pub fn progress(&self) -> u64 {
        self.progress.load(Ordering::SeqCst)
    }

    /// Whether the thread waits for an event of the tenant.
    pub fn waiting(&self) -> bool {
        self.waiting.load(Ordering::Relaxed)
    }

    /// Whether a signal is deliverable or the thread must end.
    pub fn interrupted(&self) -> bool {
        self.interrupted.load(Ordering::SeqCst)
    }

    /// False from the thread's end, or from a clone that failed.
    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    pub fn set_alive(&self, alive: bool) {
        self.alive.store(alive, Ordering::SeqCst);
    }

    /// The end word.
    pub fn end_word(&self) -> u8 {
        self.end.load(Ordering::SeqCst)
    }

    /// Reads the end word, spinning through a claim until it settles.
    pub fn settled_end(&self) -> u8 {
        loop {
            match self.end.load(Ordering::SeqCst) {
                END_CLAIMING => std::hint::spin_loop(),
                w => return w,
            }
        }
    }

    /// Whether another thread made this thread's end.
    pub fn ended_elsewhere(&self) -> bool {
        self.settled_end() == END_ELSEWHERE
    }

    /// At its end a thread takes the word from free to held, spinning through a claim; false
    /// when another thread made its end.
    pub fn take_own_end(&self) -> bool {
        loop {
            match self
                .end
                .compare_exchange(END_FREE, END_HELD, Ordering::SeqCst, Ordering::SeqCst)
            {
                Ok(_) => return true,
                Err(END_CLAIMING) => std::hint::spin_loop(),
                Err(END_HELD) => return true,
                Err(_) => return false,
            }
        }
    }

    /// Another thread's claim: free to claiming, then to elsewhere or back to free.
    pub fn claim_end(&self, decide: impl FnOnce() -> bool) -> bool {
        if self
            .end
            .compare_exchange(END_FREE, END_CLAIMING, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return false;
        }
        let take = decide();
        self.end.store(
            if take { END_ELSEWHERE } else { END_FREE },
            Ordering::SeqCst,
        );
        take
    }

    /// The work word: seccomp mode and trace bits.
    pub fn work(&self) -> u32 {
        self.work.load(Ordering::Acquire)
    }

    /// Sets the work word. The three "filter allows" flags are written (release) before it.
    pub fn set_work(
        &self,
        work: u32,
        allows_answered: bool,
        allows_files: bool,
        allows_write: bool,
    ) {
        self.allows_answered
            .store(allows_answered, Ordering::Release);
        self.allows_files.store(allows_files, Ordering::Release);
        self.allows_write.store(allows_write, Ordering::Release);
        self.work.store(work, Ordering::Release);
    }

    /// The three "filter allows" flags, read after the work word: every answered call, every file
    /// call, `write`.
    pub fn filter_allows(&self) -> (bool, bool, bool) {
        (
            self.allows_answered.load(Ordering::Acquire),
            self.allows_files.load(Ordering::Acquire),
            self.allows_write.load(Ordering::Acquire),
        )
    }

    /// The space a kick names.
    #[track_caller]
    pub fn space(&self) -> Option<Arc<dyn Space>> {
        self.space.lock().0.clone()
    }

    /// Stores the space a kick finds; answers the one before, to drop unlocked.
    #[track_caller]
    pub fn set_space(&self, space: Option<Arc<dyn Space>>) -> Option<Arc<dyn Space>> {
        self.space.swap(SpaceRef(space)).0
    }

    /// The timer slack the tenant asked.
    pub fn timer_slack(&self) -> u64 {
        self.slack.load(Ordering::Relaxed)
    }

    /// Sets the tenant's timer slack; 0 restores the default.
    pub fn set_timer_slack(&self, ns: u64) {
        let v = if ns == 0 {
            self.slack_default.load(Ordering::Relaxed)
        } else {
            ns
        };
        self.slack.store(v, Ordering::Relaxed);
    }
}

impl fmt::Debug for Thread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Thread")
            .field("id", &self.id())
            .field("host_tid", &self.host_tid())
            .finish()
    }
}
