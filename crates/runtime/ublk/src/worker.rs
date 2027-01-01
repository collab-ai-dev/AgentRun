//! A ring thread: one `io_uring` that fetches and commits the tags of every queue it holds,
//! whatever device each belongs to. A queue goes to the ring thread that holds the fewest
//! queues.
//!
//! The thread serves every tag of a queue at once. Writes, flushes and discards are served on
//! it. A read is tried on it first, within [`INLINE_BUDGET`] of such tries a pass, through its
//! backing's `read_now`; one that would wait, and one the budget left untried, is handed to the
//! backing as a read that holds no thread (`read_detached`), or, where the backing starts none,
//! to the device I/O pool ([`ReadPool`]). Either answers through a channel and the ring's wake
//! descriptor; the thread copies the answer into the request and commits it. A read that waits
//! holds up no other tag of its queue and no other queue of its thread.
//!
//! The thread runs over any [`QueueRing`]: the kernel's ring and mapped descriptors on Linux,
//! a fake in tests. Request data moves by user copy on the queue's character device.

use std::collections::VecDeque;
use std::fmt;
use std::io;
use std::os::fd::OwnedFd;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_ublk_sys::abi::{
    UBLK_IO_RES_OK, UBLK_U_IO_COMMIT_AND_FETCH_REQ, UBLK_U_IO_FETCH_REQ, user_copy_offset,
};
use agentrun_ublk_sys::{IoCompletion, UblkIoCommand, UblkIoDescriptor};
use parking_lot::{Condvar, Mutex};
use snafu::ResultExt;

use crate::error::{ControlGoneSnafu, IoSnafu, Result};
use crate::metrics::{DeviceFailure, METRICS, ReadPath, ReadStep, ThreadKind, UblkMetrics};
use crate::queue::{QueueState, TagEvent, TagState, command_token, split_token};
use crate::refusal::{Left, refuse_until_stopped};
use crate::request::{
    Answer, BackendSlot, Bound, Detached, Handed, IoOp, errno, is_large_read, map_request, serve,
};
use crate::rings::{ENTER_GIVE_UP, Patience, goes_away};
use crate::shape::DeviceShape;
use crate::spares::SPARES;
use crate::wake::Wake;

/// The time a ring thread spends trying reads on itself between two entries of its ring.
pub const INLINE_BUDGET: Duration = Duration::from_micros(100);

/// The completions of one queue that a pass serves before those of the thread's other queues: a
/// queue with many requests holds up none with one.
const QUEUE_TURN: u32 = 32;

/// The answers that a thread commits before it hands them to the driver, with more to serve: the
/// guest of the first one waits for no more than these.
const COMMITS_TOGETHER: usize = 32;

/// The bytes that a thread copies into requests before it hands their answers to the driver: a
/// guest's fault answered beside a prefault's large reads waits for one of those and not for 32.
const COPIED_TOGETHER: usize = 256 << 10;

/// The answers of handed-off reads that a pass takes, before it serves completions again.
const ANSWERS_A_PASS: usize = 64;

/// The user data of the wake descriptor's poll.
const WAKE: u64 = u64::MAX;

/// A read the device I/O pool serves.
struct PoolJob {
    bound: Arc<Bound>,
    offset: u64,
    length: usize,
    done: Detached,
    /// When it was handed to the pool.
    queued: Instant,
}

/// The reads handed to the device I/O pool and not yet taken, and whether the pool closed.
#[derive(Default)]
struct PoolState {
    jobs: VecDeque<PoolJob>,
    closed: bool,
}

/// What the pool's threads share: its queue, the condition a thread waits on for a job, and
/// where the pool, its threads and the ring threads it serves are counted.
struct PoolShared {
    state: Mutex<PoolState>,
    ready: Condvar,
    metrics: &'static UblkMetrics,
}

impl PoolShared {
    /// Takes the oldest job, waiting while there is none; `None` once the pool closed and its
    /// queue is empty.
    fn next(&self) -> Option<PoolJob> {
        let mut state = self.state.lock();
        loop {
            if let Some(job) = state.jobs.pop_front() {
                self.metrics.pool_queued(state.jobs.len() as u64);
                return Some(job);
            }
            if state.closed {
                return None;
            }
            self.ready.wait(&mut state);
        }
    }

    /// Ends the pool: its threads serve what is queued, then end.
    fn close(&self) {
        self.state.lock().closed = true;
        self.ready.notify_all();
    }
}

/// What a queue that ended leaves to close.
type Closing = Box<dyn FnOnce() + Send>;

/// The device I/O pool: threads, shared by every ring thread of the process, that serve the
/// reads no backing detaches, each on a thread that may block; and the thread that closes what
/// ended queues leave.
pub struct ReadPool {
    shared: Arc<PoolShared>,
    threads: usize,
    closing: Sender<Closing>,
}

impl fmt::Debug for ReadPool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReadPool")
            .field("threads", &self.threads)
            .finish_non_exhaustive()
    }
}

impl ReadPool {
    /// Starts a pool of `threads` threads (at least one), named `ublk-io-<n>`.
    pub fn start(threads: usize) -> Result<Arc<Self>> {
        Self::start_counted(threads, &METRICS)
    }

