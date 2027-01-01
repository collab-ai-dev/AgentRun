//! The test host: both interfaces in memory, in this crate's test build only. A test drives the
//! dispatch, signals and waits directly over it.
//!
//! - **Enter** answers a kick unless a test scripted another exit. **Kick** answers success, and
//!   `EINVAL` for a host thread ID of 0 or less, unless a test scripted answers.
//! - **Park** waits on one condition variable for at most 1 ms (or the timeout when shorter),
//!   after it compared the word under the variable's lock; **unpark** notifies every waiter. Both
//!   count their calls.
//! - **Spawn** panics by default; a test sets a scripted answer (0 or an errno; 0 drops the job)
//!   or real threads it joins, and a hook that runs once at the next spawn.
//! - **Descriptors** come from fixed ranges: an opened file 42, the first eventfd 100 (later ones
//!   from 20,000), an epoll 101, sockets from 500, POSIX timers from 900, a timerfd 950, memfds
//!   from 1,000, pipes from 5,000.
//! - **Logs** record what the core asked; **scripts** give answers and refusals.
//! - **Anything else** panics as unimplemented.
//!
//! Each subsystem's part of the two interfaces is implemented in its own file here
//! (`testhost/mm.rs`, `fs.rs`, `signals.rs`, `futex.rs`, `io.rs`, `net.rs`), with the script
//! state it needs in a struct of that file, so subsystems grow the test host without editing one
//! another's files.

// The test host is the sentry's: its own locks are the standard library's, as the core's are.
#![allow(clippy::disallowed_types)]
// It offers what every subsystem's tests script; the core's own tests use only part of it.
#![allow(dead_code)]

pub mod fs;
mod futex;
pub mod io;
pub mod mm;
pub mod net;
mod signals;

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::context::ThreadContext;
use crate::kernel::{Kernel, KernelConfig, KernelEvent, Listener};
use crate::log::{Level, Limit, LogSink, Value};
use crate::platform::numbers::HeapNumbers;
use crate::platform::{
    Answer, CLOCK_REALTIME, Errno, Exit, FileIdentity, HostCore, POLLIN, PollEntry, Regs, Space,
    SpaceCore, SysResult, TaskSleep, Usage,
};
use crate::spawn::{Made, SpawnRequest};
use crate::sys::CallTable;

/// The descriptor of an opened file.
pub const FD_FILE: i32 = 42;
/// The first eventfd.
pub const FD_EVENTFD: i32 = 100;
/// Later eventfds.
pub const FD_EVENTFD_MORE: i32 = 20_000;
/// The timerfd.
pub const FD_TIMERFD: i32 = 950;
/// The first pipe's read end.
pub const FD_PIPES: i32 = 5000;
/// The host's own executable range.
pub const RESERVED: (u64, u64) = (0x5555_0000_0000, 0x5555_0010_0000);

fn locked<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How the test host's spawn answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnMode {
    /// A test that starts a thread without saying so fails.
    Panic,
    /// Answers 0 (dropping the job: it never runs) or an errno.
    Answer(i32),
    /// Real threads that the test joins.
    Threads,
}

/// What the core asked of the host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostLog {
    Spawn,
    Close(i32),
    Wear(Option<FileIdentity>),
    WearFailed,
    TimerSlack(u64),
    Eventfd(i32),
    TimerSet(i32, [i64; 4]),
    FpuSet,
}

type Hook = Box<dyn FnOnce() + Send>;
/// An action a test runs in the host's first wait on a number.
type WaitHook = Box<dyn FnOnce(&TestHost) + Send>;

thread_local! {
    static TID: Cell<i32> = const { Cell::new(0) };
}
static NEXT_TID: AtomicI32 = AtomicI32::new(1000);

/// The host of the test build.
pub struct TestHost {
    spawn_mode: Mutex<SpawnMode>,
    spawn_hook: Mutex<Option<Hook>>,
    joins: Mutex<Vec<JoinHandle<()>>>,
    park_lock: Mutex<()>,
    park_cond: Condvar,
    pub parks: AtomicUsize,
    pub unparks: AtomicUsize,
    pub polls: AtomicUsize,
    eventfds: Mutex<HashMap<i32, u64>>,
    next_eventfd: AtomicI32,
    next_pipe: AtomicI32,
    ready: Mutex<HashMap<i32, i16>>,
    wait_hooks: Mutex<HashMap<i32, WaitHook>>,
    log: Mutex<Vec<HostLog>>,
    wear_fails: AtomicUsize,
    fpu_fails: AtomicBool,
    one_user: Option<FileIdentity>,
    limits: [(u64, u64); 16],
    start: Instant,
    cycles: AtomicU64,
    cycle_step: AtomicU64,
    cpu: Mutex<HashMap<i32, (u64, u64)>>,
    runtime: Mutex<HashMap<i32, u64>>,
    usage: Mutex<HashMap<i32, Usage>>,
    answered: Mutex<HashMap<i32, [u64; 4]>>,
    sleeps: Mutex<HashMap<i32, std::collections::VecDeque<TaskSleep>>>,
    spaces: Mutex<Vec<Arc<TestSpace>>>,
    pub mm: mm::MmScript,
    pub fs: fs::FsScript,
    pub signals: signals::SignalScript,
    pub io: io::IoScript,
    pub net: net::NetScript,
}

