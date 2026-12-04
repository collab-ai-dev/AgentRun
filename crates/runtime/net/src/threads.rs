//! The kept threads that work in the hub: each enters the hub once, runs jobs, and returns
//! nothing to the process's namespace. Up to [`MAX_HUB_THREADS`]; past [`KEPT_HUB_THREADS`], a
//! thread ends after [`HUB_THREAD_IDLE`] idle. How a thread enters is the pool's one seam: the
//! hub's namespace on Linux, anything in tests.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};

use crate::error::{ChannelSnafu, Result};
use crate::sys::{HUB_THREAD_IDLE, KEPT_HUB_THREADS, MAX_HUB_THREADS};

type Job = Box<dyn FnOnce() + Send>;

/// What a new thread runs before its first job; a failure ends it and fails the jobs waiting.
pub type Entry = Arc<dyn Fn() -> Result<()> + Send + Sync>;

#[derive(Default)]
struct Pool {
    jobs: VecDeque<Job>,
    threads: usize,
    idle: usize,
}

/// The kept threads of the hub.
pub struct HubThreads {
    entry: Entry,
    idle_after: Duration,
    pool: Arc<(Mutex<Pool>, Condvar)>,
}

impl std::fmt::Debug for HubThreads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let pool = self.pool.0.lock();
        f.debug_struct("HubThreads")
            .field("threads", &pool.threads)
            .field("idle", &pool.idle)
            .finish()
    }
}

impl HubThreads {
    /// Threads that each run `entry` once before their first job.
    pub fn with_entry(entry: Entry) -> Self {
        HubThreads {
            entry,
            idle_after: HUB_THREAD_IDLE,
            pool: Arc::new((Mutex::new(Pool::default()), Condvar::new())),
        }
    }

    /// Runs `job` on a thread of the pool and waits for its answer.
    pub fn run<T: Send + 'static>(&self, job: impl FnOnce() -> T + Send + 'static) -> Result<T> {
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        let job: Job = Box::new(move || {
            let _ = sender.send(job());
        });
        {
            let (lock, wake) = &*self.pool;
            let mut pool = lock.lock();
            pool.jobs.push_back(job);
            if pool.idle == 0 && pool.threads < MAX_HUB_THREADS {
                pool.threads += 1;
                self.spawn();
            } else {
                wake.notify_one();
            }
        }
        receiver.recv().map_err(|_| {
            ChannelSnafu {
                reason: "a hub thread ended before its answer",
            }
            .build()
        })
    }

    fn spawn(&self) {
        let entry = Arc::clone(&self.entry);
        let pool = Arc::clone(&self.pool);
        let idle_after = self.idle_after;
        std::thread::spawn(move || {
            let (lock, wake) = &*pool;
            if entry().is_err() {
                let mut pool = lock.lock();
                pool.threads -= 1;
                // The jobs this thread would have run fail when their senders drop.
                pool.jobs.clear();
                return;
            }
            let mut pool = lock.lock();
            loop {
                if let Some(job) = pool.jobs.pop_front() {
                    drop(pool);
                    job();
                    pool = lock.lock();
                    continue;
                }
                pool.idle += 1;
                let started = Instant::now();
                let timed_out = wake.wait_for(&mut pool, idle_after).timed_out();
                pool.idle -= 1;
                if timed_out
                    && pool.jobs.is_empty()
                    && pool.threads > KEPT_HUB_THREADS
                    && started.elapsed() >= idle_after
                {
                    pool.threads -= 1;
                    return;
                }
            }
        });
    }
}

#[cfg(test)]
#[path = "threads.test.rs"]
mod tests;
