//! A memory device's prefault: reads of its block device that fill its page cache ahead of the
//! guests' faults, following the fetch read by read, bounded so the guests' faults always find
//! half the device's tags free.

use std::collections::VecDeque;
use std::fs::File;
use std::io;
use std::ops::Range;
use std::os::unix::fs::FileExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentrun_artifact_format::PAGE_SIZE;
use parking_lot::{Condvar, Mutex};

use crate::source::PackedRanges;

/// One prefault read: 1 MiB, buffered, into a buffer it discards.
pub const PREFAULT_READ: u64 = 1 << 20;
/// Reads in flight for the whole node (`remote.prefault_threads_node`).
pub const NODE_PREFAULT_READS: u32 = 32;

/// The reads one device's prefault keeps in flight:
/// `min(prefault_threads, max(1, queues × depth / 2 / ceil(1 MiB / largest transfer)))`, so the
/// guests' faults always find half the tags free (8 at the defaults).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrefaultLimit {
    pub per_device: u32,
    pub per_node: u32,
}

impl PrefaultLimit {
    /// The limit of a device of `queues` queues of `depth` tags and `max_io_bytes` transfers.
    pub fn new(
        prefault_threads: u32,
        queues: u32,
        depth: u32,
        max_io_bytes: u32,
        per_node: u32,
    ) -> Self {
        let per_read = PREFAULT_READ.div_ceil(u64::from(max_io_bytes.max(1)));
        let half_tags = u64::from(queues) * u64::from(depth) / 2;
        let tags = (half_tags / per_read).max(1);
        PrefaultLimit {
            per_device: u32::try_from(tags)
                .unwrap_or(u32::MAX)
                .min(prefault_threads.max(1)),
            per_node: per_node.max(1),
        }
    }
}

/// The device byte ranges a plan's image pages make, in plan order: each page mapped to the
/// device (a part's through its packed ranges), adjacent pages joined, then cut into 1 MiB
/// reads. A page the device does not hold is skipped.
pub fn prefault_reads(plan: &[Range<u64>], packed: Option<&PackedRanges>) -> Vec<Range<u64>> {
    let mut pages: Vec<Range<u64>> = Vec::new();
    let mut push = |page: u64| match pages.last_mut() {
        Some(last) if last.end == page => last.end += 1,
        _ => pages.push(page..page + 1),
    };
    for run in plan {
        for page in run.clone() {
            match packed {
                Some(packed) => {
                    if let Some(device_page) = packed.device_page(page) {
                        push(device_page);
                    }
                }
                None => push(page),
            }
        }
    }
    let mut reads = Vec::new();
    for run in pages {
        let (mut at, end) = (run.start * PAGE_SIZE, run.end * PAGE_SIZE);
        while at < end {
            let next = (at + PREFAULT_READ).min(end);
            reads.push(at..next);
            at = next;
        }
    }
    reads
}

/// A waiter in a [`FairPermits`] line: granted its permit by the holder that let one go.
#[derive(Debug)]
struct Waiter {
    granted: std::sync::atomic::AtomicBool,
    thread: std::thread::Thread,
}

#[derive(Debug, Default)]
struct Queue {
    in_use: u32,
    waiting: VecDeque<Arc<Waiter>>,
}

/// A bound of reads in flight whose waiters are served in arrival order: a permit let go
/// passes to the first waiter and wakes that waiter alone, so a hand-off costs the same however
/// many wait.
#[derive(Debug)]
pub struct FairPermits {
    limit: u32,
    queue: Mutex<Queue>,
}

impl FairPermits {
    /// `limit` reads at once.
    pub fn new(limit: u32) -> Arc<Self> {
        Arc::new(FairPermits {
            limit: limit.max(1),
            queue: Mutex::new(Queue::default()),
        })
    }

    /// Waits for a permit in arrival order.
    pub fn acquire(self: &Arc<Self>) -> Permit {
        let waiter = {
            let mut q = self.queue.lock();
            if q.waiting.is_empty() && q.in_use < self.limit {
                q.in_use += 1;
                return Permit {
                    permits: Arc::clone(self),
                };
            }
            let waiter = Arc::new(Waiter {
                granted: std::sync::atomic::AtomicBool::new(false),
                thread: std::thread::current(),
            });
            q.waiting.push_back(Arc::clone(&waiter));
            waiter
        };
        while !waiter.granted.load(std::sync::atomic::Ordering::Acquire) {
            std::thread::park();
        }
        Permit {
            permits: Arc::clone(self),
        }
    }

    /// The permits held.
    pub fn in_use(&self) -> u32 {
        self.queue.lock().in_use
    }

    /// The waiters in line.
    pub fn waiting(&self) -> usize {
        self.queue.lock().waiting.len()
    }

    /// Lets a permit go: to the first waiter, woken alone, else back to the bound.
    fn release(&self) {
        let next = {
            let mut q = self.queue.lock();
            let next = q.waiting.pop_front();
            if next.is_none() {
                q.in_use = q.in_use.saturating_sub(1);
            }
            next
        };
        if let Some(waiter) = next {
            waiter
                .granted
                .store(true, std::sync::atomic::Ordering::Release);
            waiter.thread.unpark();
        }
    }
}