    /// Starts the pool, counting its reads and threads, and its ring threads', in `metrics`.
    pub(crate) fn start_counted(
        threads: usize,
        metrics: &'static UblkMetrics,
    ) -> Result<Arc<Self>> {
        let threads = threads.max(1);
        let shared = Arc::new(PoolShared {
            state: Mutex::new(PoolState::default()),
            ready: Condvar::new(),
            metrics,
        });
        for n in 0..threads {
            let worker = Arc::clone(&shared);
            metrics.threads(ThreadKind::Pool, 1);
            let spawned = std::thread::Builder::new()
                .name(format!("ublk-io-{n}"))
                .spawn(move || {
                    pool_thread(&worker);
                    metrics.threads(ThreadKind::Pool, -1);
                });
            if let Err(error) = spawned {
                metrics.threads(ThreadKind::Pool, -1);
                // The threads already started end with the pool that failed to start.
                shared.close();
                return Err(error).context(IoSnafu {
                    op: "spawn a device I/O thread",
                });
            }
        }
        let (closing, closings) = mpsc::channel::<Closing>();
        let spawned = std::thread::Builder::new()
            .name("ublk-close".to_owned())
            .spawn(move || closings.into_iter().for_each(|close| close()));
        if let Err(error) = spawned {
            shared.close();
            return Err(error).context(IoSnafu {
                op: "spawn the closing thread",
            });
        }
        Ok(Arc::new(ReadPool {
            shared,
            threads,
            closing,
        }))
    }

    /// Has the closing thread do `close`, which may wait; without that thread it is done here.
    fn close_later(&self, close: Closing) {
        if let Err(mpsc::SendError(close)) = self.closing.send(close) {
            close();
        }
    }

    /// The pool's threads.
    pub fn threads(&self) -> usize {
        self.threads
    }

    /// Hands `job` to the pool and wakes one of its threads.
    fn submit(&self, job: PoolJob) {
        let mut state = self.shared.state.lock();
        if state.closed {
            // Dropped, it answers its read `EIO`.
            return;
        }
        state.jobs.push_back(job);
        self.shared.metrics.pool_queued(state.jobs.len() as u64);
        drop(state);
        self.shared.ready.notify_one();
    }
}

impl Drop for ReadPool {
    /// The pool's threads serve what is queued, then end; none is waited for, as one may be
    /// held by a read that waits.
    fn drop(&mut self) {
        self.shared.close();
    }
}

/// A pool thread: serves jobs until the pool closes.
fn pool_thread(shared: &PoolShared) {
    let metrics = shared.metrics;
    while let Some(job) = shared.next() {
        let PoolJob {
            bound,
            offset,
            length,
            done,
            queued: handed,
        } = job;
        let began = Instant::now();
        metrics.pool_wait(began.saturating_duration_since(handed));
        let mut buf = done.buffer(length);
        let read = catch_unwind(AssertUnwindSafe(|| {
            bound.backing().read_at(offset, &mut buf)
        }));
        // Its pool step runs from the thread's first look at it to its answer.
        metrics.read_step(ReadStep::Pool, began.elapsed());
        match read {
            Ok(read) => done.finish(buf, read),
            Err(_) => done.panicked(),
        }
        metrics.busy(ThreadKind::Pool, began.elapsed());
    }
}

/// An answer of a read handed off, on its way back to its ring thread.
struct Answered {
    index: usize,
    generation: u64,
    tag: u16,
    buf: Vec<u8>,
    answer: Answer,
    /// When it was answered, so its wait for its ring thread is counted.
    at: Instant,
}

/// A queue's descriptors, mapped from its character device.
pub trait Descriptors: Send {
    /// A copy of tag `tag`'s descriptor; `None` past the depth.
    fn get(&self, tag: u16) -> Option<UblkIoDescriptor>;
}

/// Maps the descriptors of a device's queue (its ID and its depth) from its character device. A
/// map and an unmap wait for the locks of the process's address space, which every fault and map of
/// some hundred threads takes, so neither is made on a ring thread: whoever hands a queue over maps
/// it, and the closing thread unmaps it.
pub type MapDescriptors =
    Box<dyn Fn(&Arc<OwnedFd>, u16, u16) -> io::Result<Box<dyn Descriptors>> + Send + Sync>;

/// What a ring thread needs of its ring and of its queues' character devices.
pub trait QueueRing: Send + 'static {
    /// How a queue's descriptors are mapped.
    fn maps(&self) -> MapDescriptors;
    /// The submissions that fit before the ring is full.
    fn room(&mut self) -> usize;
    /// The submissions that the kernel has yet to take.
    fn queued(&mut self) -> usize;
    /// Queues a fetch or a commit-and-fetch (`op`) of `cmd`'s tag on `device`.
    fn push_command(
        &mut self,
        device: &Arc<OwnedFd>,
        op: u32,
        cmd: &UblkIoCommand,
        user_data: u64,
    ) -> io::Result<()>;
    /// Queues a one-shot poll for readability of `fd`.
    fn push_poll(&mut self, fd: &Arc<OwnedFd>, user_data: u64) -> io::Result<()>;
    /// Submits what is queued and waits for at least `want` completions.
    fn submit_and_wait(&mut self, want: usize) -> io::Result<usize>;
    /// Moves every ready completion into `out`.
    fn reap(&mut self, out: &mut Vec<IoCompletion>);
    /// Whether completions wait in the kernel because the ring had no room for them.
    fn has_overflowed(&mut self) -> bool;
    /// Forgets the submissions that the kernel has yet to take, with the files they hold open.
    /// The ring is entered no more.
    fn forget_queued(&mut self);
}

/// What a queue serves: its device's character device, its place on the device, and the
/// device's backend, size and health.
#[derive(Debug)]
pub struct QueueSpec {
    pub device: Arc<OwnedFd>,
    pub dev_id: u32,
    pub q_id: u16,
    pub shape: DeviceShape,
    /// The disk's bytes now (a started device may be resized).
    pub size: Arc<AtomicU64>,
    pub backend: Arc<BackendSlot>,
    pub health: Arc<DeviceHealth>,
    /// Whether the thread clears `CAP_SYS_ADMIN` from its effective set around the first
    /// fetch, so the driver counts no queue as privileged and scans no partition.
    pub clear_admin: bool,
}