impl TestHost {
    /// A host that wears identities (root may start any user), with unlimited launcher limits.
    pub fn new() -> TestHost {
        TestHost {
            spawn_mode: Mutex::new(SpawnMode::Panic),
            spawn_hook: Mutex::new(None),
            joins: Mutex::new(Vec::new()),
            park_lock: Mutex::new(()),
            park_cond: Condvar::new(),
            parks: AtomicUsize::new(0),
            unparks: AtomicUsize::new(0),
            polls: AtomicUsize::new(0),
            eventfds: Mutex::new(HashMap::new()),
            next_eventfd: AtomicI32::new(0),
            next_pipe: AtomicI32::new(FD_PIPES),
            ready: Mutex::new(HashMap::new()),
            wait_hooks: Mutex::new(HashMap::new()),
            log: Mutex::new(Vec::new()),
            wear_fails: AtomicUsize::new(0),
            fpu_fails: AtomicBool::new(false),
            one_user: None,
            limits: [(u64::MAX, u64::MAX); 16],
            start: Instant::now(),
            cycles: AtomicU64::new(0),
            cycle_step: AtomicU64::new(0),
            cpu: Mutex::new(HashMap::new()),
            runtime: Mutex::new(HashMap::new()),
            usage: Mutex::new(HashMap::new()),
            answered: Mutex::new(HashMap::new()),
            sleeps: Mutex::new(HashMap::new()),
            spaces: Mutex::new(Vec::new()),
            mm: mm::MmScript::default(),
            fs: fs::FsScript::default(),
            signals: signals::SignalScript::default(),
            io: io::IoScript::default(),
            net: net::NetScript::default(),
        }
    }

    /// A host of one user: the sentry holds no capability and starts only that user.
    pub fn of_one_user(user: FileIdentity) -> TestHost {
        TestHost {
            one_user: Some(user),
            ..TestHost::new()
        }
    }

    /// A host with these launcher limits.
    pub fn with_limits(limits: [(u64, u64); 16]) -> TestHost {
        TestHost {
            limits,
            ..TestHost::new()
        }
    }

    pub fn set_spawn(&self, mode: SpawnMode) {
        *locked(&self.spawn_mode) = mode;
    }

    /// Runs `hook` once, at the next spawn, before it answers.
    pub fn on_next_spawn(&self, hook: impl FnOnce() + Send + 'static) {
        *locked(&self.spawn_hook) = Some(Box::new(hook));
    }

    /// Joins every real thread the host started.
    pub fn join(&self) {
        let joins = std::mem::take(&mut *locked(&self.joins));
        for j in joins {
            let _ = j.join();
        }
    }

    /// The next `n` wears fail.
    pub fn fail_wears(&self, n: usize) {
        self.wear_fails.store(n, Ordering::SeqCst);
    }

    /// The next FPU set fails.
    pub fn fail_fpu(&self) {
        self.fpu_fails.store(true, Ordering::SeqCst);
    }

    /// Each read of the time stamp counter moves it by `step`.
    pub fn set_cycle_step(&self, step: u64) {
        self.cycle_step.store(step, Ordering::SeqCst);
    }

    /// The CPU time a thread's next read answers.
    pub fn set_cpu(&self, tid: i32, user: u64, system: u64) {
        locked(&self.cpu).insert(tid, (user, system));
    }

    /// The run time host thread `tid` reads; unscripted, the sum of its CPU time.
    pub fn set_runtime(&self, tid: i32, ns: u64) {
        locked(&self.runtime).insert(tid, ns);
    }

    /// The usage the own read of host thread `tid` answers; `tid` 0 answers for every thread
    /// that has none of its own. An unscripted thread's read answers `ENOSYS`.
    pub fn set_usage(&self, tid: i32, usage: Usage) {
        locked(&self.usage).insert(tid, usage);
    }

    /// The I/O counts the page of sentry thread `tid` holds of the calls the switcher answered.
    pub fn set_answered(&self, tid: i32, counts: [u64; 4]) {
        locked(&self.answered).insert(tid, counts);
    }

    /// How a sentry thread sleeps: each read answers the next of `answers`, the last one for
    /// good. An unscripted thread answers "other".
    pub fn set_sleep(&self, tid: i32, answers: &[TaskSleep]) {
        locked(&self.sleeps).insert(tid, answers.iter().copied().collect());
    }

    /// Makes descriptor `fd` answer `revents` to a poll.
    pub fn set_ready(&self, fd: i32, revents: i16) {
        locked(&self.ready).insert(fd, revents);
        self.notify();
    }

