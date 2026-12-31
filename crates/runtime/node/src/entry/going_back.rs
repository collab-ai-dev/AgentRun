//! The way back of a guest that a running move held stopped and whose move did not commit.
//!
//! The guest runs on in the VM it has. From the moment it may run, its checkpoint is older than
//! its disks, so the row says that it runs before the VMM is asked: a start of the node that finds
//! the row on its way finishes the way, and never goes back to the checkpoint. A store that refuses
//! that row leaves the guest stopped and its checkpoint whole, and the archives' loop or the
//! sandbox's next resume tries again.

use std::sync::Arc;

use agentrun_error::Disposition;
use agentrun_identity::{OperationId, SandboxId};
use agentrun_node_store::{ChargeClass, NodeState, SandboxEntry, WriterUse};
use agentrun_vmm_driver::Driver;

use crate::engine::{Engine, Intent, LiveVm};
use crate::entry::NO_DEADLINE;
use crate::entry::archive::ArchiveStage;
use crate::entry::handoff::{HandoffOutcome, HeldVm};
use crate::error::{EngineError, Result};

/// What a held VM came to whose move did not commit.
pub(crate) enum WentBack {
    /// Where its sandbox is.
    At(HandoffOutcome),
    /// The VM is ended: its checkpoint restores its sandbox, once the lock is let go.
    Restores,
}

