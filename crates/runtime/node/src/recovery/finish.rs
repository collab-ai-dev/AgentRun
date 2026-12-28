//! The resumes and rollbacks a restart found half done.
//!
//! Inventory takes their VMs back and leaves each here, its sandbox gated on its own
//! ([`GateState::Unfinished`]) and its row still `resuming` or `rolling_back`. They are finished
//! beside the serving, a few at a time, once the mount ledger is reconciled: what the
//! interrupted process left of the live mounts is released first, then the run goes the way of
//! every resume ([`crate::entry::resume_mounts`]), and is `running` when its guest has its
//! mounts. The rest of the node waits for none of it.
//!
//! - A run whose VM was adopted may have written for as long as the node was down, so it never
//!   goes back to its checkpoint: a failure that another try may pass is tried again, and a
//!   guest that cannot mount after that is quarantined, its row naming the reason.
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

use crate::engine::{Access, Core, Engine, GateState, LiveVm, advance};
use crate::entry::resume::{commit_restored, settle_failed_restore};
use crate::entry::resume_mounts::{self, Resumed};
use crate::error::{EngineError, Result};
use crate::restore::RestoreFailure;

/// The interrupted resumes finished at once.
const PARALLEL: usize = 4;
/// How often an adopted guest is given its mounts before it is quarantined, and the wait before
/// the second try, which doubles.
const TRIES: u32 = 3;
const FIRST_WAIT: Duration = Duration::from_secs(1);
/// The bound on the ask of a guest whose resume was just finished.
const ASK_BOUND: Duration = Duration::from_secs(5);

/// A resume or a rollback's restore that a previous process had under way.
pub(crate) enum Unfinished {
    /// Its VM survived, and the node holds it.
    Adopted {
        row: Arc<SandboxEntry>,
        operation: OperationEntry,
    },
    /// No VM of it was adopted: its checkpoint is restored again.
    Again {
        row: Arc<SandboxEntry>,
        operation: OperationEntry,
        directory: PathBuf,
    },
}

impl Unfinished {
    fn row(&self) -> &Arc<SandboxEntry> {
        match self {
            Unfinished::Adopted { row, .. } | Unfinished::Again { row, .. } => row,
        }
    }
}

/// What one pass over the interrupted resumes did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FinishReport {
    /// Runs committed on their adopted VM.
    pub finalized: usize,
    /// Checkpoints restored again, whether or not the restore succeeded.
    pub rerun: usize,
    /// Those that did not end `running`: paused again, ended or quarantined.
    pub failed: usize,
    /// Those that still wait: the mount ledger is not reconciled.
    pub waiting: usize,
}

impl<D: Driver + 'static> Core<D> {
    /// Leaves an interrupted resume to be finished; its sandbox is gated until then.
    pub(crate) fn leave_unfinished(&self, work: Unfinished) {
        self.gate.gate(work.row().sandbox_id, GateState::Unfinished);
        self.unfinished.lock().push(work);
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Whether no interrupted resume is left to finish, and inventory can leave none.
    pub fn resumes_finished(&self) -> bool {
        self.core.recovered.load(Ordering::Acquire) && self.core.unfinished.lock().is_empty()
    }

    /// Finishes the interrupted resumes inventory left, a few at a time, and answers once each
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
                let next = ready.lock().pop_front();
                let Some(work) = next else {
                    return;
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

    /// Finishes one; answers whether its sandbox runs.
    fn finish(&self, work: Unfinished) -> bool {
        let core = &self.core;
        let sandbox = work.row().sandbox_id;
        let started = Instant::now();
        {
            let Ok(_lock) = core.lock(sandbox, Access::Recovery) else {
                return false;
            };
            // What the interrupted process left: its servers hold ports it alone knew, and a
            // server that ended meanwhile has none.
            if let Err(error) = core.mounts.release_servers(sandbox) {
                tracing::warn!(%sandbox, %error, "an interrupted resume's live mounts were not released");
            }
            let outcome = match work {
                Unfinished::Adopted { row, operation } => self.finish_adopted(&row, &operation),
                Unfinished::Again {
                    row,
                    operation,
                    directory,
                } => self.restore_again(&row, &operation, &directory),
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
        self.settle_guests(vec![sandbox], Instant::now() + ASK_BOUND);
        tracing::info!(%sandbox, took = ?started.elapsed(), "an interrupted resume was finished");
        true
    }

    /// Gives an adopted guest its mounts and commits its run; one that cannot have them is
    /// quarantined with the reason.
    fn finish_adopted(&self, row: &Arc<SandboxEntry>, operation: &OperationEntry) -> Result<()> {
        let core = &self.core;
        let sandbox = row.sandbox_id;
        let restoring = advance(&operation.to_draft(), OperationPhase::Restoring);
        let execution = ExecutionId::of_local_resume(operation.operation_id);
        let Some(live) = core.live.take(&sandbox) else {
            let error = EngineError::recovering(format!("sandbox {sandbox}: its VM is gone"));
            let failure = RestoreFailure::InDoubt { vm: None, error };
            return Err(settle_failed_restore(core, row, &restoring, failure)?);
        };
        match self.set_up_adopted(row, operation, execution, &live) {
            Ok(()) => commit_restored(core, row, &restoring, execution, live).map(|_| ()),
            Err(error) => {
                let failure = RestoreFailure::InDoubt {
                    vm: Some(live),
                    error,
                };
                Err(settle_failed_restore(core, row, &restoring, failure)?)
            }
        }
    }

    fn set_up_adopted(
        &self,
        row: &Arc<SandboxEntry>,
        operation: &OperationEntry,
        execution: ExecutionId,
        live: &LiveVm<D::Vm>,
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
                Instant::now() + core.settings.after_restore_bound,
            ) {
                Ok(()) => return Ok(()),
                Err(error) => error,
            };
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