    /// Runs `action` once: the first time a poll that may wait (its timeout is not zero) lists
    /// descriptor `fd` and finds it not ready, before that poll waits. A poll of a zero timeout
    /// never runs it. It stands for what happens while a call waits, with no timed helper thread.
    pub fn on_wait(&self, fd: i32, action: impl FnOnce(&TestHost) + Send + 'static) {
        locked(&self.wait_hooks).insert(fd, Box::new(action));
    }

    /// Runs the wait hooks of the entries of a poll that is about to wait, none of which is
    /// ready; each hook runs with no lock of the host held.
    fn run_wait_hooks(&self, fds: &[PollEntry]) {
        let hooks: Vec<WaitHook> = {
            let mut h = locked(&self.wait_hooks);
            if h.is_empty() {
                return;
            }
            // A sleep on an `epoll` is one on each of its interests.
            fds.iter()
                .filter(|e| e.revents == 0)
                .flat_map(|e| io::interests_of(e.fd).unwrap_or_else(|| vec![e.fd]))
                .filter_map(|fd| h.remove(&fd))
                .collect()
        };
        for hook in hooks {
            hook(self);
        }
    }

    /// What the core asked.
    pub fn log(&self) -> Vec<HostLog> {
        locked(&self.log).clone()
    }

    fn record(&self, entry: HostLog) {
        locked(&self.log).push(entry);
    }

    /// The spaces made so far.
    pub fn spaces(&self) -> Vec<Arc<TestSpace>> {
        locked(&self.spaces).clone()
    }

    fn notify(&self) {
        let _g = locked(&self.park_lock);
        self.park_cond.notify_all();
    }

    fn wait(&self, timeout_ns: Option<u64>, still: impl Fn() -> bool) {
        let g = locked(&self.park_lock);
        if !still() {
            return;
        }
        let ms = Duration::from_millis(1);
        let d = timeout_ns.map_or(ms, |t| Duration::from_nanos(t).min(ms));
        let _ = self.park_cond.wait_timeout(g, d);
    }

    fn eventfd_number(&self) -> i32 {
        match self.next_eventfd.fetch_add(1, Ordering::SeqCst) {
            0 => FD_EVENTFD,
            k => FD_EVENTFD_MORE + k,
        }
    }

    /// `POLLIN` for an `epoll` that has a change of a socket to tell.
    fn told_of_sockets(&self, epfd: i32, ready: &HashMap<i32, i16>) -> i16 {
        let tells = io::interests_of(epfd).is_some_and(|fds| {
            fds.into_iter().any(|fd| {
                ready
                    .get(&fd)
                    .is_some_and(|&r| io::tells(epfd, fd, r, self.net.changes_of(fd)))
            })
        });
        if tells { POLLIN } else { 0 }
    }

    fn readiness(&self, fds: &mut [PollEntry]) -> usize {
        let eventfds = locked(&self.eventfds);
        let ready = locked(&self.ready);
        let mut n = 0;
        for e in fds.iter_mut() {
            let r = match eventfds.get(&e.fd) {
                Some(&count) if count > 0 => POLLIN,
                Some(_) => 0,
                None => ready
                    .get(&e.fd)
                    .copied()
                    .or_else(|| io::readiness(e.fd).map(|r| r | self.told_of_sockets(e.fd, &ready)))
                    .unwrap_or(0),
            };
            e.revents = r & (e.events | 0x38);
            if e.revents != 0 {
                n += 1;
            }
        }
        n
    }
}

impl Default for TestHost {
    fn default() -> TestHost {
        TestHost::new()
    }
}

impl fmt::Debug for TestHost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TestHost").finish_non_exhaustive()
    }
}

impl HostCore for TestHost {
    fn create_space(&self) -> SysResult<Arc<dyn Space>> {
        let space = Arc::new(TestSpace::new());
        locked(&self.spaces).push(Arc::clone(&space));
        Ok(space)
    }

    fn spawn(&self, f: Box<dyn FnOnce() + Send>) -> SysResult<()> {
        self.spawn_tenant(Box::new(move |_| f()))
    }

    fn spawn_tenant(&self, f: Box<dyn FnOnce(bool) + Send>) -> SysResult<()> {
        self.record(HostLog::Spawn);
        let hook = locked(&self.spawn_hook).take();
        if let Some(hook) = hook {
            hook();
        }
        let mode = *locked(&self.spawn_mode);
        match mode {
            SpawnMode::Panic => panic!("the test host was asked to spawn a thread"),
            SpawnMode::Answer(0) => {
                drop(f);
                Ok(())
            }
            SpawnMode::Answer(e) => Err(Errno(e)),
            SpawnMode::Threads => {
                let j = std::thread::spawn(move || f(true));
                locked(&self.joins).push(j);
                Ok(())
            }
        }
    }