/// A device's failure, which any of its queues raises.
#[derive(Debug, Default)]
pub struct DeviceHealth {
    reason: OnceLock<String>,
    failures: Failures,
    /// The device is being stopped: its queues end because they are to.
    stopping: AtomicBool,
}

/// Where the failures of a process's devices are told, each once as it happens: whoever holds the
/// devices needs no look at each of them to learn of it.
#[derive(Clone, Default)]
pub struct Failures {
    told: Arc<OnceLock<Box<dyn Fn() + Send + Sync>>>,
}

impl std::fmt::Debug for Failures {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Failures")
            .field("told", &self.told.get().is_some())
            .finish()
    }
}

impl Failures {
    /// Calls `tell` for each device that fails from here on. It runs on the thread that met the
    /// failure, a ring thread as a rule, and may not wait. The first one given stays.
    pub fn tell(&self, tell: Box<dyn Fn() + Send + Sync>) {
        let _ = self.told.set(tell);
    }
}

impl DeviceHealth {
    /// The health of a device whose failure is told to `failures`.
    pub fn telling(failures: &Failures) -> Self {
        DeviceHealth {
            failures: failures.clone(),
            ..DeviceHealth::default()
        }
    }

    /// Raises the failure, counts it and tells it. The first reason stays: a later one follows
    /// from it.
    pub fn fail(&self, what: DeviceFailure, reason: impl Into<String>) {
        if self.reason.set(reason.into()).is_err() {
            return;
        }
        crate::METRICS.device_failed(what);
        if let Some(tell) = self.failures.told.get() {
            tell();
        }
    }

    /// Why the device failed; none while it serves.
    pub fn reason(&self) -> Option<&str> {
        self.reason.get().map(String::as_str)
    }

    /// The device is stopped from here on. Said before the driver is asked, so that no queue ends
    /// ahead of it.
    pub fn stops(&self) {
        self.stopping.store(true, Ordering::Release);
    }

    fn is_stopping(&self) -> bool {
        self.stopping.load(Ordering::Acquire)
    }
}

/// What a read or a write of a device's bytes that panicked says of the device.
const PANICKED: &str = "serving a request panicked";

/// How a queue ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QueueEnd {
    /// The driver aborted every fetch: the device stopped.
    Stopped,
    /// A command of the queue failed with `errno`.
    Failed { errno: i32 },
}

/// A queue's end, once it ended, and whether somebody waits for it.
#[derive(Debug, Default)]
struct Ending {
    end: Option<QueueEnd>,
    is_awaited: bool,
}

/// A queue's end, which its ring thread tells and its handle waits for.
type Done = Arc<(Mutex<Ending>, Condvar)>;

/// A queue a ring thread serves: its end, once it ended, and the time its oldest request has
/// been held.
#[derive(Debug)]
pub struct QueueHandle {
    done: Done,
    busy_since: Arc<AtomicU64>,
    epoch: Instant,
}

impl QueueHandle {
    /// Waits for the queue's end, at most `wait`. Its device has to be stopped: a queue whose
    /// ring broke answers the driver until somebody waits for its end, and no longer.
    pub fn join(&self, wait: Duration) -> Option<QueueEnd> {
        let (ending, changed) = &*self.done;
        let mut ending = ending.lock();
        ending.is_awaited = true;
        let deadline = Instant::now() + wait;
        while ending.end.is_none() {
            if changed.wait_until(&mut ending, deadline).timed_out() {
                break;
            }
        }
        ending.end
    }

    /// Whether the queue's thread has held one request for `stall` or longer.
    pub fn stalled(&self, stall: Duration) -> bool {
        let since = self.busy_since.load(Ordering::Acquire);
        since != 0
            && self
                .epoch
                .elapsed()
                .saturating_sub(Duration::from_nanos(since))
                >= stall
    }
}

/// A queue's place on a ring thread, counted from the choice of the thread to the queue's end.
#[derive(Debug)]
pub(crate) struct Place {
    queues: Arc<AtomicUsize>,
}

impl Drop for Place {
    fn drop(&mut self) {
        self.queues.fetch_sub(1, Ordering::Relaxed);
    }
}

/// A queue on its way to its ring thread.
#[derive(Debug)]
pub struct Arming {
    answer: Receiver<Result<QueueHandle>>,
}

impl Arming {
    /// Waits until every tag of the queue is armed.
    pub fn wait(self) -> Result<QueueHandle> {
        self.answer.recv().map_err(|_| ControlGoneSnafu.build())?
    }
}

enum Command {
    Serve(
        Box<QueueSpec>,
        Box<dyn Descriptors>,
        Place,
        SyncSender<Result<QueueHandle>>,
    ),
}

/// A ring thread and the way to it.
pub struct QueueThread {
    maps: MapDescriptors,
    commands: Option<Sender<Command>>,
    wake: Arc<Wake>,
    queues: Arc<AtomicUsize>,
    alive: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl fmt::Debug for QueueThread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("QueueThread")
            .field("queues", &self.queues())
            .field("alive", &self.is_alive())
            .finish_non_exhaustive()
    }
}

