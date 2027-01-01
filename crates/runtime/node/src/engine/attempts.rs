//! The registry of the starts under way: a kill cancels them before it takes the lock; the sweep
//! never ends a sandbox with an attempt in flight; a redelivery of a running attempt joins it.
//!
//! - A create, and a restore from the archive, enters before it takes the sandbox's lock, and one
//!   of a sandbox runs at a time ([`Attempts::enter`]).
//! - A start of a sandbox that the node holds (a resume, a rollback, a restore that a restart
//!   finishes) enters once it holds the lock, beside a create that waits for it
//!   ([`Attempts::enter_held`]). It joins nothing: who asks for the same resume again waits for
//!   the lock and finds the operation.

use std::sync::Arc;
use std::time::Instant;

use agentrun_identity::{ExecutionId, SandboxId};
use ahash::AHashMap;
use parking_lot::{Condvar, Mutex};

use crate::error::{BudgetExhaustedSnafu, CancelledSnafu, Result};
use crate::restore::wait_failure;
use crate::subsystems::{CancelFlag, GuestError};

/// What an attempt starts, which says who may cancel it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Starts {
    /// The sandbox's first run: a create, or a child of a fork.
    First,
    /// Another run of a sandbox that exists. The run is the one a caller can name: the one that is
    /// restored again of a resume or a rollback, the new one of a restore from the archive. None
    /// where nobody can name it: a cancel of any run ends it.
    Another(Option<ExecutionId>),
}

/// Which attempts of a sandbox a cancel ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cancels {
    /// Every one: the sandbox ends.
    All,
    /// Its create. A cancel that comes late ends no later start.
    Create,
    /// Those of this run, and its create, before which there was no other run.
    Run(ExecutionId),
}

impl Cancels {
    /// Whether the cancel ends an attempt that `starts` this.
    fn meets(self, starts: Starts) -> bool {
        match (self, starts) {
            (Cancels::All, _) | (_, Starts::First) => true,
            (Cancels::Create, Starts::Another(_)) => false,
            (Cancels::Run(run), Starts::Another(of)) => of.is_none_or(|of| of == run),
        }
    }
}

/// How long the waits of a start last at most, and what ends them before.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Patience<'a> {
    pub until: Instant,
    pub cancel: &'a CancelFlag,
}

impl Patience<'_> {
    /// Refuses to go on with the start of `sandbox` once it was cancelled.
    pub(crate) fn check(&self, sandbox: SandboxId) -> Result<()> {
        if self.cancel.is_set() {
            return CancelledSnafu { sandbox }.fail();
        }
        Ok(())
    }

    /// [`Patience::check`] in a wait for the guest of `sandbox`, whose VMM's end `cancel` follows
    /// ([`CancelFlag::or_exit`]): nobody answers once it ended.
    pub(crate) fn check_guest(&self, sandbox: SandboxId) -> Result<()> {
        self.check(sandbox)?;
        if self.cancel.vmm_exit().is_none() {
            return Ok(());
        }
        Err(wait_failure(sandbox, GuestError::Cancelled, self.cancel))
    }
}

#[derive(Debug)]
struct Attempt {
    starts: Starts,
    /// Whether another delivery of the same start joins it.
    joined: bool,
    cancel: CancelFlag,
    deadline: Instant,
    done: Mutex<bool>,
    ended: Condvar,
}

#[derive(Debug, Default)]
struct Table {
    /// Of nearly every sandbox one: a create that is delivered again may wait for the lock while
    /// a resume holds it.
    of: AHashMap<SandboxId, Vec<Arc<Attempt>>>,
    /// The process stops: what enters now is cancelled.
    closed: bool,
}

/// The running attempts.
#[derive(Debug, Default)]
pub struct Attempts {
    table: Mutex<Table>,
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

    /// Enters a create or a restore from the archive, of `sandbox` and bounded by `deadline`, or
    /// joins the one running.
    pub fn enter(
        self: &Arc<Self>,
        sandbox: SandboxId,
        starts: Starts,
        deadline: Instant,
    ) -> Entered {
        let mut table = self.table.lock();
        let running = table
            .of
            .get(&sandbox)
            .and_then(|attempts| attempts.iter().find(|attempt| attempt.joined));
        if let Some(running) = running {
            return Entered::Joined(AttemptJoin {
                attempt: Arc::clone(running),
            });
        }
        Entered::Mine(self.add(&mut table, sandbox, starts, true, deadline))
    }

    /// Enters the start of another run of `sandbox`, whose lock the caller holds. `run` is the one
    /// that a caller can name.
    pub fn enter_held(
        self: &Arc<Self>,
        sandbox: SandboxId,
        run: Option<ExecutionId>,
        deadline: Instant,
    ) -> AttemptGuard {
        let starts = Starts::Another(run);
        self.add(&mut self.table.lock(), sandbox, starts, false, deadline)
    }

    fn add(
        self: &Arc<Self>,
        table: &mut Table,
        sandbox: SandboxId,
        starts: Starts,
        joined: bool,
        deadline: Instant,
    ) -> AttemptGuard {
        let attempt = Arc::new(Attempt {
            starts,
            joined,
            cancel: CancelFlag::new(),
            deadline,
            done: Mutex::new(false),
            ended: Condvar::new(),
        });
        if table.closed {
            attempt.cancel.cancel();
        }
        table.of.entry(sandbox).or_default().push(attempt.clone());
        AttemptGuard {
            attempts: Arc::clone(self),
            attempt,
            sandbox,
        }
    }

    /// Cancels the attempts of `sandbox` that `which` names; answers whether one ran.
    pub fn cancel(&self, sandbox: &SandboxId, which: Cancels) -> bool {
        let table = self.table.lock();
        let mut ran = false;
        for attempt in table.of.get(sandbox).into_iter().flatten() {
            if which.meets(attempt.starts) {
                attempt.cancel.cancel();
                ran = true;
            }
        }
        ran
    }

    /// Cancels every running attempt and each that enters from now on: the process stops. Each
    /// wait of a start sees the cancel at its next look. Answers how many ran.
    pub fn close(&self) -> usize {
        let mut table = self.table.lock();
        table.closed = true;
        let mut ran = 0;
        for attempt in table.of.values().flatten() {
            attempt.cancel.cancel();
            ran += 1;
        }
        ran
    }

    /// Whether the process stops, which cancelled whatever start was cancelled last.
    pub fn is_closed(&self) -> bool {
        self.table.lock().closed
    }

    /// Whether an attempt of `sandbox` runs.
    pub fn running(&self, sandbox: &SandboxId) -> bool {
        self.table.lock().of.contains_key(sandbox)
    }

    /// The sandboxes with a running attempt.
    pub fn count(&self) -> usize {
        self.table.lock().of.len()
    }

    fn leave(&self, sandbox: &SandboxId, attempt: &Arc<Attempt>) {
        let mut table = self.table.lock();
        let Some(attempts) = table.of.get_mut(sandbox) else {
            return;
        };
        attempts.retain(|running| !Arc::ptr_eq(running, attempt));
        if attempts.is_empty() {
            table.of.remove(sandbox);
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

    /// How long the waits of the attempt last.
    pub(crate) fn patience(&self) -> Patience<'_> {
        Patience {
            until: self.attempt.deadline,
            cancel: &self.attempt.cancel,
        }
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