    fn gettid(&self) -> i32 {
        TID.with(|t| {
            if t.get() == 0 {
                t.set(NEXT_TID.fetch_add(1, Ordering::SeqCst));
            }
            t.get()
        })
    }

    fn park(&self, word: &AtomicU32, expected: u32, timeout_ns: Option<u64>) {
        self.parks.fetch_add(1, Ordering::SeqCst);
        self.wait(timeout_ns, || word.load(Ordering::SeqCst) == expected);
    }

    fn unpark(&self, _word: &AtomicU32) {
        self.unparks.fetch_add(1, Ordering::SeqCst);
        self.notify();
    }

    fn poll(&self, fds: &mut [PollEntry], timeout_ns: Option<u64>) -> SysResult<usize> {
        self.polls.fetch_add(1, Ordering::SeqCst);
        let n = self.readiness(fds);
        if n > 0 || timeout_ns == Some(0) {
            return Ok(n);
        }
        self.run_wait_hooks(fds);
        self.wait(timeout_ns, || {
            let mut probe: Vec<PollEntry> = fds.to_vec();
            self.readiness(&mut probe) == 0
        });
        Ok(self.readiness(fds))
    }

    fn eventfd(&self, initial: u32, _semaphore: bool) -> SysResult<i32> {
        let fd = self.eventfd_number();
        locked(&self.eventfds).insert(fd, u64::from(initial));
        self.record(HostLog::Eventfd(fd));
        Ok(fd)
    }

    fn pipe2(&self, _packet: bool) -> SysResult<(i32, i32)> {
        let r = self.next_pipe.fetch_add(2, Ordering::SeqCst);
        Ok((r, r + 1))
    }

    fn read(&self, fd: i32, buf: &mut [u8]) -> SysResult<usize> {
        let mut eventfds = locked(&self.eventfds);
        let Some(count) = eventfds.get_mut(&fd) else {
            panic!("the test host reads no descriptor {fd}");
        };
        if *count == 0 || buf.len() < 8 {
            return Err(Errno::EAGAIN);
        }
        buf[..8].copy_from_slice(&count.to_ne_bytes());
        *count = 0;
        Ok(8)
    }

    fn write(&self, fd: i32, buf: &[u8]) -> SysResult<usize> {
        {
            let mut eventfds = locked(&self.eventfds);
            let Some(count) = eventfds.get_mut(&fd) else {
                panic!("the test host writes no descriptor {fd}");
            };
            let add = buf
                .first_chunk::<8>()
                .map(|b| u64::from_ne_bytes(*b))
                .ok_or(Errno::EINVAL)?;
            *count += add;
        }
        self.notify();
        Ok(8)
    }

    fn close(&self, fd: i32) {
        locked(&self.eventfds).remove(&fd);
        io::closed(fd);
        self.record(HostLog::Close(fd));
        self.net_closed(fd);
    }

    fn timerfd_create(&self, _clock: u32) -> SysResult<i32> {
        Ok(FD_TIMERFD)
    }

    fn timerfd_settime(&self, fd: i32, _flags: u32, new: [i64; 4]) -> SysResult<[i64; 4]> {
        self.record(HostLog::TimerSet(fd, new));
        Ok([0; 4])
    }

    fn clock_gettime(&self, clock: u32) -> SysResult<(i64, i64)> {
        let d = if clock == CLOCK_REALTIME {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|_| Errno::EINVAL)?
        } else {
            self.start.elapsed() + Duration::from_secs(1)
        };
        Ok((d.as_secs() as i64, i64::from(d.subsec_nanos())))
    }

    fn set_timer_slack(&self, ns: u64) -> SysResult<()> {
        self.record(HostLog::TimerSlack(ns));
        Ok(())
    }

    fn cycles(&self) -> u64 {
        let step = self.cycle_step.load(Ordering::SeqCst);
        self.cycles.fetch_add(step, Ordering::SeqCst)
    }

    fn wear(&self, id: Option<&FileIdentity>) -> SysResult<()> {
        let fail = self
            .wear_fails
            .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok();
        if fail {
            self.record(HostLog::WearFailed);
            return Err(Errno::EPERM);
        }
        self.record(HostLog::Wear(id.cloned()));
        Ok(())
    }

    fn one_user(&self) -> Option<&FileIdentity> {
        self.one_user.as_ref()
    }

    fn fpu_size(&self) -> SysResult<usize> {
        Ok(512)
    }

    fn fpu_get(&self, buf: &mut [u8]) -> SysResult<()> {
        buf.fill(0);
        Ok(())
    }

    fn fpu_set(&self, _buf: Option<&[u8]>) -> SysResult<()> {
        self.record(HostLog::FpuSet);
        if self.fpu_fails.swap(false, Ordering::SeqCst) {
            return Err(Errno::EINVAL);
        }
        Ok(())
    }

    fn xfeatures(&self) -> u64 {
        3
    }

    fn thread_cpu(&self, tid: i32) -> SysResult<(u64, u64)> {
        match locked(&self.cpu).get(&tid) {
            Some(&t) => Ok(t),
            None => panic!("the test host has no CPU time scripted for thread {tid}"),
        }
    }

    fn thread_runtime(&self, tid: i32) -> SysResult<u64> {
        if let Some(&ns) = locked(&self.runtime).get(&tid) {
            return Ok(ns);
        }
        let (user, system) = self.thread_cpu(tid)?;
        Ok(user.saturating_add(system))
    }

    fn answered_io(&self, tid: i32) -> [u64; 4] {
        locked(&self.answered)
            .get(&tid)
            .copied()
            .unwrap_or_default()
    }

    fn own_usage(&self) -> SysResult<Usage> {
        let tid = self.gettid();
        let usage = locked(&self.usage);
        usage
            .get(&tid)
            .or_else(|| usage.get(&0))
            .copied()
            .ok_or(Errno::ENOSYS)
    }

    fn task_sleep(&self, tid: i32) -> TaskSleep {
        let mut sleeps = locked(&self.sleeps);
        match sleeps.get_mut(&tid) {
            Some(q) if q.len() > 1 => q.pop_front().unwrap_or(TaskSleep::Other),
            Some(q) => q.front().copied().unwrap_or(TaskSleep::Other),
            None => TaskSleep::Other,
        }
    }

    fn launcher_rlimits(&self) -> [(u64, u64); 16] {
        self.limits
    }

    fn reserved_ranges(&self) -> Vec<(u64, u64)> {
        vec![RESERVED]
    }
}