impl QueueThread {
    /// Starts a ring thread named `name` over `ring`: a caller writes `notify` after handing a
    /// queue over, and the ring polls `poll` (one eventfd serves as both on Linux). Reads no
    /// backing detaches go to `pool`. The thread enters `spare` once `ring` broke, to answer what
    /// its queues' devices still wait for.
    pub fn start<R: QueueRing>(
        ring: R,
        spare: R,
        notify: Arc<OwnedFd>,
        poll: Arc<OwnedFd>,
        name: String,
        pool: Arc<ReadPool>,
    ) -> Result<Self> {
        let queues = Arc::new(AtomicUsize::new(0));
        let alive = Arc::new(AtomicBool::new(true));
        let (tx, rx) = mpsc::channel();
        let living = Arc::clone(&alive);
        let wake = Arc::new(Wake::new(notify, poll));
        let woken = Arc::clone(&wake);
        let metrics = pool.shared.metrics;
        let maps = ring.maps();
        metrics.threads(ThreadKind::Ring, 1);
        let thread = std::thread::Builder::new()
            .name(name)
            .spawn(move || {
                Worker::new(ring, spare, woken, pool).run(rx, &living);
                metrics.threads(ThreadKind::Ring, -1);
            })
            .context(IoSnafu {
                op: "spawn a ublk ring thread",
            })
            .inspect_err(|_| metrics.threads(ThreadKind::Ring, -1))?;
        Ok(QueueThread {
            maps,
            commands: Some(tx),
            wake,
            queues,
            alive,
            thread: Some(thread),
        })
    }

    /// The queues the thread holds.
    pub fn queues(&self) -> usize {
        self.queues.load(Ordering::Relaxed)
    }

    /// Whether the thread serves: its ring did not break.
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Acquire)
    }

    /// Takes a place for a queue on this thread.
    pub(crate) fn place(&self) -> Place {
        self.queues.fetch_add(1, Ordering::Relaxed);
        Place {
            queues: Arc::clone(&self.queues),
        }
    }

    /// Hands `spec` to the thread, which arms every tag of the queue before it answers.
    pub fn serve(&self, spec: QueueSpec) -> Result<QueueHandle> {
        self.begin(spec, self.place())?.wait()
    }

    /// Maps the queue's descriptors and hands `spec` to the thread, on the `place` taken for it
    /// there.
    pub(crate) fn begin(&self, spec: QueueSpec, place: Place) -> Result<Arming> {
        let descriptors =
            (self.maps)(&spec.device, spec.q_id, spec.shape.queue_depth).context(IoSnafu {
                op: format!("map the descriptors of queue {}", spec.q_id),
            })?;
        let (reply, answer) = mpsc::sync_channel(1);
        let command = Command::Serve(Box::new(spec), descriptors, place, reply);
        let sent = (self.commands.as_ref()).is_some_and(|tx| tx.send(command).is_ok());
        if !sent {
            return ControlGoneSnafu.fail();
        }
        self.wake.notify();
        Ok(Arming { answer })
    }
}

impl Drop for QueueThread {
    /// Tells the thread to end, and waits for one that holds no queue. A thread that still
    /// holds a queue serves it until the queue ends or the process does, and is not waited
    /// for: a device left started for the next process keeps its queues, and a wait for them
    /// would hold the process's exit for as long as the device stands.
    fn drop(&mut self) {
        self.commands = None;
        self.wake.notify();
        if let Some(thread) = self.thread.take()
            && self.queues() == 0
        {
            let _ = thread.join();
        }
    }
}

pub(crate) struct Slot {
    pub(crate) spec: QueueSpec,
    descriptors: Box<dyn Descriptors>,
    state: QueueState,
    /// The slot's generation: an answer for an earlier queue in this slot is dropped.
    generation: u64,
    done: Done,
    busy_since: Arc<AtomicU64>,
    failure: Option<i32>,
    /// Given back as the slot goes.
    _place: Place,
}

impl Slot {
    /// Whether somebody waits for the queue's end, or nobody ever will.
    pub(crate) fn is_awaited(&self) -> bool {
        Arc::strong_count(&self.done) == 1 || self.done.0.lock().is_awaited
    }
}

/// How a request a pass took ended on that pass.
enum Started {
    /// Answered: commit this result.
    Answered(i32),
    /// Handed off: its answer comes back through the channel.
    Pending,
}

struct Worker<R: QueueRing> {
    ring: R,
    /// Entered once `ring` broke.
    spare: R,
    wake: Arc<Wake>,
    slots: Vec<Option<Slot>>,
    epoch: Instant,
    buffer: Vec<u8>,
    pool: Arc<ReadPool>,
    /// Where its reads and its busy time are counted: its pool's.
    metrics: &'static UblkMetrics,
    answers: Receiver<Answered>,
    answer_tx: Sender<Answered>,
    generations: u64,
    /// Time spent trying reads on this thread since it last entered its ring.
    spent: Duration,
    /// When this thread's last wait ended, while it serves what that wait brought.
    serving_from: Option<Instant>,
    /// Completions taken from the ring and not yet served.
    reaped: Vec<IoCompletion>,
    /// The commits queued since the ring was entered last, and when the first of them was.
    commits: usize,
    committed_from: Option<Instant>,
    /// The bytes copied into requests since then.
    copied: usize,
    /// Why the ring serves nothing any more.
    broken: Option<String>,
}

impl<R: QueueRing> Worker<R> {
    fn new(ring: R, spare: R, wake: Arc<Wake>, pool: Arc<ReadPool>) -> Self {
        let (answer_tx, answers) = mpsc::channel();
        let metrics = pool.shared.metrics;
        Worker {
            ring,
            spare,
            wake,
            slots: Vec::new(),
            epoch: Instant::now(),
            buffer: Vec::new(),
            pool,
            metrics,
            answers,
            answer_tx,
            generations: 0,
            spent: Duration::ZERO,
            serving_from: None,
            reaped: Vec::new(),
            commits: 0,
            committed_from: None,
            copied: 0,
            broken: None,
        }
    }

    /// Serves until the thread is told to end and holds no queue. A thread that cannot go on
    /// takes no queue any more and fails the devices of those it holds.
    fn run(mut self, commands: Receiver<Command>, alive: &AtomicBool) {
        let served = catch_unwind(AssertUnwindSafe(|| self.serve(&commands)));
        alive.store(false, Ordering::Release);
        drop(commands);
        let reason = match served {
            Ok(()) => self.broken.take(),
            Err(_) => Some("its ring thread panicked".to_owned()),
        };
        if let Some(reason) = reason {
            self.give_up(&reason);
        }
    }

