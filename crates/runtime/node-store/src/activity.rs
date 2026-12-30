//! What the store's background work yields to: running starts, and the permits of the steps
//! no start waits on.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};

/// The creates and restores running, and when the last one ended.
#[derive(Debug, Default)]
pub struct StartActivity {
    running: AtomicUsize,
    last_end: Mutex<Option<Instant>>,
}

impl StartActivity {
    /// A start begins; dropping the guard ends it.
    pub fn begin(self: &Arc<Self>) -> ActiveStart {
        self.running.fetch_add(1, Ordering::AcqRel);
        ActiveStart {
            activity: Arc::clone(self),
        }
    }

    /// The starts running.
    pub fn running(&self) -> usize {
        self.running.load(Ordering::Acquire)
    }

    /// Whether no start runs and none ended within `quiet` of `now`.
    pub fn quiet_for(&self, quiet: Duration, now: Instant) -> bool {
        if self.running() > 0 {
            return false;
        }
        match *self.last_end.lock() {
            Some(end) => now.saturating_duration_since(end) >= quiet,
            None => true,
        }
    }
}

/// A running start. Dropping it ends the start.
#[derive(Debug)]
pub struct ActiveStart {
    activity: Arc<StartActivity>,
}

impl Drop for ActiveStart {
    fn drop(&mut self) {
        *self.activity.last_end.lock() = Some(Instant::now());
        self.activity.running.fetch_sub(1, Ordering::AcqRel);
    }
}

#[derive(Debug)]
struct PermitState {
    free: usize,
    /// The askers that wait, those a permit was handed to included.
    waiting: usize,
    /// The permits given back that a waiting asker takes: one each, in the order they asked.
    handed: usize,
}

/// The permits of the steps no start waits on (a seal, an archive's step, a kept copy), handed
/// out in the order asked.
#[derive(Debug)]
pub struct BackgroundPermits {
    state: Mutex<PermitState>,
    cond: Condvar,
}

impl BackgroundPermits {
    /// `count` permits.
    pub fn new(count: usize) -> Self {
        BackgroundPermits {
            state: Mutex::new(PermitState {
                free: count.max(1),
                waiting: 0,
                handed: 0,
            }),
            cond: Condvar::new(),
        }
    }

    /// Waits for a permit, after every earlier asker.
    pub fn acquire(self: &Arc<Self>) -> BackgroundPermit {
        let mut state = self.state.lock();
        // None is free while anyone waits: a permit given back then goes to the longest waiter.
        if state.free > 0 {
            state.free -= 1;
        } else {
            state.waiting += 1;
            while state.handed == 0 {
                self.cond.wait(&mut state);
            }
            state.waiting -= 1;
            state.handed -= 1;
        }
        drop(state);
        BackgroundPermit {
            permits: Arc::clone(self),
        }
    }

    /// The permits free now.
    pub fn available(&self) -> usize {
        self.state.lock().free
    }
}

/// A held background permit. Dropping it gives it back.
#[derive(Debug)]
pub struct BackgroundPermit {
    permits: Arc<BackgroundPermits>,
}

impl Drop for BackgroundPermit {
    fn drop(&mut self) {
        let mut state = self.permits.state.lock();
        if state.waiting > state.handed {
            state.handed += 1;
            // The one that waits the longest; the others sleep on.
            self.permits.cond.notify_one();
        } else {
            state.free += 1;
        }
    }
}

#[cfg(test)]
#[path = "activity.test.rs"]
mod tests;
