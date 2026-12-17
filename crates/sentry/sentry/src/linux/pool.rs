//! The worker pool: up to 32 waiting sentry threads, each with a 512 KiB stack, each waiting at
//! most 2 s for a new tenant thread. A thread whose job ended binds the spare space, so an idle
//! thread pins no ended process's memory. Reuse stops for the sentry's life when a tenant changes
//! a setting a reused thread would carry.
//!
//! A job goes to the idle thread that last waited on the giver's CPU, else to the one that waited
//! last: a tenant's space is then loaded on fewer CPUs, and each flush of its page tables
//! interrupts fewer of them.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};

use agentrun_sentry_kernel::platform::{Errno, SysResult};
use parking_lot::{Condvar, Mutex};

use super::space::{Shared, forget_thread, release_thread};

/// Idle threads at most.
pub const IDLE: usize = 32;
/// An idle thread's wait.
pub const WAIT: Duration = Duration::from_secs(2);

type Job = Box<dyn FnOnce(bool) + Send>;

/// The CPU of an idle thread that recorded none.
const NO_CPU: u32 = u32::MAX;

struct Idle {
    slot: Mutex<Option<Job>>,
    ready: Condvar,
    /// The CPU the thread was on when it joined the idle list.
    cpu: AtomicU32,
}

impl Default for Idle {
    fn default() -> Idle {
        Idle {
            slot: Mutex::new(None),
            ready: Condvar::new(),
            cpu: AtomicU32::new(NO_CPU),
        }
    }
}

/// Takes the idle thread a job goes to: the last whose recorded CPU is the giver's, else the
/// last of all.
fn pick(list: &mut Vec<Arc<Idle>>, here: Option<u32>) -> Option<Arc<Idle>> {
    let mine = here.and_then(|cpu| {
        list.iter()
            .rposition(|i| i.cpu.load(Ordering::Relaxed) == cpu)
    });
    match mine {
        Some(i) => Some(list.remove(i)),
        None => list.pop(),
    }
}

/// The pool.
pub struct Pool {
    shared: Arc<Shared>,
    idle: Arc<Mutex<Vec<Arc<Idle>>>>,
    reuse: Arc<AtomicBool>,
    /// The reader of the calling thread's CPU.
    cpu: fn() -> Option<u32>,
}

impl std::fmt::Debug for Pool {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pool")
            .field("idle", &self.idle.lock().len())
            .finish()
    }
}

impl Pool {
    pub fn new(shared: Arc<Shared>) -> Pool {
        Pool::with_cpu(shared, super::cpu::current_cpu)
    }

    /// A pool that reads the calling thread's CPU with `cpu`.
    pub fn with_cpu(shared: Arc<Shared>, cpu: fn() -> Option<u32>) -> Pool {
        Pool {
            shared,
            idle: Arc::new(Mutex::new(Vec::new())),
            reuse: Arc::new(AtomicBool::new(true)),
            cpu,
        }
    }

    /// Stops reuse for the sentry's life.
    pub fn stop_reuse(&self) {
        self.reuse.store(false, Ordering::Relaxed);
    }

    /// Gives a job to the latest idle thread, or to a new one.
    pub fn give(&self, job: Job, reuse: bool) -> SysResult<()> {
        if !reuse {
            self.stop_reuse();
        }
        // Once reuse stopped, every job takes a new thread.
        let taken = if self.reuse.load(Ordering::Relaxed) {
            let here = (self.cpu)();
            pick(&mut self.idle.lock(), here)
        } else {
            None
        };
        if let Some(idle) = taken {
            *idle.slot.lock() = Some(job);
            idle.ready.notify_one();
            return Ok(());
        }
        let shared = Arc::clone(&self.shared);
        let list = Arc::clone(&self.idle);
        let reuse = Arc::clone(&self.reuse);
        let cpu = self.cpu;
        crate::spawn::spawn(super::host::THREAD_STACK, move || {
            worker(job, &shared, &list, &reuse, cpu);
        })
        .map(drop)
        .map_err(|_| Errno::EAGAIN)
    }
}

fn worker(
    first: Job,
    shared: &Shared,
    list: &Mutex<Vec<Arc<Idle>>>,
    reuse: &AtomicBool,
    cpu: fn() -> Option<u32>,
) {
    super::host::take_usage_base();
    first(true);
    let me = Arc::new(Idle::default());
    loop {
        if !reuse.load(Ordering::Relaxed) {
            break;
        }
        if let Err(e) = release_thread(shared) {
            std::panic::panic_any(format!("the spare space could not be bound: {e}"));
        }
        me.cpu.store(cpu().unwrap_or(NO_CPU), Ordering::Relaxed);
        {
            let mut l = list.lock();
            if l.len() >= IDLE || !reuse.load(Ordering::Relaxed) {
                break;
            }
            l.push(Arc::clone(&me));
        }
        let Some(job) = wait(&me, list) else {
            break;
        };
        super::host::take_usage_base();
        job(false);
    }
    super::host::drop_clock_base();
    forget_thread(shared);
}

/// Waits for a job until the deadline; a thread a giver took from the list waits on with no
/// deadline, so no job given as a wait ends is lost.
fn wait(me: &Arc<Idle>, list: &Mutex<Vec<Arc<Idle>>>) -> Option<Job> {
    let deadline = Instant::now() + WAIT;
    let mut slot = me.slot.lock();
    loop {
        if let Some(job) = slot.take() {
            return Some(job);
        }
        if Instant::now() >= deadline {
            let mut l = list.lock();
            if let Some(i) = l.iter().position(|x| Arc::ptr_eq(x, me)) {
                l.remove(i);
                return None;
            }
            drop(l);
            while slot.is_none() {
                me.ready.wait(&mut slot);
            }
            return slot.take();
        }
        let _ = me.ready.wait_until(&mut slot, deadline);
    }
}

#[cfg(test)]
#[path = "pool.test.rs"]
mod tests;