    /// Ends every queue with `reason`. The devices' failure is raised first, for whoever ends
    /// their guests and stops them. The stop waits for the requests that were being served here:
    /// until then the thread answers each with an error.
    fn give_up(self, reason: &str) {
        self.metrics.ring_thread_ended();
        for slot in self.slots.iter().flatten() {
            slot.spec.health.fail(DeviceFailure::Ring, reason);
        }
        let Worker {
            mut ring,
            spare,
            slots,
            ..
        } = self;
        ring.forget_queued();
        let mut left: Vec<Option<Left>> = (slots.into_iter().flatten())
            .map(|slot| Some(Left::new(slot)))
            .collect();
        refuse_until_stopped(spare, &mut left);
        // With no ring to answer over, an older driver takes the requests back as this one closes.
        drop(ring);
        left.into_iter().flatten().for_each(Left::end);
    }

    fn serve(&mut self, commands: &Receiver<Command>) {
        let mut closed = false;
        let mut polling = self.arm_wake();
        let mut completions: Vec<IoCompletion> = Vec::new();
        loop {
            loop {
                match commands.try_recv() {
                    Ok(Command::Serve(spec, descriptors, place, reply)) => {
                        let _ = reply.send(self.arm(*spec, descriptors, place));
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        closed = true;
                        break;
                    }
                }
            }
            let mut answers = 0;
            while answers < ANSWERS_A_PASS
                && let Ok(answered) = self.answers.try_recv()
            {
                answers += 1;
                self.answered(answered);
                if !self.commit_together() {
                    return;
                }
            }
            let more_answers = answers == ANSWERS_A_PASS;
            if closed && self.slots.iter().all(Option::is_none) {
                return;
            }
            if !polling {
                polling = self.arm_wake();
            }
            // The pass that ends here served whatever the last wait brought.
            if let Some(from) = self.serving_from.take() {
                self.metrics.busy(ThreadKind::Ring, from.elapsed());
            }
            // The budget of reads tried on this thread is charged again from here.
            self.spent = Duration::ZERO;
            // A thread with no poll armed never blocks: an answer could wait for ever. Nor does
            // one that has completions or answers to serve.
            let want = usize::from(polling && self.reaped.is_empty() && !more_answers);
            if !self.enter(want) {
                return;
            }
            if !polling {
                // No poll armed and none waited for: let other threads run before the next try.
                std::thread::yield_now();
            }
            self.serving_from = Some(Instant::now());
            completions.clear();
            std::mem::swap(&mut completions, &mut self.reaped);
            self.ring.reap(&mut completions);
            self.large_reads_last(&mut completions);
            in_turns(&mut completions);
            for done in &completions {
                if done.user_data == WAKE {
                    self.wake.acknowledge();
                    polling = false;
                    continue;
                }
                self.complete(*done);
                if !self.commit_together() {
                    return;
                }
            }
        }
    }

    /// Hands the commits queued to the driver once there are [`COMMITS_TOGETHER`], or once
    /// [`COPIED_TOGETHER`] bytes were copied for them; answers false once the ring is broken.
    fn commit_together(&mut self) -> bool {
        (self.commits < COMMITS_TOGETHER && self.copied < COPIED_TOGETHER) || self.enter(0)
    }

    /// Enters the ring: submits what is queued and waits for at least `want` completions. An
    /// error that goes away is waited out here, as nothing of this thread's reaches the driver
    /// without its ring. Answers false once the ring is broken.
    fn enter(&mut self, want: usize) -> bool {
        self.commits = 0;
        self.copied = 0;
        if let Some(from) = self.committed_from.take() {
            self.metrics.commit_wait(from.elapsed());
        }
        let mut patience = Patience::new();
        while self.broken.is_none() {
            let Err(error) = self.ring.submit_and_wait(want) else {
                if self.ring.has_overflowed() {
                    self.metrics.ring_overflowed();
                }
                return true;
            };
            let Some(why) = goes_away(&error) else {
                self.broken = Some(format!("its ring failed: {error}"));
                break;
            };
            self.metrics.enter_retried(why);
            // The completions make room in the ring as they are taken.
            self.ring.reap(&mut self.reaped);
            if want > 0 && !self.reaped.is_empty() {
                return true;
            }
            match patience.next(Instant::now()) {
                Some(pause) => std::thread::sleep(pause),
                None => {
                    let secs = ENTER_GIVE_UP.as_secs();
                    self.broken = Some(format!("its ring took nothing for {secs} s: {error}"));
                }
            }
        }
        false
    }

    /// Hands the driver everything that is queued; answers false once the ring is broken.
    fn submit(&mut self) -> bool {
        while self.ring.queued() > 0 {
            if !self.enter(0) {
                return false;
            }
        }
        self.broken.is_none()
    }

    /// Arms the poll of the wake descriptor, submitting a full submission queue first so the
    /// poll always finds room; answers whether it is armed.
    fn arm_wake(&mut self) -> bool {
        if self.ring.room() == 0 && !self.submit() {
            return false;
        }
        self.ring.push_poll(self.wake.poll(), WAKE).is_ok()
    }

