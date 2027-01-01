//! Rollback: the sandbox's VM is replaced by a restore of one of its own checkpoints.
//!
//! The checkpoint is resolved against the sandbox's boot shape and the restore planned before
//! anything is written; the `rolling_back` commit journals the operation at the restored run's
//! generation; the running VM is ended (a VM that would not end stops the rollback, and the row
//! returns to `running`); the checkpoint is restored as a resume restores it, and the `running`
//! commit with a new execution decides the step.

use std::path::PathBuf;

use agentrun_error::Disposition;
use agentrun_identity::{ExecutionId, SandboxId};
use agentrun_launch::StartKind as PlanStart;
use agentrun_node_store::{NodeState, OperationPhase, Section, SnapshotRecord, WriterUse};
use agentrun_vmm_driver::Driver;

use crate::engine::{
    Access, Engine, ErrorRecord, OperationRequest, StartGuard, advance, begin, failed,
    next_generation, replay, timing,
};
use crate::entry::create::load_checkpoint;
use crate::entry::resume::{OwnRestore, enter_own, restore_own};
use crate::entry::{Command, RollbackRequest, SandboxView, check_accepts, check_run, live_row};
use crate::error::{EngineError, Result};
use crate::metrics::{OperationLabel, PhaseLabel, Timeline};
use crate::restore::describe;

impl<D: Driver + 'static> Engine<D> {
    /// Rolls a running sandbox back to one of its own checkpoints.
    pub fn rollback(&self, sandbox: SandboxId, request: RollbackRequest) -> Result<SandboxView> {
        let core = &self.core;
        core.check_alive()?;
        core.admit_operation(agentrun_artifact_format::GuestOperation::Rollback)?;
        let mut timeline = timing::timeline(OperationLabel::Rollback);
        let from = request.artifact_id.to_string();
        let rolled = self.rollback_timed(sandbox, request, &mut timeline);
        let begun = PhaseLabel::CreatingCommit;
        timing::ended(core, timeline, Some(sandbox), &from, begun, &rolled);
        rolled
    }

    fn rollback_timed(
        &self,
        sandbox: SandboxId,
        request: RollbackRequest,
        timeline: &mut Timeline<'_>,
    ) -> Result<SandboxView> {
        let core = &self.core;
        let _lock = core.lock(sandbox, Access::Mutate)?;
        timeline.lap(PhaseLabel::LockWait);
        let mutation = request.mutation;
        if let Some(entry) = core.operation(&sandbox, &mutation.operation_id)? {
            if entry.record.digest != Some(mutation.digest) {
                return Err(EngineError::IdempotencyConflict {
                    operation: mutation.operation_id,
                    location: snafu::location!(),
                });
            }
            replay(&entry)?;
            return Ok(self.view(live_row(core, sandbox)?));
        }
        let entry = live_row(core, sandbox)?;
        check_accepts(core, &entry, Command::Rollback)?;
        check_run(&entry, mutation.run)?;
        // A kill ends the rollback from here on, before it waits for the lock.
        let attempt = enter_own(core, &entry, false);
        let checkpoint = load_checkpoint(core, &request.artifact_id)?;
        if checkpoint.sandbox_id != sandbox || checkpoint.boot_shape != entry.record.boot_shape {
            return Err(EngineError::InvalidRequest {
                what: format!(
                    "checkpoint {} is not a checkpoint of {sandbox}'s VM",
                    request.artifact_id
                ),
                location: snafu::location!(),
            });
        }
        let directory = PathBuf::from(&checkpoint.directory);
        let Some(saved) = describe(core, &directory) else {
            return Err(EngineError::ArtifactUnavailable {
                what: format!("the files of checkpoint {} are gone", request.artifact_id),
                location: snafu::location!(),
            });
        };
        let mut guard = StartGuard::new(core);
        guard.hold_lease(
            core.plan_launch_of(
                PlanStart::Restore,
                checkpoint.size.mem_mib(),
                entry.record.network.is_some(),
            )
            .map_err(EngineError::refused)?,
        );
        guard.hold_reservation(
            core.reserve_memory(saved.spec().priority, checkpoint.size.mem_mib())
                .map_err(EngineError::refused)?,
        );
        let from_generation = entry.record.execution_generation;
        let generation = next_generation(from_generation)?;
        let operation = begin(
            mutation.operation_id,
            sandbox,
            &OperationRequest::Rollback {
                artifact_id: request.artifact_id,
                from_generation: from_generation.0,
                generation: generation.0,
            },
            Some(mutation.digest),
        )?;
        let mut rolling = entry.to_draft();
        rolling.state = NodeState::RollingBack;
        rolling.updated_at_ms = core.now_ms();
        rolling.record.execution_generation = generation;
        rolling.record.size = checkpoint.size;
        rolling.record.cpu_template = checkpoint.cpu_template.clone();
        rolling.record.memory_base = checkpoint.memory_base;
        rolling.record.snapshot = Some(SnapshotRecord {
            artifact_id: request.artifact_id,
            directory: checkpoint.directory.clone(),
            memory_form: checkpoint.memory_form.clone(),
            disk_chain: checkpoint.disk_chain.clone().and_then(Section::new),
            memory_chain: None,
            keeps_scratch: false,
        });
        let restoring = advance(&operation, OperationPhase::Restoring);
        timeline.lap(PhaseLabel::Preflight);
        core.journal(WriterUse::Step, &restoring, Some(rolling))?;
        let rolling = live_row(core, sandbox)?;
        timeline.lap(PhaseLabel::CreatingCommit);

        // The refills make way for a rollback.
        let _hot = crate::entry::HotWork::begin(core);
        // Step 3: egress closed, the running VM ended.
        let _ = core.network.close_egress(sandbox);
        if let Some(live) = core.live.take(&sandbox)
            && let Err((handle, error)) = core.end_vm(mutation.operation_id, live)
        {
            if let Some(live) = handle {
                core.file(sandbox, live);
            }
            let _ = core.network.open_egress(sandbox);
            let mut running = entry.to_draft();
            running.state = NodeState::Running;
            running.updated_at_ms = core.now_ms();
            let record = failed(
                &restoring,
                Disposition::NotApplied,
                &ErrorRecord::of(&error),
                core.now_ms(),
            )?;
            core.commit(
                &mutation.operation_id,
                WriterUse::Step,
                sandbox,
                Some(running),
                &[record],
                None,
            )?;
            return Err(error);
        }
        timeline.lap(PhaseLabel::KillVmm);
        if let Err(error) = core.network.release(sandbox) {
            tracing::warn!(%sandbox, %error, "a rolled back run's network was not released");
        }
        timeline.lap(PhaseLabel::NetworkRelease);
        let restore = OwnRestore {
            row: &rolling,
            operation: &restoring,
            directory,
            execution: ExecutionId::of_local_resume(mutation.operation_id),
            restarts: false,
            attempt: &attempt,
        };
        let running = restore_own(&self.core, &restore, guard, timeline)?;
        Ok(self.view(running))
    }
}
