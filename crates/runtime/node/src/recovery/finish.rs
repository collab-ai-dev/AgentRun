//! The operations a restart found half done: resumes and rollbacks, and the captures and
//! resizes that run again.
//!
//! Inventory takes their VMs back and leaves each here, its sandbox gated on its own
//! ([`GateState::Unfinished`]) and its row as the interrupted process left it. They are finished
//! beside the serving, a few at a time, once the mount ledger is reconciled. The rest of the node
//! waits for none of it. For a resume, what the interrupted process left of the live mounts is
//! released first, then the run goes the way of every resume ([`crate::entry::resume_mounts`]),
//! and is `running` when its guest has its mounts.
//!
//! - A run whose VM was adopted may have written for as long as the node was down, so it never
//!   goes back to its checkpoint: a failure that another try may pass is tried again, and a
//!   guest that cannot mount after that is quarantined, its row naming the reason.
//! - An adopted guest whose agent is a service of its own system is asked first for the binding of
//!   the run. One that never took it did nothing as this run: its VM is ended, and the sandbox is
//!   `paused` again.
//! - One with no VM restores its checkpoint again, and fails as every other resume does: its VM
//!   is ended, and the sandbox is `paused` again.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use agentrun_error::ErrorExt;
use agentrun_identity::{ExecutionId, SandboxId};
use agentrun_node_store::{NodeState, OperationEntry, OperationPhase, SandboxEntry};
use agentrun_vmm_driver::Driver;
use parking_lot::Mutex;

use crate::engine::{Access, AttemptGuard, Core, Engine, GateState, LiveVm, Patience, advance};
use crate::entry::resume::{
    commit_restored, enter_own, replace_application, settle_failed_restore,
};
use crate::entry::resume_mounts::{self, Resumed};
use crate::error::{EngineError, Result};
use crate::recovery::{Deferred, InventoryReport};
use crate::restore::{RestoreFailure, end_after_failure, wait_failure};
use crate::service_guest::BindFor;
use crate::subsystems::GuestError;

/// The interrupted operations finished at once: each reads or writes a guest's memory.
const PARALLEL: usize = 4;
/// How often an adopted guest is given its mounts before it is quarantined, and the wait before
/// the second try, which doubles.
const TRIES: u32 = 3;
const FIRST_WAIT: Duration = Duration::from_secs(1);
/// The bound on the ask of a guest whose resume was just finished.
const ASK_BOUND: Duration = Duration::from_secs(5);

/// An operation that a previous process had under way.
pub(crate) enum Unfinished {
    /// Not a resume: it runs again on the VM that survived.
    Owed(Deferred),
    /// A resume or a rollback's restore whose VM survived, and the node holds it.
    Adopted {
        row: Arc<SandboxEntry>,
        operation: OperationEntry,
    },
    /// One of which no VM was adopted: its checkpoint is restored again.
    Again {
        row: Arc<SandboxEntry>,
        operation: OperationEntry,
        directory: PathBuf,
    },
}

impl Unfinished {
    fn row(&self) -> &Arc<SandboxEntry> {
        match self {
            Unfinished::Owed(work) => work.row(),
            Unfinished::Adopted { row, .. } | Unfinished::Again { row, .. } => row,
        }
    }
}

/// What one pass over the interrupted operations did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinishReport {
    /// Runs committed on their adopted VM.
    pub finalized: usize,
    /// Checkpoints restored again and captures and resizes run again, whether or not that
    /// succeeded.
    pub rerun: usize,
    /// The resumes that did not end `running`: paused again, ended or quarantined.
    pub failed: usize,
    /// The captures whose guest could not be given back: quarantined.
    pub quarantined: usize,
    /// Those that still wait: the mount ledger is not reconciled.
    pub waiting: usize,
}