    /// Orders the batch of each queue so every small read is served before any large one: a
    /// guest's fault beside a prefault's large reads of the same device does not queue behind
    /// them. Queues keep their places: a guest's fault of an image, whose device reads ahead,
    /// is itself a large read.
    fn large_reads_last(&self, completions: &mut [IoCompletion]) {
        let large = |done: &IoCompletion| {
            if done.user_data == WAKE || done.result != UBLK_IO_RES_OK {
                return false;
            }
            let (index, tag) = split_token(done.user_data);
            self.slots
                .get(index as usize)
                .and_then(Option::as_ref)
                .filter(|slot| slot.state.tag(tag) == Some(TagState::Fetching))
                .and_then(|slot| slot.descriptors.get(tag))
                .is_some_and(|desc| {
                    let max = self
                        .slots
                        .get(index as usize)
                        .and_then(Option::as_ref)
                        .map_or(u32::MAX, |slot| slot.spec.shape.max_io_bytes);
                    is_large_read(&desc, max)
                })
        };
        if completions.iter().any(&large) {
            let queue = |done: &IoCompletion| match done.user_data {
                WAKE => u32::MAX,
                token => split_token(token).0,
            };
            crate::request::large_last(completions, queue, large);
        }
    }

    /// Fetches every tag of the queue. A queue that cannot be armed whole keeps its slot until
    /// the fetches that the driver has are aborted, by the stop of its device.
    fn arm(
        &mut self,
        spec: QueueSpec,
        descriptors: Box<dyn Descriptors>,
        place: Place,
    ) -> Result<QueueHandle> {
        let index = match self.slots.iter().position(Option::is_none) {
            Some(free) => free,
            None => {
                self.slots.push(None);
                self.slots.len() - 1
            }
        };
        let mut state = QueueState::new(spec.q_id, spec.shape.queue_depth);
        let tags = state.arm();
        let clear_admin = spec.clear_admin;
        let done = Done::default();
        let busy_since = Arc::new(AtomicU64::new(0));
        let handle = QueueHandle {
            done: Arc::clone(&done),
            busy_since: Arc::clone(&busy_since),
            epoch: self.epoch,
        };
        let device = Arc::clone(&spec.device);
        let q_id = spec.q_id;
        self.generations += 1;
        self.slots[index] = Some(Slot {
            spec,
            descriptors,
            state,
            generation: self.generations,
            done,
            busy_since,
            failure: None,
            _place: place,
        });
        let restore = if clear_admin { drop_admin() } else { None };
        let mut armed = Ok(());
        let mut tags = tags.into_iter();
        let mut unsent = None;
        for tag in tags.by_ref() {
            let cmd = UblkIoCommand {
                q_id,
                tag,
                result: 0,
                addr: 0,
            };
            let token = command_token(index as u32, tag);
            if let Err(e) = self.push(&device, UBLK_U_IO_FETCH_REQ, &cmd, token) {
                armed = Err(e);
                unsent = Some(tag);
                break;
            }
        }
        // The fetches reach the driver before the capability comes back.
        let submitted = self.submit();
        if let Some(sets) = restore {
            restore_admin(sets);
        }
        if !submitted {
            armed = Err(self.broken_error());
        } else if let (Err(error), Some(slot)) = (&armed, self.slots[index].as_mut()) {
            slot.failure = Some(error.raw_os_error().unwrap_or(errno::EIO));
            for tag in unsent.into_iter().chain(tags) {
                slot.state.never_fetched(tag);
            }
            self.end_if_done(index);
        }
        armed.context(IoSnafu {
            op: format!("arm queue {q_id}"),
        })?;
        Ok(handle)
    }

    fn push(
        &mut self,
        device: &Arc<OwnedFd>,
        op: u32,
        cmd: &UblkIoCommand,
        token: u64,
    ) -> std::io::Result<()> {
        if self.ring.room() == 0 && !self.submit() {
            return Err(self.broken_error());
        }
        self.ring.push_command(device, op, cmd, token)
    }

    fn broken_error(&self) -> io::Error {
        io::Error::other(self.broken.clone().unwrap_or_default())
    }

    fn complete(&mut self, done: IoCompletion) {
        let (index, tag) = split_token(done.user_data);
        let index = index as usize;
        let now = Instant::now();
        let Some(slot) = self.slots.get_mut(index).and_then(Option::as_mut) else {
            return;
        };
        match slot.state.complete(tag, done.result, now) {
            TagEvent::Request(tag) => {
                self.mark_busy(index);
                match self.start(index, tag) {
                    Started::Answered(result) => self.commit(index, tag, result),
                    Started::Pending => {}
                }
            }
            TagEvent::Aborted(_) => {}
            TagEvent::Failed { errno, .. } => {
                slot.failure.get_or_insert(errno);
                let q_id = slot.spec.q_id;
                slot.spec.health.fail(
                    DeviceFailure::Driver,
                    format!("the driver refused a tag of queue {q_id}: errno {errno}"),
                );
            }
        }
        self.end_if_done(index);
    }

    /// The queue's stall mark follows its oldest held request.
    fn mark_busy(&self, index: usize) {
        let Some(slot) = self.slots.get(index).and_then(Option::as_ref) else {
            return;
        };
        let since = slot.state.oldest_serving().map_or(0, |since| {
            since
                .saturating_duration_since(self.epoch)
                .as_nanos()
                .max(1) as u64
        });
        // Who judges the queue reads it once a second; most answers leave it as it is.
        if slot.busy_since.load(Ordering::Relaxed) != since {
            slot.busy_since.store(since, Ordering::Release);
        }
    }

