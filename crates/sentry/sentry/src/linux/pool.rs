//! The worker pool: up to 32 waiting sentry threads, each with a 512 KiB stack, each waiting at
//! most 2 s for a new tenant thread. A thread whose job ended binds the spare space, so an idle
//! thread pins no ended process's memory. Reuse stops for the sentry's life when a tenant changes
//! a setting a reused thread would carry.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use agentrun_sentry_kernel::platform::{Errno, SysResult};
use parking_lot::{Condvar, Mutex};

use super::space::{Shared, forget_thread, release_thread};

/// Idle threads at most.
pub const IDLE: usize = 32;
/// An idle thread's wait.
pub const WAIT: Duration = Duration::from_secs(2);

type Job = Box<dyn FnOnce(bool) + Send>;

#[derive(Default)]
struct Idle {
    slot: Mutex<Option<Job>>,
    ready: Condvar,
}

/// The pool.
pub struct Pool {
    shared: Arc<Shared>,
    idle: Arc<Mutex<Vec<Arc<Idle>>>>,
    reuse: Arc<AtomicBool>,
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
        Pool {
            shared,
            idle: Arc::new(Mutex::new(Vec::new())),
            reuse: Arc::new(AtomicBool::new(true)),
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
        let taken = self.idle.lock().pop();
        if let Some(idle) = taken {
            *idle.slot.lock() = Some(job);
            idle.ready.notify_one();
            return Ok(());
        }
        let shared = Arc::clone(&self.shared);
        let list = Arc::clone(&self.idle);
        let reuse = Arc::clone(&self.reuse);
        std::thread::Builder::new()
            .stack_size(super::host::THREAD_STACK)
            .spawn(move || worker(job, &shared, &list, &reuse))
            .map(drop)
            .map_err(|_| Errno::EAGAIN)
    }
}

fn worker(first: Job, shared: &Shared, list: &Mutex<Vec<Arc<Idle>>>, reuse: &AtomicBool) {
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