impl<D: Driver + 'static> Core<D> {
    /// Leaves an interrupted operation to be finished; its sandbox is gated until then.
    pub(crate) fn leave_unfinished(&self, work: Unfinished) {
        self.gate.gate(work.row().sandbox_id, GateState::Unfinished);
        self.unfinished.lock().push(work);
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Whether no interrupted operation is left to finish, and none can come: inventory ended, and
    /// no sandbox is left whose recovery told nothing.
    pub fn resumes_finished(&self) -> bool {
        let core = &self.core;
        core.recovered.load(Ordering::Acquire)
            && core.gate.count(GateState::Unheld) == 0
            && core.unfinished.lock().is_empty()
    }

    /// Finishes the interrupted operations that were left, a few at a time, and answers once each
    /// ended. One whose sandbox has mounts waits for the mount ledger's reconciliation, and a
    /// later pass finishes it. Nothing is finished before the recovery's own steps ended.
    pub fn finish_resumes(&self) -> FinishReport {
        let core = &self.core;
        let mut report = FinishReport::default();
        if !core.recovered.load(Ordering::Acquire) || core.check_alive().is_err() {
            return report;
        }
        let ready: VecDeque<Unfinished> = {
            let mut unfinished = core.unfinished.lock();
            let reconciled = core.mounts.reconciled();
            let (ready, waiting) = std::mem::take(&mut *unfinished)
                .into_iter()
                .partition(|work| {
                    reconciled || crate::entry::slots::mounts_of(work.row()).is_none()
                });
            *unfinished = waiting;
            report.waiting = unfinished.len();
            ready.into()
        };
        let workers = PARALLEL.min(ready.len());
        let (ready, done) = (Mutex::new(ready), Mutex::new(report));
        let run = || {
            loop {
                // The rest stands as inventory left it, for the next start of the process.
                if core.recovery_stopped.load(Ordering::Acquire) {
                    return;
                }
                let next = ready.lock().pop_front();
                let Some(work) = next else {
                    return;
                };
                let work = match work {
                    Unfinished::Owed(work) => {
                        let quarantined = self.run_owed(work);
                        let mut report = done.lock();
                        report.rerun += 1;
                        report.quarantined += quarantined;
                        continue;
                    }
                    resume => resume,
                };
                let adopted = matches!(work, Unfinished::Adopted { .. });
                let runs = self.finish(work);
                let mut report = done.lock();
                match (adopted, runs) {
                    (true, true) => report.finalized += 1,
                    (true, false) => {}
                    (false, _) => report.rerun += 1,
                }
                report.failed += usize::from(!runs);
            }
        };
        if workers <= 1 {
            run();
        } else {
            std::thread::scope(|scope| {
                for _ in 0..workers {
                    scope.spawn(run);
                }
            });
        }
        done.into_inner()
    }

    /// Whether the row of `work` still stands as inventory left it. A kill may have ended it.
    fn row_stands(&self, left: &SandboxEntry) -> bool {
        self.core.row(&left.sandbox_id).is_some_and(|row| {
            row.state == left.state
                && row.record.execution_generation == left.record.execution_generation
        })
    }

    /// Runs a capture or a resize again; answers how many rows that quarantined.
    fn run_owed(&self, work: Deferred) -> usize {
        let core = &self.core;
        let sandbox = work.row().sandbox_id;
        let mut report = InventoryReport::default();
        {
            let Ok(_lock) = core.lock(sandbox, Access::Recovery) else {
                return 0;
            };
            if !self.row_stands(work.row()) {
                core.gate.settled(&sandbox, GateState::Unfinished);
                return 0;
            }
            self.run_deferred(work, &mut report);
        }
        if core.gate.state(&sandbox) == Some(GateState::Unsettled) {
            self.ask_guests(vec![sandbox], Instant::now() + ASK_BOUND);
        }
        report.quarantined
    }

    /// Finishes one resume; answers whether its sandbox runs.
    fn finish(&self, work: Unfinished) -> bool {
        let core = &self.core;
        let sandbox = work.row().sandbox_id;
        let started = Instant::now();
        {
            let Ok(_lock) = core.lock(sandbox, Access::Recovery) else {
                return false;
            };
            if !self.row_stands(work.row()) {
                core.gate.settled(&sandbox, GateState::Unfinished);
                return false;
            }
            // A kill, and the end of the process, end the restore before they wait for the lock.
            let restarts = match &work {
                Unfinished::Owed(_) => false,
                Unfinished::Adopted { operation, .. } | Unfinished::Again { operation, .. } => {
                    crate::entry::resume::restarts(operation)
                }
            };
            let attempt = enter_own(core, work.row(), restarts);
            // What the interrupted process left: its servers hold ports it alone knew, and a
            // server that ended meanwhile has none.
            if let Err(error) = core.mounts.release_servers(sandbox) {
                tracing::warn!(%sandbox, %error, "an interrupted resume's live mounts were not released");
            }
            let outcome = match work {
                Unfinished::Owed(_) => Ok(()),
                Unfinished::Adopted { row, operation } => {
                    self.finish_adopted(&row, &operation, &attempt)
                }
                Unfinished::Again {
                    row,
                    operation,
                    directory,
                } => self.restore_again(&row, &operation, &directory, &attempt),
            };
            if let Err(error) = outcome {
                tracing::warn!(%sandbox, %error, "an interrupted resume was not finished");
            }
            let runs = core.row(&sandbox).is_some_and(|row| {
                row.state == NodeState::Running && core.live.filed(&sandbox).is_some()
            });
            if !runs {
                core.gate.open(&sandbox);
                return false;
            }
            core.gate.gate(sandbox, GateState::Unsettled);
        }
        // Its guest answers for itself as every adopted one does, and is asked at once.
        self.ask_guests(vec![sandbox], Instant::now() + ASK_BOUND);
        tracing::info!(%sandbox, took = ?started.elapsed(), "an interrupted resume was finished");
        true
    }

    /// Gives an adopted guest its mounts and commits its run; one that cannot have them is
    /// quarantined with the reason.
    fn finish_adopted(
        &self,
        row: &Arc<SandboxEntry>,
        operation: &OperationEntry,
        attempt: &AttemptGuard,
    ) -> Result<()> {
        let core = &self.core;
        let sandbox = row.sandbox_id;
        let restoring = advance(&operation.to_draft(), OperationPhase::Restoring);
        let execution = ExecutionId::of_local_resume(operation.operation_id);
        let Some(live) = core.live.take(&sandbox) else {
            let error = EngineError::recovering(format!("sandbox {sandbox}: its VM is gone"));
            let failure = RestoreFailure::InDoubt { vm: None, error };
            return Err(settle_failed_restore(core, row, &restoring, failure)?);
        };
        if let Some(error) = self.never_bound(row, execution, &live, attempt) {
            let failure = end_after_failure(core, operation.operation_id, live, error);
            return Err(settle_failed_restore(core, row, &restoring, failure)?);
        }
        match self.set_up_adopted(row, operation, execution, &live, attempt) {
            Ok(()) => {
                if crate::entry::resume::restarts(operation) {
                    // The guest answers a replacement that it made already as it did then.
                    let target = core.run_target(
                        sandbox,
                        row.record.tenancy,
                        execution,
                        live.backend_id,
                        live.generation,
                    );
                    let replaced =
                        replace_application(core, &target, operation.operation_id, attempt);
                    if let Err(error) = replaced {
                        if core.attempts.is_closed() {
                            core.file(sandbox, live);
                            return Err(error);
                        }
                        let failure = end_after_failure(core, operation.operation_id, live, error);
                        return Err(settle_failed_restore(core, row, &restoring, failure)?);
                    }
                }
                commit_restored(core, row, &restoring, execution, live, attempt).map(|_| ())
            }
            // Its guest runs on, and the next start of the process adopts it as this one did.
            Err(error) if core.attempts.is_closed() => {
                core.file(sandbox, live);
                Err(error)
            }
            Err(error) => {
                let failure = RestoreFailure::InDoubt {
                    vm: Some(live),
                    error,
                };
                Err(settle_failed_restore(core, row, &restoring, failure)?)
            }
        }
    }

    /// What the guest of `live` answers where its service never took the run that the
    /// interrupted resume gave it. None where it did, where its agent is no service, and where it
    /// does not answer: it is asked again once it runs.
    fn never_bound(
        &self,
        row: &SandboxEntry,
        execution: ExecutionId,
        live: &LiveVm<D::Vm>,
        attempt: &AttemptGuard,
    ) -> Option<EngineError> {
        let core = &self.core;
        let sandbox = row.sandbox_id;
        let description = crate::entry::disk_pause::vm_description(core, &live.vm).ok()?;
        let target = core.run_target(
            sandbox,
            row.record.tenancy,
            execution,
            live.backend_id,
            live.generation,
        );
        let waiting = (attempt.cancel_flag()).or_exit(core.driver.when_ended(&live.vm));
        let until = Instant::now() + core.settings.after_restore_bound;
        match core.bind_service(description.spec(), &target, BindFor::Adopt, until, &waiting) {
            Err(error @ GuestError::Disqualified { .. }) => {
                Some(wait_failure(sandbox, error, &waiting))
            }
            _ => None,
        }
    }

    fn set_up_adopted(
        &self,
        row: &Arc<SandboxEntry>,
        operation: &OperationEntry,
        execution: ExecutionId,
        live: &LiveVm<D::Vm>,
        start: &AttemptGuard,
    ) -> Result<()> {
        let core = &self.core;
        let sandbox: SandboxId = row.sandbox_id;
        let target = core.run_target(
            sandbox,
            row.record.tenancy,
            execution,
            live.backend_id,
            live.generation,
        );
        // Its guest runs: an image that cannot be had costs it that toolkit and nothing else.
        if let Err(error) = self.hold_row_toolkits(row) {
            tracing::warn!(%sandbox, %error, "an adopted guest's toolkit images are not all held");
        }
        let mut wait = FIRST_WAIT;
        let mut attempt = 1;
        loop {
            // The guest answers a key it saw as it did then: each try asks under its own.
            let key = format!(
                "{}:{}:{attempt}",
                operation.operation_id,
                core.identity.process_epoch()
            );
            let error = match resume_mounts::set_up(
                core,
                row,
                &operation.operation_id,
                &target,
                &live.vm,
                Resumed::Adopted(&key),
                Patience {
                    until: Instant::now()
                        + core.settings.after_restore_bound
                        + crate::settings::HOOK_ANSWER_MARGIN,
                    cancel: start.cancel_flag(),
                },
            ) {
                Ok(()) => return Ok(()),
                Err(error) => error,
            };
            start.patience().check(sandbox)?;
            if attempt >= TRIES || !error.is_retryable() {
                return Err(error);
            }
            tracing::warn!(%sandbox, attempt, %error, "an adopted guest has not its mounts yet; tried again");
            std::thread::sleep(wait);
            core.check_alive()?;
            wait *= 2;
            attempt += 1;
            if let Err(error) = core.mounts.release_servers(sandbox) {
                tracing::warn!(%sandbox, %error, "an adopted guest's live mounts were not released");
            }
        }
    }
}

#[cfg(test)]
#[path = "finish.test.rs"]
mod tests;