/// What the core asked of a test space.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpaceLog {
    Read(u64, usize),
    Write(u64, usize),
    Enter,
    Kick(i32),
    Answers(bool),
    Publish(u64, Option<Answer>),
    DropCopied,
    /// A write left to the enter: address and length.
    Deferred(u64, usize),
}

/// The operation of a request a test space was asked of a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestOp {
    /// An `IO` request: `IO_READ`, `IO_WRITE`, `IO_PREAD` or `IO_PWRITE`.
    Io(u32),
    /// A direct socket send.
    Send,
    /// A direct socket receive.
    Recv,
}

/// One request a test space was asked of a number: its operation, the bytes asked and the
/// answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Request {
    pub op: RequestOp,
    pub asked: u64,
    pub answer: SysResult<u64>,
}

static NEXT_SPACE: AtomicUsize = AtomicUsize::new(1);

type KickHook = Box<dyn FnMut(i32) -> SysResult<()> + Send>;

/// The test space: application memory as a map of bytes, a log of every request, a scripted
/// fault address, and the published answers.
pub struct TestSpace {
    id: usize,
    memory: Mutex<BTreeMap<u64, u8>>,
    fault_at: Mutex<Option<u64>>,
    log: Mutex<Vec<SpaceLog>>,
    kicks: Mutex<VecDeque<SysResult<()>>>,
    exits: Mutex<VecDeque<SysResult<Exit>>>,
    published: Mutex<HashMap<u64, Answer>>,
    answers_turn: AtomicBool,
    call_done: Mutex<Option<SysResult<u64>>>,
    /// Whether the space carries calls; off by default.
    pub carries: AtomicBool,
    /// The calls armed: number, arguments, pass, least.
    pub armed: Mutex<Vec<ArmedCall>>,
    on_kick: Mutex<Option<KickHook>>,
    /// Whether the space offers pages of numbers; off by default.
    pub offers_numbers: AtomicBool,
    numbers: Mutex<Option<Arc<HeapNumbers>>>,
    pub enters: AtomicUsize,
    pub kicked: AtomicUsize,
    pub mm: mm::SpaceMmScript,
    /// A range no write reaches: `(addr, len)`.
    read_only: Mutex<Option<(u64, u64)>>,
    /// Whether the space takes writes for the enter; off by default.
    pub defers: AtomicBool,
    /// Whether a deferred write that would fault is kept, to fail at the flush; else the caller
    /// writes it now.
    pub defers_faults: AtomicBool,
    /// The kept writes that fail at the flush.
    failing: Mutex<Vec<(u64, usize)>>,
    /// The sockets the space's direct socket requests reach; none by default (the space offers
    /// no such request).
    pub sockets: Mutex<Option<std::sync::Weak<dyn SocketHost>>>,
    /// Every request of a number, in order.
    requests: Mutex<Vec<(i32, Request)>>,
}

/// The sockets a test space's direct requests move messages through: the host's.
pub trait SocketHost: Send + Sync {
    fn send_msg(&self, fd: i32, msg: &crate::net::OutMsg<'_>) -> SysResult<usize>;
    fn recv_msg(
        &self,
        fd: i32,
        len: usize,
        control: usize,
        flags: i32,
    ) -> SysResult<(usize, crate::net::InMsg)>;
    /// Whether number `fd` is a stream socket.
    fn is_stream(&self, fd: i32) -> bool;
}

impl SocketHost for TestHost {
    fn send_msg(&self, fd: i32, msg: &crate::net::OutMsg<'_>) -> SysResult<usize> {
        crate::net::HostNet::net_sendmsg(self, fd, msg)
    }