    /// Starts serving tag `tag`'s request: answered on this pass, or handed off.
    fn start(&mut self, index: usize, tag: u16) -> Started {
        let Some(slot) = self.slots.get(index).and_then(Option::as_ref) else {
            return Started::Answered(-errno::EIO);
        };
        let Some(desc) = slot.descriptors.get(tag) else {
            return Started::Answered(-errno::EINVAL);
        };
        let size = slot.spec.size.load(Ordering::Acquire);
        let request = match map_request(tag, &desc, size, slot.spec.shape.max_io_bytes) {
            Ok(request) => request,
            Err(errno) => return Started::Answered(-errno),
        };
        if request.op != IoOp::Read {
            return Started::Answered(serve_inline(&slot.spec, &request, &mut self.buffer));
        }
        let Some(bound) = slot.spec.backend.current() else {
            return Started::Answered(-errno::EIO);
        };
        let length = request.length as usize;
        let at = user_copy_offset(slot.spec.q_id, tag);
        let mut tried_here = false;
        if self.spent < INLINE_BUDGET {
            let began = Instant::now();
            if self.buffer.len() < length {
                self.buffer.resize(length, 0);
            }
            let out = self.buffer.get_mut(..length).unwrap_or_default();
            let tried = catch_unwind(AssertUnwindSafe(|| {
                bound.backing().read_now(request.offset, out)
            }));
            // The budget counts every try; the ring step only the tries that answer.
            let on_ring = began.elapsed();
            self.spent += on_ring;
            match tried {
                Ok(Ok(true)) => {
                    self.metrics.read_step(ReadStep::Ring, on_ring);
                    let data = self.buffer.get(..length).unwrap_or_default();
                    // The read's counts are added before the commit that answers it.
                    self.metrics.read(ReadPath::Ring);
                    let commit = Instant::now();
                    let answer = if copy_out(&slot.spec.device, data, at) {
                        request.length as i32
                    } else {
                        -errno::EIO
                    };
                    self.metrics.read_step(ReadStep::Commit, commit.elapsed());
                    self.copied += length;
                    return Started::Answered(answer);
                }
                Ok(Ok(false)) => tried_here = true,
                Ok(Err(_)) => return Started::Answered(-errno::EIO),
                Err(_) => {
                    slot.spec.health.fail(DeviceFailure::Panic, PANICKED);
                    return Started::Answered(-errno::EIO);
                }
            }
        }
        let done = self.answer_channel(index, slot.generation, tag);
        let handed = catch_unwind(AssertUnwindSafe(|| {
            bound.backing().read_detached(request.offset, length, done)
        }));
        match handed {
            Ok(Handed::Started) => self.metrics.read(if tried_here {
                ReadPath::RingThenDetached
            } else {
                ReadPath::Detached
            }),
            Ok(Handed::NotStarted(done)) => {
                self.metrics.read(if tried_here {
                    ReadPath::RingThenPool
                } else {
                    ReadPath::Pool
                });
                // The pool reads it with `read_at`, where the backing counts it: the looks
                // its wrappers attached to the channel would count it a second time.
                self.pool.submit(PoolJob {
                    bound,
                    offset: request.offset,
                    length,
                    done: done.uninspected(),
                    queued: Instant::now(),
                });
            }
            // The channel was dropped in the panic: it answered the read EIO.
            Err(_) => slot.spec.health.fail(DeviceFailure::Panic, PANICKED),
        }
        Started::Pending
    }

    /// The channel a read handed off answers through: its answer is sent to this thread, whose
    /// wake descriptor is written.
    fn answer_channel(&self, index: usize, generation: u64, tag: u16) -> Detached {
        let tx = self.answer_tx.clone();
        let wake = Arc::clone(&self.wake);
        Detached::answering(move |buf, answer| {
            let sent = tx.send(Answered {
                index,
                generation,
                tag,
                buf,
                answer,
                at: Instant::now(),
            });
            if sent.is_ok() {
                wake.notify();
            }
        })
        .lending(SPARES.here())
    }

    /// A read handed off came back: its bytes go to the request by user copy, and it commits.
    fn answered(&mut self, answered: Answered) {
        let Answered {
            index,
            generation,
            tag,
            buf,
            answer,
            at,
        } = answered;
        self.metrics.read_step(ReadStep::Back, at.elapsed());
        let commit = Instant::now();
        let Some(slot) = self
            .slots
            .get(index)
            .and_then(Option::as_ref)
            .filter(|slot| slot.generation == generation)
        else {
            // The queue is gone, or its slot holds another queue now.
            SPARES.here().give_back(buf);
            return;
        };
        let result = match answer {
            Answer::Done { bytes } => {
                let data = buf.get(..bytes as usize).unwrap_or_default();
                if copy_out(
                    &slot.spec.device,
                    data,
                    user_copy_offset(slot.spec.q_id, tag),
                ) {
                    answer.result()
                } else {
                    -errno::EIO
                }
            }
            Answer::Panicked => {
                slot.spec.health.fail(DeviceFailure::Panic, PANICKED);
                answer.result()
            }
            Answer::Failed { .. } => answer.result(),
        };
        self.copied += buf.len();
        SPARES.here().give_back(buf);
        self.metrics.read_step(ReadStep::Commit, commit.elapsed());
        self.commit(index, tag, result);
        self.end_if_done(index);
    }

    /// Commits tag `tag`'s answer with its next fetch.
    fn commit(&mut self, index: usize, tag: u16, result: i32) {
        let now = Instant::now();
        let Some(slot) = self.slots.get_mut(index).and_then(Option::as_mut) else {
            return;
        };
        if !slot.state.answered(tag) {
            return;
        }
        let cmd = UblkIoCommand {
            q_id: slot.spec.q_id,
            tag,
            result,
            addr: 0,
        };
        let device = Arc::clone(&slot.spec.device);
        // The mark moves before the answer reaches the kernel.
        self.mark_busy(index);
        let token = command_token(index as u32, tag);
        let pushed = self.push(&device, UBLK_U_IO_COMMIT_AND_FETCH_REQ, &cmd, token);
        self.commits += 1;
        self.committed_from.get_or_insert(now);
        if self.broken.is_some() {
            // The device fails with the ring, and the driver takes the request back.
            return;
        }
        if let (Err(e), Some(slot)) = (pushed, self.slots.get_mut(index).and_then(Option::as_mut)) {
            // The kernel does not hold the tag: it ends here, and the queue fails.
            let errno = e.raw_os_error().unwrap_or(errno::EIO);
            slot.state.complete(tag, -errno, now);
            slot.failure = Some(errno);
            slot.spec.health.fail(
                DeviceFailure::Driver,
                format!("an answer cannot be handed to the driver: {e}"),
            );
        }
    }