impl<D: Driver + 'static> Engine<D> {
    /// Runs the guest of a held VM again whose move surely did not commit. A deadline that passed
    /// while it was stopped, or a row that cannot run, ends it. Else:
    ///
    /// 1. The row is `running` again with the mark that its guest is on its way: from here no
    ///    start of the node takes the guest for a stopped one and goes back to its checkpoint.
    /// 2. The VMM takes its pages and disks back and the guest runs. One that surely did not run
    ///    goes back to its checkpoint; one that nobody can speak for is quarantined, for its
    ///    checkpoint may be older than what it did.
    /// 3. Egress, mounts and admission reopen, and the mark goes with the checkpoint.
    ///
    /// A store that refuses 1 leaves the VM held, and [`Engine::retry_going_back`] tries again.
    pub(crate) fn run_held_on(&self, sandbox: SandboxId, held: HeldVm<D::Vm>) -> Result<WentBack> {
        let core = &self.core;
        let operation = OperationId::new_create();
        let now = core.now_ms();
        let waits = |row: &Arc<SandboxEntry>| match row.state {
            NodeState::Paused => true,
            NodeState::Running => row.record.runs_again,
            _ => false,
        };
        let current = match core.row_any(&sandbox) {
            Ok(Some(row)) if waits(&row) => row,
            Ok(_) => {
                self.end_held_vm(sandbox, held, operation);
                return Ok(WentBack::At(HandoffOutcome::Ended));
            }
            Err(error) => {
                core.mobility.keep_going_back(sandbox, held);
                return Err(error);
            }
        };
        if held.running_deadline_ms > 0 && held.running_deadline_ms <= now {
            if current.state == NodeState::Running {
                self.pause_again(&current, held, operation)?;
            } else {
                self.end_held_vm(sandbox, held, operation);
            }
            return Ok(WentBack::At(HandoffOutcome::PausedOnSource));
        }
        let backend = held.live.backend_id;
        let running = if current.state == NodeState::Running {
            current
        } else {
            let mut running = current.to_draft();
            running.state = NodeState::Running;
            running.updated_at_ms = now;
            running.record.backend_id = Some(backend);
            running.record.display = core.shows_display(backend);
            running.record.deadline_ms = held.running_deadline_ms;
            running.record.runs_again = true;
            // The room the seal kept charged to the held VMM is the run's again, with no check a
            // new run would meet (the fence of a draining node refuses those, not this one) and
            // no moment at which another start could take it.
            let (settles, full) = core.with_book(|book| {
                let full = book.charge_in(&running.record, ChargeClass::Full);
                (book.runs_again(sandbox, backend, &running.record), full)
            });
            let step = WriterUse::Step;
            match core.commit(&operation, step, sandbox, Some(running), &[], settles) {
                Ok(Some(row)) => row,
                Ok(None) => return Err(EngineError::invalid("a rollback wrote no row")),
                Err(error) => {
                    tracing::warn!(%sandbox, %error, "a held VM stays stopped until the store takes its rollback");
                    // The failed step gave the VM's room back, which it still has.
                    core.with_book(|book| book.keep_exiting(sandbox, backend, full));
                    core.mobility.keep_going_back(sandbox, held);
                    return Err(error);
                }
            }
        };
        if let Err(error) = core
            .driver
            .resume_held(operation, &held.live.vm, &held.capture)
        {
            tracing::warn!(%sandbox, %error, "a held VM did not run again");
            return self.did_not_run_on(&running, held, operation, error.disposition());
        }
        if let Err(error) = core.assembly.ran_again(sandbox, held.live.generation) {
            // The guest runs; its next capture finds no open writer and is refused.
            tracing::warn!(%sandbox, %error, "no memory writer stands for the next capture");
        }
        self.went_on(&running, held.live, operation);
        Ok(WentBack::At(HandoffOutcome::RunningOnSource))
    }

    /// A held VM that did not run again, whose row says that it is on its way. One that may have
    /// run is quarantined with its VM: it may have written the disks its checkpoint shares.
    fn did_not_run_on(
        &self,
        running: &Arc<SandboxEntry>,
        held: HeldVm<D::Vm>,
        operation: OperationId,
        disposition: Disposition,
    ) -> Result<WentBack> {
        let core = &self.core;
        let sandbox = running.sandbox_id;
        if disposition == Disposition::NotApplied {
            self.pause_again(running, held, operation)?;
            return Ok(WentBack::Restores);
        }
        tracing::error!(%sandbox, %disposition, "a held VM is gone or in doubt: quarantined");
        let mut draft = running.to_draft();
        draft.state = NodeState::Quarantined;
        draft.updated_at_ms = core.now_ms();
        core.file(sandbox, held.live);
        core.network.held_runs_on(sandbox);
        let step = WriterUse::Step;
        core.commit(&operation, step, sandbox, Some(draft), &[], None)?;
        Ok(WentBack::At(HandoffOutcome::Ended))
    }

    /// Goes back to the checkpoint of a row on its way whose guest surely did not run: the row is
    /// `paused` again, then the VM ends. A start of the node between the two finds a paused row and
    /// ends the VM; the other way round it would find a running row whose guest is lost.
    fn pause_again(
        &self,
        running: &Arc<SandboxEntry>,
        held: HeldVm<D::Vm>,
        operation: OperationId,
    ) -> Result<()> {
        let core = &self.core;
        let sandbox = running.sandbox_id;
        let mut paused = running.to_draft();
        paused.state = NodeState::Paused;
        paused.updated_at_ms = core.now_ms();
        paused.record.runs_again = false;
        paused.record.backend_id = None;
        paused.record.deadline_ms = NO_DEADLINE;
        let exits = Intent {
            admission: None,
            exiting: Some(held.live.backend_id),
        };
        let step = WriterUse::Step;
        if let Err(error) = core.commit(&operation, step, sandbox, Some(paused), &[], Some(exits)) {
            core.mobility.keep_going_back(sandbox, held);
            return Err(error);
        }
        self.end_held_vm(sandbox, held, operation);
        Ok(())
    }

    /// The last steps of a guest that runs again in the VM a move held: its network, its mounts
    /// and its admission, then the row without the mark and the checkpoint. A store that refuses
    /// the row leaves the mark, which the row's next step or the node's next start takes away. At
    /// the end its application, which prepared for the move, is told that it runs on.
    pub(crate) fn went_on(
        &self,
        running: &Arc<SandboxEntry>,
        live: LiveVm<D::Vm>,
        operation: OperationId,
    ) {
        let core = &self.core;
        let sandbox = running.sandbox_id;
        let _ = core.network.open_egress(sandbox);
        // The run goes on: another admission forwarding its live mounts' servers, which the
        // guest mounts again with the scratch disks it parked.
        let target = core.target(running, live.backend_id, live.generation);
        crate::entry::capture_mounts::mount_again(
            core,
            running,
            target.as_ref(),
            &live.vm,
            &operation,
            true,
        );
        if let Some(target) = &target {
            crate::entry::capture_mounts::release(core, target, &operation);
        }
        core.file(sandbox, live);
        core.network.held_runs_on(sandbox);
        let artifact = running.record.snapshot.as_ref().map(|s| s.artifact_id);
        let mut whole = running.to_draft();
        whole.updated_at_ms = core.now_ms();
        whole.record.runs_again = false;
        whole.record.snapshot = None;
        let committed = crate::entry::pause::attempted(core, || {
            let row = Some(whole.clone());
            core.commit(&operation, WriterUse::Step, sandbox, row, &[], None)
        });
        let whole = match committed {
            Ok(row) => row.unwrap_or_else(|| Arc::clone(running)),
            Err(error) => {
                tracing::warn!(%sandbox, %error, "a guest that runs on keeps the mark of its rollback");
                crate::envd::after_running(core, running, None);
                if let Some(target) = &target {
                    crate::entry::pause::goes_on(core, target, operation);
                }
                return;
            }
        };
        // The SDK daemon is watched again: a watch the hold outlasted was forgotten while the row
        // was paused, and a new one stands over any that held on.
        crate::envd::after_running(core, &whole, None);
        // Only then the checkpoint's record goes; a failure is left to the sweep.
        if let Some(artifact) = artifact
            && let Err(error) = core
                .store
                .node()
                .write(WriterUse::StepRecords, |txn| txn.delete_artifact(&artifact))
        {
            tracing::debug!(%sandbox, %error, "a rolled-back checkpoint's record stays for the sweep");
        }
        if let Some(target) = &target {
            crate::entry::pause::goes_on(core, target, operation);
        }
    }

    /// Tries again to run the held VM of `sandbox`, whose rollback the store refused; answers
    /// whether its checkpoint is to be restored once the lock, which the caller holds, is let go.
    /// Its migration hears of the outcome from the report that the rollback owes.
    pub(crate) fn go_back_again(&self, sandbox: SandboxId) -> Result<bool> {
        let core = &self.core;
        let undecided = self
            .archive_stage(&sandbox)?
            .is_some_and(|(stage, handoff)| {
                handoff.is_some()
                    || matches!(stage, ArchiveStage::Committing | ArchiveStage::Abandoning)
            });
        // A later move or archive of the checkpoint may have it run elsewhere.
        if undecided || !core.mobility.goes_back(&sandbox) {
            return Ok(false);
        }
        let Some(held) = core.mobility.take(&sandbox) else {
            return Ok(false);
        };
        let went = self.run_held_on(sandbox, held)?;
        Ok(matches!(went, WentBack::Restores))
    }
}

#[cfg(test)]
#[path = "going_back.test.rs"]
mod tests;