    fn recv_msg(
        &self,
        fd: i32,
        len: usize,
        control: usize,
        flags: i32,
    ) -> SysResult<(usize, crate::net::InMsg)> {
        crate::net::HostNet::net_recvmsg(self, fd, len, control, flags)
    }

    fn is_stream(&self, fd: i32) -> bool {
        self.socket_type(fd) == Some(1)
    }
}

/// A call a test space armed: number, arguments, pass, least.
pub type ArmedCall = (u32, [u64; 6], u32, u64);

impl TestSpace {
    pub fn new() -> TestSpace {
        TestSpace {
            id: NEXT_SPACE.fetch_add(1, Ordering::SeqCst),
            memory: Mutex::new(BTreeMap::new()),
            fault_at: Mutex::new(None),
            log: Mutex::new(Vec::new()),
            kicks: Mutex::new(VecDeque::new()),
            exits: Mutex::new(VecDeque::new()),
            published: Mutex::new(HashMap::new()),
            answers_turn: AtomicBool::new(true),
            call_done: Mutex::new(None),
            carries: AtomicBool::new(false),
            armed: Mutex::new(Vec::new()),
            on_kick: Mutex::new(None),
            offers_numbers: AtomicBool::new(false),
            numbers: Mutex::new(None),
            enters: AtomicUsize::new(0),
            kicked: AtomicUsize::new(0),
            mm: mm::SpaceMmScript::default(),
            read_only: Mutex::new(None),
            defers: AtomicBool::new(false),
            defers_faults: AtomicBool::new(false),
            failing: Mutex::new(Vec::new()),
            sockets: Mutex::new(None),
            requests: Mutex::new(Vec::new()),
        }
    }

    /// The requests the space was asked of number `fd`, in order.
    pub fn requests(&self, fd: i32) -> Vec<Request> {
        locked(&self.requests)
            .iter()
            .filter(|(n, _)| *n == fd)
            .map(|(_, r)| *r)
            .collect()
    }

    /// Logs a request of number `fd` and its answer.
    fn log_request(&self, fd: i32, op: RequestOp, asked: u64, answer: SysResult<u64>) {
        locked(&self.requests).push((fd, Request { op, asked, answer }));
    }

    /// The host the space's direct socket requests reach, while it offers them.
    fn socket_host(&self) -> Option<Arc<dyn SocketHost>> {
        locked(&self.sockets)
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
    }

    /// No write reaches `len` bytes at `addr` (a read still does).
    pub fn read_only(&self, addr: u64, len: u64) {
        *locked(&self.read_only) = Some((addr, len));
    }

    /// Whether a write of `len` bytes at `addr` faults.
    pub fn write_faults(&self, addr: u64, len: usize) -> bool {
        self.faults(addr, len)
            || locked(&self.read_only).is_some_and(|(at, n)| {
                addr < at.saturating_add(n) && at < addr.saturating_add(len as u64)
            })
    }

    /// The next kicks answer these, in order; then success.
    pub fn script_kicks(&self, answers: impl IntoIterator<Item = SysResult<()>>) {
        locked(&self.kicks).extend(answers);
    }

    /// Every later kick answers what `hook` answers, after the scripted ones.
    pub fn on_kick(&self, hook: impl FnMut(i32) -> SysResult<()> + Send + 'static) {
        *locked(&self.on_kick) = Some(Box::new(hook));
    }

    /// The next enters answer these, in order; then a kick.
    pub fn script_exits(&self, exits: impl IntoIterator<Item = SysResult<Exit>>) {
        locked(&self.exits).extend(exits);
    }

    /// A read or write that touches `addr` faults.
    pub fn fault_at(&self, addr: u64) {
        *locked(&self.fault_at) = Some(addr);
    }

    /// No byte faults any more, and no range is read-only.
    pub fn clear_fault(&self) {
        *locked(&self.fault_at) = None;
        *locked(&self.read_only) = None;
    }

    /// Whether the space turns answers (else `answers` answers false, "nothing to turn yet").
    pub fn set_answers_turn(&self, turn: bool) {
        self.answers_turn.store(turn, Ordering::SeqCst);
    }

    /// The answer `call_done` gives once.
    pub fn set_call_done(&self, result: SysResult<u64>) {
        *locked(&self.call_done) = Some(result);
    }

    pub fn log(&self) -> Vec<SpaceLog> {
        locked(&self.log).clone()
    }

    pub fn published(&self) -> HashMap<u64, Answer> {
        locked(&self.published).clone()
    }

    /// The pages of numbers the space made, if any.
    pub fn heap_numbers(&self) -> Option<Arc<HeapNumbers>> {
        locked(&self.numbers).clone()
    }