/// A held permit.
#[derive(Debug)]
pub struct Permit {
    permits: Arc<FairPermits>,
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.permits.release();
    }
}

/// An open block device that a prefault reads.
pub trait PrefaultDevice: Send + Sync {
    /// Fills `buf` from `offset`.
    fn read_range(&self, buf: &mut [u8], offset: u64) -> io::Result<()>;
}

impl PrefaultDevice for File {
    fn read_range(&self, buf: &mut [u8], offset: u64) -> io::Result<()> {
        self.read_exact_at(buf, offset)
    }
}

/// Ends a device's prefault from outside: no read of it is started any more. The device's owner
/// has it, and says so before it stops the device.
#[derive(Clone, Debug, Default)]
pub struct PrefaultStop(Arc<StopState>);

#[derive(Debug, Default)]
struct StopState {
    stopped: AtomicBool,
    /// What the prefault waits for besides its own reads.
    landed: Mutex<Option<Arc<crate::fetch::Landed>>>,
}

impl PrefaultStop {
    /// The stop of a prefault that waits for the reads of `landed`.
    pub fn new(landed: Option<Arc<crate::fetch::Landed>>) -> Self {
        PrefaultStop(Arc::new(StopState {
            stopped: AtomicBool::new(false),
            landed: Mutex::new(landed),
        }))
    }

    /// Ends the prefault: the reads in flight end, and no other one starts.
    pub fn stop(&self) {
        self.0.stopped.store(true, Ordering::Release);
        if let Some(landed) = self.0.landed.lock().take() {
            landed.end();
        }
    }

    /// Whether it was ended.
    pub fn stopped(&self) -> bool {
        self.0.stopped.load(Ordering::Acquire)
    }
}

thread_local! {
    static BUFFER: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Reads `range` of `device` into `buffer`, grown to a prefault read where it is shorter.
fn read_into(
    device: &dyn PrefaultDevice,
    range: Range<u64>,
    buffer: &mut Vec<u8>,
) -> io::Result<()> {
    let length = usize::try_from(range.end.saturating_sub(range.start)).unwrap_or(usize::MAX);
    if buffer.len() < length {
        buffer.resize(length.max(PREFAULT_READ as usize), 0);
    }
    let out = buffer.get_mut(..length).unwrap_or_default();
    device.read_range(out, range.start)
}

/// One prefault read of `range` of the device `device` is open on: buffered, into this
/// thread's 1 MiB buffer, under a device permit then a node permit. A prefault is only an
/// optimisation: the caller logs a failure and goes on.
pub fn prefault_read(
    device: &File,
    range: Range<u64>,
    node: &Arc<FairPermits>,
    per_device: &Arc<FairPermits>,
) -> io::Result<()> {
    let _device = per_device.acquire();
    let _node = node.acquire();
    BUFFER.with(|buffer| read_into(device, range, &mut buffer.borrow_mut()))
}

/// How long a pool thread with no read to make waits before it ends.
pub const POOL_IDLE: Duration = Duration::from_secs(2);

type Done = Box<dyn FnOnce(io::Result<()>) + Send>;

struct PoolJob {
    device: Arc<dyn PrefaultDevice>,
    range: Range<u64>,
    /// Ends the read before it is made.
    stop: PrefaultStop,
    done: Done,
}

impl PoolJob {
    /// Makes the read with `buffer` and answers it. The device's open goes before the answer: who
    /// waits for the last read may close the device.
    fn run(self, buffer: &mut Vec<u8>) {
        let read = if self.stop.stopped() {
            Err(io::ErrorKind::Interrupted.into())
        } else {
            read_into(self.device.as_ref(), self.range, buffer)
        };
        drop(self.device);
        (self.done)(read);
    }
}

#[derive(Default)]
struct PoolState {
    jobs: VecDeque<PoolJob>,
    threads: u32,
    idle: u32,
    spawned: u64,
}

/// The node's prefault reads: every device's reads run on at most `bound` threads, each with
/// one buffer, started as reads wait and ended after `idle` with none; reads are made in the
/// order handed in.
pub struct PrefaultPool {
    bound: u32,
    idle: Duration,
    state: Mutex<PoolState>,
    ready: Condvar,
}

impl std::fmt::Debug for PrefaultPool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PrefaultPool")
            .field("bound", &self.bound)
            .field("threads", &self.threads())
            .finish_non_exhaustive()
    }
}

impl PrefaultPool {
    /// A pool of at most `bound` threads, each ended after `idle` with no read.
    pub fn new(bound: u32, idle: Duration) -> Arc<Self> {
        Arc::new(PrefaultPool {
            bound: bound.max(1),
            idle,
            state: Mutex::new(PoolState::default()),
            ready: Condvar::new(),
        })
    }

