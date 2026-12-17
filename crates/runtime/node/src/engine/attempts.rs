//! The registry of running creates and restores: a kill cancels a running attempt before it
//! takes the lock; the sweep never ends a sandbox with an attempt in flight; a redelivery of a
//! running attempt joins it.

use std::sync::Arc;
use std::time::Instant;

use agentrun_identity::SandboxId;
use ahash::AHashMap;
use parking_lot::{Condvar, Mutex};

use crate::error::{BudgetExhaustedSnafu, CancelledSnafu, Result};
use crate::subsystems::CancelFlag;

#[derive(Debug)]
struct Attempt {
    cancel: CancelFlag,
    deadline: Instant,
    done: Mutex<bool>,
    ended: Condvar,
}

/// The running attempts.
#[derive(Debug, Default)]
pub struct Attempts {
    map: Mutex<AHashMap<SandboxId, Arc<Attempt>>>,
}

/// What entering the registry found.
#[derive(Debug)]
pub enum Entered {
    /// The attempt is this call's.
    Mine(AttemptGuard),
    /// An attempt of the sandbox runs: this call joins it.
    Joined(AttemptJoin),
}

impl Attempts {
    /// An empty registry.
    pub fn new() -> Self {
        Attempts::default()
    }

    /// Enters an attempt of `sandbox` bounded by `deadline`, or joins the one running.
    pub fn enter(self: &Arc<Self>, sandbox: SandboxId, deadline: Instant) -> Entered {
        let mut map = self.map.lock();
        if let Some(running) = map.get(&sandbox) {
            return Entered::Joined(AttemptJoin {
                attempt: Arc::clone(running),
            });
        }
        let attempt = Arc::new(Attempt {
            cancel: CancelFlag::new(),
            deadline,
            done: Mutex::new(false),
            ended: Condvar::new(),
        });
        map.insert(sandbox, Arc::clone(&attempt));
        Entered::Mine(AttemptGuard {
            attempts: Arc::clone(self),
            attempt,
            sandbox,
        })
    }

    /// Cancels the running attempt of `sandbox`; answers whether one ran.
    pub fn cancel(&self, sandbox: &SandboxId) -> bool {
        match self.map.lock().get(sandbox) {
            Some(attempt) => {
                attempt.cancel.cancel();
                true
            }
            None => false,
        }
    }

    /// Cancels every running attempt, as a stopping process does: each wait of its start sees
    /// the cancel at its next poll. Answers how many ran.
    pub fn cancel_all(&self) -> usize {
        let map = self.map.lock();
        for attempt in map.values() {
            attempt.cancel.cancel();
        }
        map.len()
    }

    /// Whether an attempt of `sandbox` runs.
    pub fn running(&self, sandbox: &SandboxId) -> bool {
        self.map.lock().contains_key(sandbox)
    }

    /// The count of running attempts.
    pub fn count(&self) -> usize {
        self.map.lock().len()
    }

    fn leave(&self, sandbox: &SandboxId, attempt: &Arc<Attempt>) {
        let mut map = self.map.lock();
        if map
            .get(sandbox)
            .is_some_and(|running| Arc::ptr_eq(running, attempt))
        {
            map.remove(sandbox);
        }
    }
}

/// A running attempt this call owns. Dropping it leaves the registry and wakes every joiner.
#[derive(Debug)]
pub struct AttemptGuard {
    attempts: Arc<Attempts>,
    attempt: Arc<Attempt>,
    sandbox: SandboxId,
}

impl AttemptGuard {
    /// The attempt's cancel flag.
    pub fn cancel_flag(&self) -> &CancelFlag {
        &self.attempt.cancel
    }

    /// The attempt's deadline.
    pub fn deadline(&self) -> Instant {
        self.attempt.deadline
    }

    /// Refuses an attempt that was cancelled or whose budget ran out.
    pub fn check(&self) -> Result<()> {
        if self.attempt.cancel.is_cancelled() {
            return CancelledSnafu {
                sandbox: self.sandbox,
            }
            .fail();
        }
        if Instant::now() >= self.attempt.deadline {
            return BudgetExhaustedSnafu {
                what: format!("the attempt of {}", self.sandbox),
            }
            .fail();
        }
        Ok(())
    }
}

impl Drop for AttemptGuard {
    fn drop(&mut self) {
        self.attempts.leave(&self.sandbox, &self.attempt);
        *self.attempt.done.lock() = true;
        self.attempt.ended.notify_all();
    }
}

/// A delivery that joined a running attempt.
#[derive(Debug)]
pub struct AttemptJoin {
    attempt: Arc<Attempt>,
}

impl AttemptJoin {
    /// Waits until the attempt ended or `until` passed; answers whether it ended.
    pub fn wait(&self, until: Instant) -> bool {
        let mut done = self.attempt.done.lock();
        while !*done {
            if self.attempt.ended.wait_until(&mut done, until).timed_out() {
                return *done;
            }
        }
        true
    }
}

#[cfg(test)]
#[path = "attempts.test.rs"]
mod tests;