    /// Writes application memory directly, as a test sets an argument.
    pub fn poke(&self, addr: u64, bytes: &[u8]) {
        let mut m = locked(&self.memory);
        for (i, b) in bytes.iter().enumerate() {
            m.insert(addr + i as u64, *b);
        }
    }

    fn faults(&self, addr: u64, len: usize) -> bool {
        locked(&self.fault_at).is_some_and(|f| f >= addr && f < addr.saturating_add(len as u64))
    }
}

impl Default for TestSpace {
    fn default() -> TestSpace {
        TestSpace::new()
    }
}

impl fmt::Debug for TestSpace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TestSpace")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl SpaceCore for TestSpace {
    fn enter(&self, _regs: &mut Regs) -> SysResult<Exit> {
        self.enters.fetch_add(1, Ordering::SeqCst);
        locked(&self.log).push(SpaceLog::Enter);
        locked(&self.exits).pop_front().unwrap_or(Ok(Exit::Kick))
    }

    fn kick(&self, tid: i32) -> SysResult<()> {
        self.kicked.fetch_add(1, Ordering::SeqCst);
        locked(&self.log).push(SpaceLog::Kick(tid));
        if tid <= 0 {
            return Err(Errno::EINVAL);
        }
        if let Some(answer) = locked(&self.kicks).pop_front() {
            return answer;
        }
        match locked(&self.on_kick).as_mut() {
            Some(hook) => hook(tid),
            None => Ok(()),
        }
    }

    fn answers(&self, on: bool) -> bool {
        locked(&self.log).push(SpaceLog::Answers(on));
        self.answers_turn.load(Ordering::SeqCst)
    }

    fn publish(&self, nr: u64, answer: Option<Answer>) -> bool {
        locked(&self.log).push(SpaceLog::Publish(nr, answer));
        let mut p = locked(&self.published);
        match answer {
            Some(a) => p.insert(nr, a),
            None => p.remove(&nr),
        };
        true
    }

    fn call_done(&self) -> Option<SysResult<u64>> {
        locked(&self.call_done).take()
    }

    fn numbers(&self) -> Option<Arc<dyn crate::platform::Numbers>> {
        if !self.offers_numbers.load(Ordering::SeqCst) {
            return None;
        }
        let mut n = locked(&self.numbers);
        let pages = n.get_or_insert_with(|| Arc::new(HeapNumbers::new()));
        Some(Arc::clone(pages) as Arc<dyn crate::platform::Numbers>)
    }

    fn arm_call(&self, nr: u32, args: [u64; 6], pass: u32, least: u64) -> bool {
        if !self.carries.load(Ordering::SeqCst) {
            return false;
        }
        locked(&self.armed).push((nr, args, pass, least));
        true
    }

    fn drop_copied(&self) {
        locked(&self.log).push(SpaceLog::DropCopied);
    }

    fn defer_write(&self, addr: u64, bytes: &[u8]) -> bool {
        if !self.defers.load(Ordering::SeqCst) {
            return false;
        }
        if self.write_faults(addr, bytes.len()) {
            if !self.defers_faults.load(Ordering::SeqCst) {
                return false;
            }
            locked(&self.log).push(SpaceLog::Deferred(addr, bytes.len()));
            locked(&self.failing).push((addr, bytes.len()));
            return true;
        }
        locked(&self.log).push(SpaceLog::Deferred(addr, bytes.len()));
        let mut m = locked(&self.memory);
        for (i, b) in bytes.iter().enumerate() {
            m.insert(addr + i as u64, *b);
        }
        true
    }

    fn flush_writes(&self) -> SysResult<()> {
        if locked(&self.failing).pop().is_some() {
            return Err(Errno::EFAULT);
        }
        Ok(())
    }

    fn read(&self, addr: u64, buf: &mut [u8]) -> SysResult<()> {
        locked(&self.log).push(SpaceLog::Read(addr, buf.len()));
        if self.faults(addr, buf.len()) {
            return Err(Errno::EFAULT);
        }
        let m = locked(&self.memory);
        for (i, b) in buf.iter_mut().enumerate() {
            *b = m.get(&(addr + i as u64)).copied().unwrap_or(0);
        }
        Ok(())
    }

    fn write(&self, addr: u64, buf: &[u8]) -> SysResult<()> {
        // A write comes after the deferred ones, as the switcher's flush comes first.
        self.flush_writes()?;
        locked(&self.log).push(SpaceLog::Write(addr, buf.len()));
        if self.write_faults(addr, buf.len()) {
            return Err(Errno::EFAULT);
        }
        let mut m = locked(&self.memory);
        for (i, b) in buf.iter().enumerate() {
            m.insert(addr + i as u64, *b);
        }
        Ok(())
    }

    fn stat(&self) -> SysResult<(u64, u64)> {
        Ok((self.mm.resident.load(Ordering::SeqCst), 0))
    }