    /// Hands in a read of `range` of `device`; `done` gets its result on the thread that made
    /// it. A read that `stop` ends before it is made fails. A thread starts for every read queued past the idle threads, up to the bound; where
    /// no thread runs and none can start, the read runs on the caller's thread.
    pub fn submit(
        self: &Arc<Self>,
        device: Arc<dyn PrefaultDevice>,
        range: Range<u64>,
        stop: &PrefaultStop,
        done: impl FnOnce(io::Result<()>) + Send + 'static,
    ) {
        let mut state = self.state.lock();
        state.jobs.push_back(PoolJob {
            device,
            range,
            stop: stop.clone(),
            done: Box::new(done),
        });
        if state.idle > 0 {
            self.ready.notify_one();
        }
        // An idle thread woken counts as idle until it runs again: a read queued past the idle
        // threads gets a thread of its own rather than waiting behind one.
        let queued = u32::try_from(state.jobs.len()).unwrap_or(u32::MAX);
        if queued <= state.idle || state.threads >= self.bound {
            return;
        }
        state.threads += 1;
        state.spawned += 1;
        let name = format!("prefault-read-{}", state.spawned);
        drop(state);
        let pool = Arc::clone(self);
        if std::thread::Builder::new()
            .name(name)
            .spawn(move || pool.serve())
            .is_ok()
        {
            return;
        }
        let mut state = self.state.lock();
        state.threads -= 1;
        if state.threads > 0 {
            return;
        }
        // No thread runs what is queued and none could start: this one does.
        let jobs: Vec<PoolJob> = state.jobs.drain(..).collect();
        drop(state);
        let mut buffer = Vec::new();
        for job in jobs {
            job.run(&mut buffer);
        }
    }

    /// The threads the pool runs now.
    pub fn threads(&self) -> u32 {
        self.state.lock().threads
    }

    fn serve(self: Arc<Self>) {
        let mut buffer = Vec::new();
        let mut state = self.state.lock();
        loop {
            if let Some(job) = state.jobs.pop_front() {
                drop(state);
                job.run(&mut buffer);
                state = self.state.lock();
                continue;
            }
            state.idle += 1;
            let timed_out = self.ready.wait_for(&mut state, self.idle).timed_out();
            state.idle -= 1;
            if timed_out && state.jobs.is_empty() {
                state.threads -= 1;
                return;
            }
        }
    }
}

/// What a device's prefault did.
#[derive(Debug, Default)]
pub struct Prefaulted {
    /// The reads that completed.
    pub reads: usize,
    /// Their bytes.
    pub bytes: u64,
    /// The failure that ended it, where one did.
    pub failed: Option<io::Error>,
    /// Whether its device's owner ended it.
    pub stopped: bool,
}

#[derive(Default)]
struct Progress {
    done: Prefaulted,
    in_flight: usize,
}

/// Reads `reads` of `device` on the node's `pool`, at most `per_device` at once (the device's
/// permit taken before a place in the pool), each once its bytes have landed: in the order
/// they land, and the rest in plan order once the fetch ends (in plan order where no fetch
/// runs). The first read that fails ends it, and so does `stop`; it answers once no read of it is
/// in flight. Blocking: the calling thread coordinates.
pub fn prefault_device(
    device: &Arc<dyn PrefaultDevice>,
    reads: &[Range<u64>],
    per_device: u32,
    pool: &Arc<PrefaultPool>,
    landed: Option<&crate::fetch::Landed>,
    stop: &PrefaultStop,
) -> Prefaulted {
    let permits = FairPermits::new(per_device);
    let progress = Arc::new((Mutex::new(Progress::default()), Condvar::new()));
    let mut next = 0usize;
    loop {
        if stop.stopped() || progress.0.lock().done.failed.is_some() {
            break;
        }
        let index = match landed {
            Some(landed) => landed.take_next(),
            None => (next < reads.len()).then(|| {
                next += 1;
                next - 1
            }),
        };
        let Some(range) = index.and_then(|index| reads.get(index)) else {
            break;
        };
        let permit = permits.acquire();
        {
            let mut state = progress.0.lock();
            if stop.stopped() || state.done.failed.is_some() {
                break;
            }
            state.in_flight += 1;
        }
        let shared = Arc::clone(&progress);
        let bytes = range.end - range.start;
        let ended = stop.clone();
        pool.submit(Arc::clone(device), range.clone(), stop, move |read| {
            let mut state = shared.0.lock();
            match read {
                Ok(()) => {
                    state.done.reads += 1;
                    state.done.bytes += bytes;
                }
                // The device stops with the prefault: what its reads end with says nothing.
                Err(_) if ended.stopped() => {}
                Err(error) => {
                    state.done.failed.get_or_insert(error);
                }
            }
            state.in_flight -= 1;
            drop(state);
            drop(permit);
            shared.1.notify_all();
        });
    }
    let mut state = progress.0.lock();
    while state.in_flight > 0 {
        progress.1.wait(&mut state);
    }
    state.done.stopped = stop.stopped();
    std::mem::take(&mut state.done)
}

#[cfg(test)]
#[path = "prefault.test.rs"]
mod tests;