    fn end_if_done(&mut self, index: usize) {
        let ended = self
            .slots
            .get(index)
            .and_then(Option::as_ref)
            .map(|slot| (slot.state.is_ended(), slot.failure));
        if let Some((true, failure)) = ended {
            let end = failure.map_or(QueueEnd::Stopped, |errno| QueueEnd::Failed { errno });
            self.finish(index, end);
        }
    }

    fn finish(&mut self, index: usize, how: QueueEnd) {
        let Some(slot) = self.slots.get_mut(index).and_then(Option::take) else {
            return;
        };
        if how == QueueEnd::Stopped && !slot.spec.health.is_stopping() {
            self.metrics.queue_ended_unasked();
            let q_id = slot.spec.q_id;
            slot.spec.health.fail(
                DeviceFailure::Unasked,
                format!("the driver ended queue {q_id}, and no stop asked it to"),
            );
        }
        self.pool.close_later(Box::new(move || end(slot, how)));
    }
}

/// Orders `completions` so that each queue has [`QUEUE_TURN`] of them served, in their order,
/// before any queue has its next ones.
fn in_turns(completions: &mut Vec<IoCompletion>) {
    if completions.len() <= QUEUE_TURN as usize {
        return;
    }
    let mut seen: Vec<u32> = Vec::new();
    let mut turns: Vec<(u32, IoCompletion)> = Vec::with_capacity(completions.len());
    for done in completions.drain(..) {
        if done.user_data == WAKE {
            turns.push((0, done));
            continue;
        }
        let queue = split_token(done.user_data).0 as usize;
        if seen.len() <= queue {
            seen.resize(queue + 1, 0);
        }
        let turn = seen.get_mut(queue).map_or(0, |seen| {
            *seen += 1;
            (*seen - 1) / QUEUE_TURN
        });
        turns.push((turn, done));
    }
    turns.sort_by_key(|(turn, _)| *turn);
    completions.extend(turns.into_iter().map(|(_, done)| done));
}

/// Drops the queue's slot (its mapping, its hold on the character device and its place), then
/// tells its joiner.
pub(crate) fn end(slot: Slot, how: QueueEnd) {
    let done = Arc::clone(&slot.done);
    drop(slot);
    let (ending, changed) = &*done;
    ending.lock().end = Some(how);
    changed.notify_all();
}

/// Serves a request that is not a read on the ring thread: moves a write's data in by user
/// copy, and answers the commit's result.
fn serve_inline(
    spec: &QueueSpec,
    request: &crate::request::IoRequest,
    buffer: &mut Vec<u8>,
) -> i32 {
    let length = request.length as usize;
    let at = user_copy_offset(spec.q_id, request.tag);
    if request.op == IoOp::Write {
        buffer.resize(length.max(buffer.len()), 0);
        let data = buffer.get_mut(..length).unwrap_or_default();
        if !copy_in(&spec.device, data, at) {
            return -errno::EIO;
        }
    }
    let answer = serve(&spec.backend, request, buffer);
    if answer == Answer::Panicked {
        spec.health.fail(DeviceFailure::Panic, PANICKED);
    }
    answer.result()
}

fn copy_in(device: &OwnedFd, mut data: &mut [u8], mut at: u64) -> bool {
    while !data.is_empty() {
        match rustix::io::pread(device, &mut *data, at) {
            Err(rustix::io::Errno::INTR) => {}
            Ok(0) | Err(_) => return false,
            Ok(n) => {
                data = &mut data[n..];
                at += n as u64;
            }
        }
    }
    true
}

fn copy_out(device: &OwnedFd, mut data: &[u8], mut at: u64) -> bool {
    while !data.is_empty() {
        match rustix::io::pwrite(device, data, at) {
            Err(rustix::io::Errno::INTR) => {}
            Ok(0) | Err(_) => return false,
            Ok(n) => {
                data = &data[n..];
                at += n as u64;
            }
        }
    }
    true
}

/// Clears `CAP_SYS_ADMIN` from this thread's effective set; answers the sets to restore, or
/// none where it was not set or could not be read.
#[cfg(target_os = "linux")]
fn drop_admin() -> Option<rustix::thread::CapabilitySets> {
    use rustix::thread::CapabilitySet;

    let sets = rustix::thread::capabilities(None).ok()?;
    if !sets.effective.contains(CapabilitySet::SYS_ADMIN) {
        return None;
    }
    let mut cleared = sets;
    cleared.effective.remove(CapabilitySet::SYS_ADMIN);
    rustix::thread::set_capabilities(None, cleared).ok()?;
    Some(sets)
}

#[cfg(target_os = "linux")]
fn restore_admin(sets: rustix::thread::CapabilitySets) {
    if let Err(error) = rustix::thread::set_capabilities(None, sets) {
        // The thread serves on: what it lacks is refused later, far from here.
        tracing::error!(%error, "a ring thread cannot take CAP_SYS_ADMIN back");
    }
}

/// No capability sets here: nothing to clear.
#[cfg(not(target_os = "linux"))]
fn drop_admin() -> Option<()> {
    None
}

#[cfg(not(target_os = "linux"))]
fn restore_admin(_sets: ()) {}

#[cfg(test)]
#[path = "worker.test.rs"]
pub(crate) mod tests;
