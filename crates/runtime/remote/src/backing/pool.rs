//! The block-file pool: the threads backings open, close and are taken back on, outside every
//! runtime (an open reads its chain through a broker, which blocks such a thread on the serving
//! runtime, and a device's start and stop wait for the kernel).
//!
//! - **Places.** An open takes one of the table's [`BLOCK_FILE_PLACES`] before it is handed a
//!   thread, and gives it back on that thread as its work ends — never when its answer's task
//!   is next scheduled on a runtime the burst's fetches keep busy.
//! - **Threads** are made as jobs need them and kept between jobs; one idle for
//!   [`IDLE_END`] ends. A thread counts itself idle before its job's place goes back, so the
//!   open that takes the place finds it and makes no thread: the threads standing stay within
//!   the places. A thread is made with its job as its first: one that cannot be made drops the
//!   job, which nothing runs later.
//! - **A founding trades its place**: an open that founds a shared device gives its block-file
//!   place back for one of [`FOUNDING_PLACES`] where one is free, so the opens behind it do not
//!   wait out its chain's open and its device's start. One that finds none free keeps its place.
//!   The thread of a job that traded its place ends with the job.

use std::collections::VecDeque;
use std::fmt;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::{Condvar, Mutex};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// How long a block-file thread waits idle for a job before it ends.
pub const IDLE_END: Duration = Duration::from_secs(10);

/// The places of opens, closes and takeovers at once: as many as the record jobs, since each
/// open and close writes its records on its thread.
pub const BLOCK_FILE_PLACES: usize = 32;

/// The places of foundings that gave their block-file place back.
pub const FOUNDING_PLACES: usize = 128;

/// A job of the pool: it answers the place it held as its work ended, which the pool gives back
/// at once on the same thread.
pub type Job = Box<dyn FnOnce() -> OpenPlace + Send>;

/// Makes a thread named `name` running `body`, or fails, `body` then dropped unrun.
type Spawner = fn(String, Box<dyn FnOnce() + Send>) -> io::Result<()>;

/// The threads of the pool: named, and left to end on their own.
fn spawn_named(name: String, body: Box<dyn FnOnce() + Send>) -> io::Result<()> {
    std::thread::Builder::new()
        .name(name)
        .spawn(body)
        .map(|_| ())
}

#[derive(Debug, Default)]
enum Held {
    /// A place of the block-file pool, held until it is dropped.
    BlockFile { _place: OwnedSemaphorePermit },
    /// A founding's place, for which it gave its block-file place back.
    Founding { _place: OwnedSemaphorePermit },
    /// None: given back, or never taken.
    #[default]
    None,
}

/// The place an open, a close or a takeover holds while it works. Cheap to clone: every clone
/// names the one place, so a founding deep in an open can trade it.
#[derive(Clone, Default)]
pub struct OpenPlace {
    held: Arc<Mutex<Held>>,
    foundings: Option<Arc<Semaphore>>,
}

impl fmt::Debug for OpenPlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let held = match &*self.held.lock() {
            Held::BlockFile { .. } => "block-file",
            Held::Founding { .. } => "founding",
            Held::None => "none",
        };
        f.debug_struct("OpenPlace").field("held", &held).finish()
    }
}

impl OpenPlace {
    /// A block-file place, which a founding may trade for one of `foundings`.
    pub fn block_file(permit: OwnedSemaphorePermit, foundings: Arc<Semaphore>) -> Self {
        OpenPlace {
            held: Arc::new(Mutex::new(Held::BlockFile { _place: permit })),
            foundings: Some(foundings),
        }
    }

    /// No place: what an open outside the table (a test's, a tool's) holds.
    pub fn none() -> Self {
        OpenPlace::default()
    }

    /// Gives the block-file place back for a founding's place, where one is free; answers
    /// whether it traded. A place already traded, or given back, trades nothing.
    pub fn trade(&self) -> bool {
        let Some(foundings) = &self.foundings else {
            return false;
        };
        let mut held = self.held.lock();
        if !matches!(*held, Held::BlockFile { .. }) {
            return false;
        }
        match Arc::clone(foundings).try_acquire_owned() {
            Ok(founding) => {
                // The block-file place goes back as the founding's is taken.
                *held = Held::Founding { _place: founding };
                true
            }
            Err(_) => false,
        }
    }