    fn id(&self) -> usize {
        self.id
    }
}

/// One record the core wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub level: Level,
    pub limit: Limit,
    pub event: String,
    pub fields: Vec<(String, String)>,
}

/// A log sink that keeps every record.
#[derive(Debug, Default)]
pub struct RecordingLog {
    records: Mutex<Vec<Record>>,
}

impl RecordingLog {
    pub fn records(&self) -> Vec<Record> {
        locked(&self.records).clone()
    }

    /// The records of one event.
    pub fn of(&self, event: &str) -> Vec<Record> {
        self.records()
            .into_iter()
            .filter(|r| r.event == event)
            .collect()
    }
}

impl LogSink for RecordingLog {
    fn record(&self, level: Level, limit: Limit, event: &str, fields: &[(&str, Value<'_>)]) {
        let fields = fields
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.to_string()))
            .collect();
        locked(&self.records).push(Record {
            level,
            limit,
            event: event.to_owned(),
            fields,
        });
    }
}

/// A listener that keeps every event.
#[derive(Debug, Default)]
pub struct Events {
    events: Mutex<Vec<KernelEvent>>,
}

impl Events {
    pub fn all(&self) -> Vec<KernelEvent> {
        locked(&self.events).clone()
    }
}

impl Listener for Events {
    fn event(&self, event: &KernelEvent) {
        locked(&self.events).push(*event);
    }
}

/// A kernel over a test host, with its log and its events.
#[derive(Debug)]
pub struct World {
    pub host: Arc<TestHost>,
    pub kernel: Arc<Kernel>,
    pub log: Arc<RecordingLog>,
    pub events: Arc<Events>,
}

impl World {
    /// A kernel with every subsystem's arms over a new test host.
    pub fn new() -> World {
        World::with(TestHost::new(), CallTable::build())
    }

    /// A kernel with a dispatch table of the test's over `host`.
    pub fn with(host: TestHost, calls: CallTable) -> World {
        World::built(host, calls, true, Default::default())
    }

    /// A kernel whose record locks stay in its own table, as a launcher that starts the sentry
    /// with no record locks of the guest kernel asks.
    pub fn without_guest_record_locks() -> World {
        let host = TestHost::new();
        World::built(host, CallTable::build(), false, Default::default())
    }

    /// A kernel whose start closes some of what its sockets have.
    pub fn with_features(features: crate::net::Features) -> World {
        World::built(TestHost::new(), CallTable::build(), true, features)
    }

    fn built(
        host: TestHost,
        calls: CallTable,
        guest_record_locks: bool,
        features: crate::net::Features,
    ) -> World {
        let host = Arc::new(host);
        let log = Arc::new(RecordingLog::default());
        let kernel = Kernel::with_calls(
            Arc::clone(&host) as Arc<dyn crate::platform::Host>,
            KernelConfig {
                log: Arc::clone(&log) as Arc<dyn LogSink>,
                guest_record_locks,
                features,
            },
            calls,
        )
        .unwrap_or_else(|e| panic!("a kernel over the test host: {e}"));
        let events = Arc::new(Events::default());
        kernel.add_listener(Arc::clone(&events) as Arc<dyn Listener>);
        World {
            host,
            kernel,
            log,
            events,
        }
    }

    /// Steps 1 to 9 of a spawn of root's process, with no job.
    pub fn made(&self) -> Made {
        self.made_with(&SpawnRequest {
            argv: vec![b"/bin/true".to_vec()],
            ..SpawnRequest::default()
        })
        .unwrap_or_else(|e| panic!("a process over the test host: {e}"))
    }

    pub fn made_with(&self, req: &SpawnRequest) -> SysResult<Made> {
        self.kernel.make_process(req)
    }

    /// A thread's context over a made process, its host thread ID recorded.
    pub fn context(&self) -> ThreadContext {
        let made = self.made();
        let ctx = ThreadContext::new(
            Arc::clone(&self.kernel),
            Arc::clone(&made.thread),
            Arc::clone(&made.process),
            Arc::clone(&made.space),
        );
        made.thread.set_host_tid(4242);
        ctx
    }

    /// The context's space moves socket messages between the application's pages and the
    /// host's sockets, as a space of the switcher does.
    pub fn space_moves_sockets(&self, ctx: &ThreadContext) {
        let host: Arc<dyn SocketHost> = Arc::clone(&self.host) as Arc<dyn SocketHost>;
        *locked(&self.space_of(ctx).sockets) = Some(Arc::downgrade(&host));
    }

    /// The test space of a context.
    pub fn space_of(&self, ctx: &ThreadContext) -> Arc<TestSpace> {
        let id = ctx.space.id();
        self.host
            .spaces()
            .into_iter()
            .find(|s| s.id() == id)
            .unwrap_or_else(|| panic!("no test space {id}"))
    }
}

impl Default for World {
    fn default() -> World {
        World::new()
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
