//! An archived resume on its target node, as far as the node takes part: the restore of an
//! archived sandbox at the tenancy the anchor's resume gave this node, under the restore's lease;
//! the fence that refuses a restore at a tenancy or below; and the status a resume settles from.
//!
//! The restore is a create by restore whose admitting transaction reads the restore refusals and
//! the lease, clears the terminal row an archive's commit left, and writes the `restoring` row at
//! the given tenancy. The checkpoint is the kept copy of the archive where this node holds it,
//! else the publication fetched from the origin. A fence records a refusal of every restore of
//! the sandbox at its tenancy or below until the latest lease the node admits. A discard ends a
//! run whose anchor moved on, where the node still holds exactly that run: it refuses the run's
//! tenancy as a fence does, then kills it under an internal kill of that run.

use std::time::Duration;

use agentrun_identity::{ExecutionId, InternalKill, OperationId, SandboxId, Tenancy};
use agentrun_launch::{Refusal, RefusalCode};
use agentrun_node_store::{NodeState, RestoreRefusal, WriterUse};
use agentrun_vmm_driver::Driver;
use snafu::ResultExt;

use crate::engine::Engine;
use crate::entry::remote::RemoteDisk;
use crate::entry::{
    ArchivedLease, CreateOutcome, CreateRequest, RemoteCheckpoint, StartOptions, StartSource,
};
use crate::error::{EngineError, Result, StoreSnafu};

/// The longest restore lease the node admits, with the clock allowance it grants the control
/// plane: a refusal is kept as long.
pub const LONGEST_LEASE: Duration = Duration::from_secs(3_600 + 30);

/// What a node answers of an archived restore it was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RestoreStatus {
    /// The run is restored at the tenancy and runs.
    Running,
    /// The restore is under way.
    Restoring,
    /// The restore failed: no run of it holds the sandbox.
    Failed,
    /// The node knows no restore of the sandbox at the tenancy.
    Unknown,
}

/// What a discard of a superseded run answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DiscardOutcome {
    /// The run was ended, and its tenancy is refused.
    Discarded,
    /// The node holds no live run of the sandbox.
    AlreadyEnded,
    /// The node's run is not the one named, or a handoff of it decides its end.
    Stale,
}

/// What a fence of an archived restore answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FenceOutcome {
    /// Every restore at the tenancy or below is refused until the latest lease the node admits.
    Fenced,
    /// The restore ran already: its run holds the sandbox.
    Restored,
}

