//! The guests that a cut of two disks left stopped. The cut stops the vCPUs and runs them again,
//! three tries long. A VMM that answers none of them leaves a guest that stands still while its
//! row says that it runs: the sweep asks again until the guest runs, or is another run.

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};

use agentrun_identity::{ExecutionGeneration, OperationId, SandboxId};
use agentrun_node_store::NodeState;
use agentrun_vmm_driver::Driver;
use parking_lot::Mutex;

use crate::engine::Engine;

/// The guests to run again, each with the run that was stopped.
#[derive(Debug, Default)]
pub(crate) struct StoppedGuests {
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    guests: BTreeMap<SandboxId, ExecutionGeneration>,
    /// Whether a thread asks them now.
    asked: bool,
}

impl StoppedGuests {
    /// The guest of `sandbox` may stand still.
    pub(crate) fn note(&self, sandbox: SandboxId, generation: ExecutionGeneration) {
        self.state.lock().guests.insert(sandbox, generation);
    }

    /// How many may stand still.
    pub(crate) fn len(&self) -> usize {
        self.state.lock().guests.len()
    }

    /// The guests to ask, for the one caller that asks them until [`StoppedGuests::end`]; none
    /// where there is none, or where another one asks them.
    fn begin(&self) -> Option<Vec<(SandboxId, ExecutionGeneration)>> {
        let mut state = self.state.lock();
        if state.asked || state.guests.is_empty() {
            return None;
        }
        state.asked = true;
        Some(state.guests.iter().map(|(id, run)| (*id, *run)).collect())
    }

    fn end(&self) {
        self.state.lock().asked = false;
    }

    /// Forgets the run `generation` of `sandbox`; a later run of it stays noted.
    fn forget(&self, sandbox: &SandboxId, generation: ExecutionGeneration) {
        let mut state = self.state.lock();
        if state.guests.get(sandbox) == Some(&generation) {
            state.guests.remove(sandbox);
        }
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Asks the VMM of each guest that may stand still to run it, on a thread of its own: a VMM
    /// that does not answer holds each try for long, and the sweep has other sandboxes to end.
    pub(crate) fn run_stopped_guests(&self) {
        let stopped = &self.core.stopped_guests;
        let count = i64::try_from(stopped.len()).unwrap_or(i64::MAX);
        crate::metrics::METRICS.stopped_guests.set(count);
        let Some(guests) = stopped.begin() else {
            return;
        };
        let engine = self.clone();
        let spawned = std::thread::Builder::new()
            .name("guest-resume".to_owned())
            .spawn(move || {
                for (sandbox, generation) in guests {
                    // A panic would leave the guests without anyone who asks them.
                    let asked =
                        catch_unwind(AssertUnwindSafe(|| engine.run_guest(sandbox, generation)));
                    if asked.is_err() {
                        tracing::error!(%sandbox, "the resume of a stopped guest panicked; the next sweep asks again");
                    }
                }
                engine.core.stopped_guests.end();
            });
        if let Err(error) = spawned {
            stopped.end();
            tracing::warn!(%error, "no thread to run stopped guests again: the next sweep asks");
        }
    }

    /// Runs the guest of `sandbox` again where it is still the run `generation`. A guest whose
    /// row says anything else than running is left alone: its memory may have been saved, and it
    /// must not write after that.
    fn run_guest(&self, sandbox: SandboxId, generation: ExecutionGeneration) {
        let core = &self.core;
        // Whoever has the lock may stop the guest for a reason of its own.
        let Some(_lock) = core.locks.try_acquire(sandbox) else {
            return;
        };
        let runs = core
            .row(&sandbox)
            .is_some_and(|entry| entry.state == NodeState::Running)
            && (core.live.filed(&sandbox)).is_some_and(|(_, filed)| filed == generation);
        if !runs {
            core.stopped_guests.forget(&sandbox, generation);
            return;
        }
        // An operation that is not settled may hold the stop. It ends, and the next sweep asks.
        if core.has_open_operation(sandbox).unwrap_or(true) {
            return;
        }
        let operation = OperationId::new_create();
        let answered = core
            .live
            .with(&sandbox, |live| core.driver.unsuspend(operation, &live.vm));
        match answered {
            None => core.stopped_guests.forget(&sandbox, generation),
            Some(Ok(())) => {
                core.stopped_guests.forget(&sandbox, generation);
                tracing::info!(%sandbox, "a guest that a cut of two disks left stopped runs again");
            }
            Some(Err(error)) => {
                tracing::error!(%sandbox, %error, "a guest that a cut of two disks left stopped does not run again; the next sweep asks once more");
            }
        }
    }
}

#[cfg(test)]
#[path = "stopped_guests.test.rs"]
mod tests;
