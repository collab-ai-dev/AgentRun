//! Kept threads: they run short jobs that need a thread of their own, because the job changes what
//! its thread is.
//!
//! A socket belongs to the network namespace of the thread that makes it. So a job that enters
//! another namespace runs neither on a thread of a runtime nor on one of its blocking pool: the
//! next task there would run in the wrong place. [`KeptThreads`] runs nothing but such jobs, and
//! each of them brings its thread where it needs it, whatever the last one did.
//!
//! - Jobs start in the order they came. One more thread starts where more jobs wait than threads
//!   are idle, up to a number that bounds the threads and not the jobs that wait.
//! - A thread that no job came to for a while ends, except a few that are kept.
//! - A job that panics ends alone. Its caller learns of it as of any job that did not run: what
//!   the job was to send its answer with is dropped.
//!
//! The crate knows nothing of what the jobs do.
//!
//! ```
//! use std::time::Duration;
//! use agentrun_kept_threads::{KeptThreads, Limits};
//!
//! let threads = KeptThreads::new("example", Limits {
//!     most: 4,
//!     kept: 0,
//!     idle_after: Duration::from_secs(10),
//! });
//! let (answer, answered) = std::sync::mpsc::sync_channel(1);
//! threads.push(move || answer.send(6 * 7).unwrap()).unwrap();
//! assert_eq!(answered.recv(), Ok(42));
//! ```

#![forbid(unsafe_code)]

use std::collections::VecDeque;
use std::fmt;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::{Condvar, Mutex, MutexGuard};

type Job = Box<dyn FnOnce() + Send>;

/// How many threads run, and for how long one waits for a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The most threads at once.
    pub most: usize,
    /// The threads that stay, once they have run, however long no job comes.
    pub kept: usize,
    /// How long any other thread waits for a job before it ends.
    pub idle_after: Duration,
}

/// What the threads are at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Census {
    /// The threads there are.
    pub threads: usize,
    /// Those that wait for a job.
    pub idle: usize,
    /// The jobs that wait for a thread.
    pub waiting: usize,
}

#[derive(Default)]
struct Pool {
    jobs: VecDeque<Job>,
    threads: usize,
    idle: usize,
}

struct Shared {
    limits: Limits,
    pool: Mutex<Pool>,
    came: Condvar,
}

/// Threads that run jobs of their own kind alone.
pub struct KeptThreads {
    name: &'static str,
    shared: Arc<Shared>,
}

impl fmt::Debug for KeptThreads {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeptThreads")
            .field("name", &self.name)
            .field("census", &self.census())
            .finish()
    }
}

impl KeptThreads {
    /// Threads called `name`; none starts before a job comes.
    pub fn new(name: &'static str, limits: Limits) -> Self {
        KeptThreads {
            name,
            shared: Arc::new(Shared {
                limits,
                pool: Mutex::new(Pool::default()),
                came: Condvar::new(),
            }),
        }
    }

    /// What the threads are at.
    pub fn census(&self) -> Census {
        let pool = self.shared.pool.lock();
        Census {
            threads: pool.threads,
            idle: pool.idle,
            waiting: pool.jobs.len(),
        }
    }

    /// Hands `job` to a thread; it waits for one where all are at work. An error where there is
    /// no thread and none can be started: the job is dropped.
    pub fn push(&self, job: impl FnOnce() + Send + 'static) -> io::Result<()> {
        let mut pool = self.shared.pool.lock();
        if pool.jobs.len() >= pool.idle && pool.threads < self.shared.limits.most {
            let shared = Arc::clone(&self.shared);
            let thread = std::thread::Builder::new().name(self.name.to_owned());
            // It takes the lock first, and so finds the job.
            match thread.spawn(move || shared.work()) {
                Ok(_) => pool.threads += 1,
                Err(error) if pool.threads == 0 => return Err(error),
                // Those that run come to the job.
                Err(_) => {}
            }
        }
        pool.jobs.push_back(Box::new(job));
        self.shared.came.notify_one();
        Ok(())
    }
}

impl Shared {
    fn work(&self) {
        let mut pool = self.pool.lock();
        loop {
            if let Some(job) = pool.jobs.pop_front() {
                MutexGuard::unlocked(&mut pool, || {
                    let _ = catch_unwind(AssertUnwindSafe(job));
                });
                continue;
            }
            pool.idle += 1;
            let waited = self.came.wait_for(&mut pool, self.limits.idle_after);
            pool.idle -= 1;
            if waited.timed_out() && pool.jobs.is_empty() && pool.threads > self.limits.kept {
                pool.threads -= 1;
                return;
            }
        }
    }
}

#[cfg(test)]
#[path = "lib.test.rs"]
mod tests;