impl<D: Driver + 'static> Engine<D> {
    /// Restores an archived sandbox on this node, the target of its archived resume: at the
    /// tenancy and under the lease of `lease`, from the kept copy of the archive where this node
    /// holds it, else from the publication `remote` names.
    pub fn restore_archived(
        &self,
        mut request: CreateRequest,
        lease: ArchivedLease,
        remote: Option<(RemoteCheckpoint, Vec<RemoteDisk>)>,
        mut options: StartOptions,
    ) -> Result<CreateOutcome> {
        let core = &self.core;
        core.check_alive()?;
        let now = core.now_ms();
        if lease.lease_until_ms <= now {
            return Err(EngineError::refused(Refusal::new(
                RefusalCode::RequestDeadlineExceeded,
                "the restore's lease ended",
            )));
        }
        let longest = i64::try_from(LONGEST_LEASE.as_millis()).unwrap_or(i64::MAX);
        if lease.lease_until_ms > now.saturating_add(longest) {
            return Err(EngineError::invalid(
                "a restore lease that ends past the longest lease the node admits",
            ));
        }
        if lease.tenancy == Tenancy::BIRTH {
            return Err(EngineError::invalid(
                "an archived resume restores above the birth tenancy",
            ));
        }
        let StartSource::Checkpoint { artifact_id } = &request.source else {
            return Err(EngineError::invalid(
                "an archived restore names its checkpoint",
            ));
        };
        let artifact_id = *artifact_id;
        // The restore's own deadline: the lesser of the longest create budget and the lease.
        let left = Duration::from_millis(u64::try_from(lease.lease_until_ms - now).unwrap_or(0));
        request.budget = request
            .budget
            .min(core.settings.max_create_budget)
            .min(left);
        options.archived = Some(lease);
        let activation_pause = options.activation_pause;
        let sandbox = request.sandbox_id;
        let from_remote = |remote: &RemoteCheckpoint, disks: &[RemoteDisk]| {
            if remote.artifact_id != artifact_id {
                return Err(EngineError::invalid(
                    "the restore names another checkpoint than its descriptor",
                ));
            }
            let sealing = self.fetch_unheld(&request, remote, disks, options.roots)?;
            let created = self.create_with(&request, None, None, &options);
            drop(sealing);
            created
        };
        let created = match remote {
            Some((remote, disks)) if !self.holds_checkpoint(&artifact_id) => {
                from_remote(&remote, &disks)
            }
            Some((remote, disks)) => match self.create_with(&request, None, None, &options) {
                // The kept copy went between the check and the attempt, which holds it from
                // then on (a relief or the sweep of kept copies took it first): the restore
                // takes the publication it was handed.
                Err(error @ EngineError::ArtifactUnavailable { .. })
                    if !self.holds_checkpoint(&artifact_id) =>
                {
                    tracing::info!(
                        %sandbox,
                        artifact = %artifact_id,
                        %error,
                        "the kept copy went before its restore: the publication is fetched"
                    );
                    from_remote(&remote, &disks)
                }
                created => created,
            },
            None => self.create_with(&request, None, None, &options),
        }?;
        if !activation_pause || created.sandbox.state() != NodeState::Running {
            return Ok(created);
        }
        // A paused handoff's target: the run is paused again at once on its own checkpoint,
        // its archive delay armed; the sandbox stays paused.
        let operation = agentrun_identity::OperationId::new_create();
        let mutation = crate::entry::Mutation {
            operation_id: operation,
            digest: agentrun_identity::SemanticDigest::of_bytes(operation.to_string().as_bytes()),
            run: None,
        };
        let plan = core
            .row_any(&sandbox)?
            .and_then(|entry| crate::entry::archive::row_plan(core, &entry));
        let paused = self.pause_archived(
            sandbox,
            crate::entry::PauseRequest {
                mutation,
                filesystem_only: false,
                drop_page_cache: false,
                hook_timeout_ms: None,
                archived: false,
            },
            plan,
        )?;
        Ok(CreateOutcome {
            sandbox: paused,
            ..created
        })
    }

    /// Fences the archived restores of `sandbox` at `tenancy` or below: answers `restored` where
    /// such a restore runs here, else records the refusal until the latest lease the node admits.
    pub fn fence_restore(&self, sandbox: SandboxId, tenancy: Tenancy) -> Result<FenceOutcome> {
        let core = &self.core;
        core.check_alive()?;
        // A paused handoff's target keeps its restored run paused.
        if let Some(row) = core.row(&sandbox)
            && matches!(
                row.state,
                NodeState::Running | NodeState::Paused | NodeState::Archiving
            )
            && row.record.tenancy >= tenancy
        {
            return Ok(FenceOutcome::Restored);
        }
        core.check_alive()?;
        self.refuse_restores(sandbox, tenancy)?;
        Ok(FenceOutcome::Fenced)
    }

    /// Records a refusal of every restore of `sandbox` at `tenancy` or below until the latest
    /// lease the node admits.
    fn refuse_restores(&self, sandbox: SandboxId, tenancy: Tenancy) -> Result<()> {
        let core = &self.core;
        let keep_until = core
            .now_ms()
            .saturating_add(i64::try_from(LONGEST_LEASE.as_millis()).unwrap_or(i64::MAX));
        core.store
            .shard_for(&sandbox)
            .write(WriterUse::Refusal, |txn| {
                let tenancy = match txn.view().restore_refusal(&sandbox)? {
                    Some(held) if held.tenancy > tenancy => held.tenancy,
                    _ => tenancy,
                };
                txn.put_restore_refusal(&RestoreRefusal {
                    sandbox_id: sandbox,
                    tenancy,
                    keep_until_ms: keep_until,
                })
            })
            .context(StoreSnafu)
    }

    /// Discards the run of `sandbox` at `tenancy` and `execution`, whose anchor moved on: a
    /// running restore of exactly that run is cancelled; a run the node holds that is not that
    /// one, or whose handoff decides its end, is `stale`; otherwise its tenancy is refused and
    /// the run killed under the internal kill of that run, which a repeat finds again.
    pub fn discard_superseded_run(
        &self,
        sandbox: SandboxId,
        tenancy: Tenancy,
        execution: ExecutionId,
    ) -> Result<DiscardOutcome> {
        let core = &self.core;
        core.check_alive()?;
        let the_run = |row: &agentrun_node_store::SandboxEntry| {
            row.record.tenancy == tenancy && row.record.execution_id == Some(execution)
        };
        if let Some(row) = core.row_any(&sandbox)?
            && row.state == NodeState::Restoring
            && the_run(&row)
        {
            core.attempts.cancel(&sandbox);
        }
        let kill = InternalKill::DiscardSupersededRun {
            tenancy: tenancy.0,
            execution,
        };
        let operation = OperationId::internal_kill(&kill, sandbox);
        let Some(row) = core.row_any(&sandbox)? else {
            return Ok(DiscardOutcome::AlreadyEnded);
        };
        if row.state == NodeState::Ended {
            // A repeat of a discard that ended the run answers as the first did.
            return Ok(if core.operation(&sandbox, &operation)?.is_some() {
                DiscardOutcome::Discarded
            } else {
                DiscardOutcome::AlreadyEnded
            });
        }
        if !the_run(&row) {
            return Ok(DiscardOutcome::Stale);
        }
        if self
            .archive_stage(&sandbox)?
            .is_some_and(|(_, handoff)| handoff.is_some())
        {
            return Ok(DiscardOutcome::Stale);
        }
        self.refuse_restores(sandbox, tenancy)?;
        let mutation = crate::entry::Mutation {
            operation_id: operation,
            digest: kill.request_digest(sandbox),
            run: Some(execution),
        };
        match self.kill(sandbox, mutation) {
            Ok(_) => Ok(DiscardOutcome::Discarded),
            Err(EngineError::StaleRun { .. }) => Ok(DiscardOutcome::Stale),
            Err(EngineError::NotHeld { .. } | EngineError::NotFound { .. }) => {
                Ok(DiscardOutcome::AlreadyEnded)
            }
            Err(error) => Err(error),
        }
    }

    /// The status of an archived restore of `sandbox` at `tenancy`, from the row alone.
    pub fn restore_status(&self, sandbox: SandboxId, tenancy: Tenancy) -> Result<RestoreStatus> {
        let core = &self.core;
        core.check_alive()?;
        let Some(row) = core.row_any(&sandbox)? else {
            return Ok(RestoreStatus::Unknown);
        };
        if row.record.tenancy != tenancy {
            return Ok(RestoreStatus::Unknown);
        }
        Ok(match row.state {
            // A paused handoff's target keeps the restored run paused.
            NodeState::Running | NodeState::Paused | NodeState::Archiving => RestoreStatus::Running,
            NodeState::Restoring => RestoreStatus::Restoring,
            NodeState::Ended | NodeState::Quarantined => RestoreStatus::Failed,
            _ => RestoreStatus::Unknown,
        })
    }
}

#[cfg(test)]
#[path = "unarchive.test.rs"]
mod tests;