    /// Whether the place was traded for a founding's.
    pub fn traded(&self) -> bool {
        matches!(*self.held.lock(), Held::Founding { .. })
    }

    /// Gives the place back, whichever it is.
    pub fn give_back(&self) {
        *self.held.lock() = Held::None;
    }
}

struct Queue {
    jobs: VecDeque<Job>,
    threads: usize,
    idle: usize,
    spawned: u64,
}

/// A pool of block-file threads, made as jobs need them and ended after [`IDLE_END`] idle.
pub struct BlockFilePool {
    name: &'static str,
    idle_end: Duration,
    queue: Mutex<Queue>,
    ready: Condvar,
    spawn: Spawner,
}

impl fmt::Debug for BlockFilePool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let queue = self.queue.lock();
        f.debug_struct("BlockFilePool")
            .field("name", &self.name)
            .field("threads", &queue.threads)
            .field("idle", &queue.idle)
            .finish()
    }
}

impl BlockFilePool {
    /// A pool whose threads are named `name` and end after `idle_end` without a job.
    pub fn new(name: &'static str, idle_end: Duration) -> Arc<Self> {
        Self::with_spawner(name, idle_end, spawn_named)
    }

    /// As [`BlockFilePool::new`], its threads made by `spawn`.
    fn with_spawner(name: &'static str, idle_end: Duration, spawn: Spawner) -> Arc<Self> {
        Arc::new(BlockFilePool {
            name,
            idle_end,
            queue: Mutex::new(Queue {
                jobs: VecDeque::new(),
                threads: 0,
                idle: 0,
                spawned: 0,
            }),
            ready: Condvar::new(),
            spawn,
        })
    }

    /// Runs `job` on a thread of the pool: an idle one no queued job has claimed where one
    /// waits, else a new one made with `job` as its first. Where that thread cannot be made the
    /// job is dropped unrun and the error answered: nothing runs it later.
    pub fn run(self: &Arc<Self>, job: Job) -> io::Result<()> {
        let mut queue = self.queue.lock();
        if queue.idle > queue.jobs.len() {
            queue.jobs.push_back(job);
            drop(queue);
            self.ready.notify_one();
            return Ok(());
        }
        queue.threads += 1;
        queue.spawned += 1;
        let spawned = queue.spawned;
        drop(queue);
        let pool = Arc::clone(self);
        let made = (self.spawn)(
            format!("{}-{spawned}", self.name),
            Box::new(move || pool.serve(job)),
        );
        if made.is_err() {
            self.queue.lock().threads -= 1;
        }
        made
    }

    /// The threads the pool keeps now.
    pub fn threads(&self) -> usize {
        self.queue.lock().threads
    }

    /// The threads waiting for a job now.
    pub fn idle(&self) -> usize {
        self.queue.lock().idle
    }

    /// A thread's life: `first`, then each job it takes, until it waits [`IDLE_END`] idle or
    /// its job traded its place.
    fn serve(&self, first: Job) {
        let mut job = first;
        loop {
            // The place goes back on this thread as the work ends.
            let place = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)) {
                Ok(place) => Some(place),
                Err(_) => {
                    tracing::warn!(pool = self.name, "a block-file job panicked");
                    None
                }
            };
            if let Some(place) = place.as_ref().filter(|place| place.traded()) {
                // A founding's place: the thread ends with its job, so the threads standing
                // stay within the block-file places.
                place.give_back();
                self.queue.lock().threads -= 1;
                return;
            }
            // Idle before the place goes back: the open that takes it finds this thread.
            self.queue.lock().idle += 1;
            if let Some(place) = place {
                place.give_back();
            }
            match self.next() {
                Some(next) => job = next,
                None => return,
            }
        }
    }

    /// The next job of a thread counted idle; none once it waited `idle_end` with no job, the
    /// thread then counted gone.
    fn next(&self) -> Option<Job> {
        let mut queue = self.queue.lock();
        loop {
            if let Some(job) = queue.jobs.pop_front() {
                queue.idle -= 1;
                return Some(job);
            }
            let waited = self.ready.wait_for(&mut queue, self.idle_end);
            if waited.timed_out() && queue.jobs.is_empty() {
                queue.idle -= 1;
                queue.threads -= 1;
                return None;
            }
        }
    }
}

#[cfg(test)]
#[path = "pool.test.rs"]
mod tests;
