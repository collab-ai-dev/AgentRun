//! Kill: it ends a sandbox in any state.
//!
//! A kill cancels a running create or restore before it takes the lock, journals itself with
//! the `killing` row, closes egress, ends the VM (the driver answers once the VMM has its kill
//! signal and exited) and commits `ended`. Where the store refuses the `killing` write, the kill
//! remembers itself in the run directory first and stops the VM anyway; the sweep records it.

use std::sync::Arc;

use agentrun_error::Disposition;
use agentrun_identity::{ExecutionId, OperationId, SandboxId};
use agentrun_node_store::{NodeState, OperationDraft, SandboxEntry, WriterUse};
use agentrun_vmm_driver::Driver;
use agentrun_vmm_driver::discovery::AdoptionExpectation;
use snafu::ResultExt;

use crate::engine::{
    Access, Cancels, Core, Engine, ErrorRecord, LiveVm, OperationRequest, UnrecordedKill, applied,
    begin, failed, replay, timing,
};
use crate::entry::ended::state_end;
use crate::entry::{Mutation, SandboxView, check_run, ended_draft};
use crate::error::{EndedSnafu, EngineError, NotFoundSnafu, NotHeldSnafu, Result, StoreSnafu};
use crate::kp;
use crate::metrics::{OperationLabel, PhaseLabel, Timeline};

/// What a kill answered.
#[derive(Clone, Debug)]
pub enum KillOutcome {
    /// The run ended: the ended row.
    Ended(SandboxView),
    /// The VM was stopped and the kill stands, but the store could not record it yet: the sweep
    /// records it once the store takes writes.
    Unrecorded(SandboxId),
}

/// Why a run is killed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum KillCause {
    /// Its sandbox ends.
    Asked,
    /// Its sandbox runs elsewhere by now: the row must not say that the sandbox is over.
    Superseded,
}

/// While it lives, what holds the sandbox's lock leaves out what a sandbox that is killed has no
/// use for: a kill waits for no fold of a capture, whose time grows with what the guest wrote, for
/// no hook of the guest and for no round of a move.
struct Hurry<'a> {
    assembly: &'a dyn crate::subsystems::StartAssembly,
    haste: &'a crate::engine::haste::Haste,
    sandbox: SandboxId,
}

impl<'a> Hurry<'a> {
    fn of<D: Driver>(core: &'a Core<D>, sandbox: SandboxId) -> Self {
        let assembly = core.assembly.as_ref();
        assembly.hurry(sandbox);
        core.haste.kill_begins(sandbox);
        Hurry {
            assembly,
            haste: &core.haste,
            sandbox,
        }
    }
}

impl Drop for Hurry<'_> {
    fn drop(&mut self) {
        self.assembly.hurried(self.sandbox);
        self.haste.kill_ends(&self.sandbox);
    }
}

/// Whether a kill that names `run` means the run the node holds of `sandbox`, or none that it
/// knows is another.
fn names_this_run<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    run: Option<ExecutionId>,
) -> bool {
    let held = || core.row(&sandbox).and_then(|row| row.record.execution_id);
    run.is_none_or(|run| held().is_none_or(|held| held == run))
}

/// The end reason of a run whose sandbox runs elsewhere.
pub(crate) const SUPERSEDED: &str = "superseded";

impl<D: Driver + 'static> Engine<D> {
    /// Kills a sandbox.
    pub fn kill(&self, sandbox: SandboxId, mutation: Mutation) -> Result<KillOutcome> {
        self.kill_as(sandbox, mutation, KillCause::Asked)
    }

    /// Kills the run of a sandbox that the node holds.
    pub(crate) fn kill_as(
        &self,
        sandbox: SandboxId,
        mutation: Mutation,
        cause: KillCause,
    ) -> Result<KillOutcome> {
        let core = &self.core;
        core.check_alive()?;
        let mut timeline = timing::timeline(OperationLabel::Kill);
        let killed = self.kill_timed(sandbox, mutation, cause, &mut timeline);
        timing::recorded(timeline, PhaseLabel::KillJournal, &killed);
        killed
    }

    fn kill_timed(
        &self,
        sandbox: SandboxId,
        mutation: Mutation,
        cause: KillCause,
        timeline: &mut Timeline<'_>,
    ) -> Result<KillOutcome> {
        let core = &self.core;
        // A run the caller does not mean is neither hurried nor cancelled: the kill is refused
        // once it holds the lock. The hurry comes first: a start that enters after the cancel
        // sees it.
        let _hurry = names_this_run(core, sandbox, mutation.run).then(|| Hurry::of(core, sandbox));
        let which = mutation.run.map_or(Cancels::All, Cancels::Run);
        let cancelled = core.attempts.cancel(&sandbox, which);
        let _lock = core.lock(sandbox, Access::Kill)?;
        if let Some(entry) = core.operation(&sandbox, &mutation.operation_id)? {
            if entry.record.digest != Some(mutation.digest) {
                return Err(EngineError::IdempotencyConflict {
                    operation: mutation.operation_id,
                    location: snafu::location!(),
                });
            }
            replay(&entry)?;
            let row = core
                .row_any(&sandbox)?
                .ok_or_else(|| NotFoundSnafu { sandbox }.build())?;
            return Ok(KillOutcome::Ended(self.view(row)));
        }
        // A restore that still fetches has no row: it is refused for good, and an ended row
        // beside it is the record of an earlier run, which is no answer to this kill.
        if self.end_accepted_restore(sandbox, None, "its sandbox was killed")? {
            return NotHeldSnafu { sandbox }.fail();
        }
        let entry = core
            .row_any(&sandbox)?
            .ok_or_else(|| NotFoundSnafu { sandbox }.build())?;
        if entry.state == NodeState::Ended {
            let own = core
                .store
                .shard_for(&sandbox)
                .read(|view| view.restore_attempt(&sandbox))
                .context(StoreSnafu)?
                .is_none_or(|attempt| attempt.tenancy == entry.record.tenancy);
            return if cancelled && own {
                Ok(KillOutcome::Ended(self.view(entry)))
            } else if own && entry.record.ended_here == Some(true) {
                // Its row says what the store may still hold of it.
                EndedSnafu { sandbox }.fail()
            } else {
                NotHeldSnafu { sandbox }.fail()
            };
        }
        check_run(&entry, mutation.run)?;
        // A VM held at a handoff's stop ends with the run.
        self.end_held(&sandbox, mutation.operation_id);
        if let Err(error) = core.publication.stop(sandbox) {
            tracing::warn!(%sandbox, %error, "a publication of a killed sandbox did not stop");
        }
        let operation = begin(
            mutation.operation_id,
            sandbox,
            &OperationRequest::Kill,
            Some(mutation.digest),
        )?;
        let prior = entry.state;
        let mut killing = entry.to_draft();
        killing.state = NodeState::Killing;
        killing.updated_at_ms = core.now_ms();
        let journaled = core.journal(WriterUse::Step, &operation, Some(killing));
        let killing = match journaled {
            Ok(_) => core
                .row(&sandbox)
                .ok_or_else(|| NotFoundSnafu { sandbox }.build())?,
            Err(error) if error.is_store_degraded() => {
                return self.kill_unrecorded(&entry, mutation, error);
            }
            Err(error) => return Err(error),
        };
        timeline.lap(PhaseLabel::KillJournal);
        kp::kp_k1(&mutation.operation_id);
        let unfiled = matches!(
            prior,
            NodeState::Quarantined | NodeState::Creating | NodeState::Restoring
        );
        match end_run_timed(
            core,
            &killing,
            &mutation.operation_id,
            Some(&operation),
            (cause == KillCause::Superseded).then_some(SUPERSEDED),
            unfiled,
            Some(timeline),
        ) {
            Ok(ended) => {
                // A pause's encode ends with the paused state: a later encode writes nothing.
                if prior == NodeState::Paused {
                    crate::entry::encode::end_pause_encode(core, sandbox);
                }
                // Its archive ends with it, whenever it was due.
                if matches!(prior, NodeState::Paused | NodeState::Archiving) {
                    core.archive_tasks.wake.notify(sandbox);
                }
                Ok(KillOutcome::Ended(self.view(ended)))
            }
            Err(error) => {
                // The VM would not stop: a healthy run runs on, any other is quarantined.
                let mut draft = killing.to_draft();
                draft.state = if prior == NodeState::Running {
                    NodeState::Running
                } else {
                    NodeState::Quarantined
                };
                draft.updated_at_ms = core.now_ms();
                let record = failed(
                    &operation,
                    Disposition::StillRunning,
                    &ErrorRecord::of(&error),
                    core.now_ms(),
                )?;
                core.commit(
                    &mutation.operation_id,
                    WriterUse::Step,
                    sandbox,
                    Some(draft),
                    &[record],
                    None,
                )?;
                Err(error)
            }
        }
    }

    /// The store refused the `killing` write: remember the kill, then stop the VM anyway.
    fn kill_unrecorded(
        &self,
        entry: &Arc<SandboxEntry>,
        mutation: Mutation,
        refused: EngineError,
    ) -> Result<KillOutcome> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let kill = UnrecordedKill {
            sandbox_id: sandbox,
            operation_id: mutation.operation_id,
            request: mutation.digest.to_string(),
        };
        if let Err(error) = core.unrecorded.remember(&kill) {
            tracing::error!(%sandbox, %error, "an unrecorded kill cannot be remembered; the VM keeps running");
            return Err(refused);
        }
        core.gate.kill_unrecorded(sandbox);
        let _ = core.network.close_egress(sandbox);
        // A handle the node does not hold is no proof that no VM runs: one may be adopted still.
        let handle = match core.live.take(&sandbox) {
            Some(live) => Ok(Some(live)),
            None if entry.record.backend_id.is_some() || core.is_unheld(&sandbox) => {
                adopt_for_kill(core, entry)
            }
            None => Ok(None),
        };
        let ended = handle.and_then(|handle| {
            let Some(live) = handle else {
                return Ok(());
            };
            core.end_vm(mutation.operation_id, live)
                .map_err(|(handle, error)| {
                    if let Some(live) = handle {
                        core.file(sandbox, live);
                    }
                    error
                })
        });
        match ended {
            Ok(()) => Ok(KillOutcome::Unrecorded(sandbox)),
            Err(error) => {
                if let Err(forget) = core.unrecorded.forget(&sandbox) {
                    tracing::warn!(%sandbox, %forget, "an unrecorded kill could not be forgotten");
                }
                core.gate.kill_recorded(&sandbox);
                Err(error)
            }
        }
    }
}

/// Ends the run of a row the caller holds the lock of: closes egress, ends its VM (adopting it
/// first where the node holds no handle and the row names a VMM, or `unfiled` says a VM of the
/// row may run unfiled: a quarantined row, an interrupted start), releases its network and
/// mounts, and commits `ended`, with `operation` applied where given. A VM that would not stop
/// is filed again and the error answered; nothing is committed then.
pub(crate) fn end_run<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    entry: &Arc<SandboxEntry>,
    operation_id: &OperationId,
    operation: Option<&OperationDraft>,
    reason: Option<&str>,
    unfiled: bool,
) -> Result<Arc<SandboxEntry>> {
    end_run_timed(core, entry, operation_id, operation, reason, unfiled, None)
}

/// How the operation that ends a run is recorded, in the transaction that ends it.
pub(crate) enum EndRecord<'a> {
    /// It did what it was asked: a kill.
    Applied(&'a OperationDraft),
    /// It failed, and the run ends for that.
    Failed(&'a OperationDraft, &'a ErrorRecord),
}

/// [`end_run`], lapping a kill's phases on `timeline` where given: the VMM's end, the network
/// and mounts released, the `ended` commit.
pub(crate) fn end_run_timed<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    entry: &Arc<SandboxEntry>,
    operation_id: &OperationId,
    operation: Option<&OperationDraft>,
    reason: Option<&str>,
    unfiled: bool,
    timeline: Option<&mut Timeline<'_>>,
) -> Result<Arc<SandboxEntry>> {
    let record = operation.map(EndRecord::Applied);
    end_run_as(core, entry, operation_id, record, reason, unfiled, timeline)
}

/// [`end_run_timed`], its operation recorded as `record` says.
pub(crate) fn end_run_as<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    entry: &Arc<SandboxEntry>,
    operation_id: &OperationId,
    record: Option<EndRecord<'_>>,
    reason: Option<&str>,
    unfiled: bool,
    mut timeline: Option<&mut Timeline<'_>>,
) -> Result<Arc<SandboxEntry>> {
    let mut lap = |phase: PhaseLabel| {
        if let Some(timeline) = timeline.as_deref_mut() {
            timeline.lap(phase);
        }
    };
    let sandbox = entry.sandbox_id;
    // An ended run is never stock.
    core.stock.remove(&sandbox);
    if let Err(error) = core.network.close_egress(sandbox) {
        tracing::warn!(%sandbox, %error, "egress did not close");
    }
    let handle = match core.live.take(&sandbox) {
        Some(live) => Some(live),
        None if unfiled || entry.record.backend_id.is_some() || core.is_unheld(&sandbox) => {
            adopt_for_kill(core, entry)?
        }
        None => None,
    };
    // A VMM that has its SIGKILL and outlives it ends the run logically: the commit keeps the
    // run's CPU and memory charged to it until its exit.
    let mut exiting = None;
    if let Some(live) = handle {
        match core.kill_vm(*operation_id, live) {
            Ok(outliving) => exiting = outliving,
            Err((handle, error)) => {
                if let Some(live) = handle {
                    core.file(sandbox, live);
                }
                return Err(error);
            }
        }
    }
    lap(PhaseLabel::KillVmm);
    if let Err(error) = crate::entry::admit::cut_admission(core, operation_id, sandbox) {
        tracing::warn!(%sandbox, %error, "the admission of an ended run was not closed");
    }
    if let Err(error) = core.network.release(sandbox) {
        tracing::warn!(%sandbox, %error, "the network of an ended run was not released");
    }
    if let Err(error) = core.mounts.release(sandbox) {
        tracing::warn!(%sandbox, %error, "the mounts of an ended run were not released");
    }
    lap(PhaseLabel::NetworkRelease);
    let now = core.now_ms();
    let mut draft = ended_draft(entry, reason, reason != Some(SUPERSEDED), now)?;
    let (kill, records) = match record {
        Some(EndRecord::Applied(operation)) => (
            Some(operation.operation_id),
            vec![applied(operation, None, now)],
        ),
        Some(EndRecord::Failed(operation, error)) => (
            None,
            vec![failed(operation, Disposition::NotApplied, error, now)?],
        ),
        None => (None, Vec::new()),
    };
    state_end(core, &mut draft, kill);
    let ended = core
        .commit(
            operation_id,
            WriterUse::Step,
            sandbox,
            Some(draft),
            &records,
            exiting.map(|exiting| crate::engine::Intent {
                admission: None,
                exiting: Some(exiting),
            }),
        )?
        .ok_or_else(|| EngineError::invalid("an ended commit wrote no row"))?;
    lap(PhaseLabel::EndedCommit);
    core.probes.lock().remove(&sandbox);
    core.own_pauses.lock().remove(&sandbox);
    Ok(ended)
}

/// Finds and adopts a VMM that claims the row, so a kill can end it: a quarantined row, or one
/// whose handle the node lost. A live VMM the row names that no trustworthy claim owns cannot be
/// ended through its driver: the kill is refused and the row keeps its VMM's name.
fn adopt_for_kill<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
) -> Result<Option<LiveVm<D::Vm>>> {
    let sandbox = entry.sandbox_id;
    let found = core
        .driver
        .discover()
        .map_err(|source| EngineError::Driver {
            operation: "discover",
            source,
            location: snafu::location!(),
        })?;
    if let Some(owned) = found
        .owned
        .iter()
        .find(|vm| vm.manifest.owner_lease.sandbox_id == sandbox)
    {
        let claim = &owned.manifest.owner_lease;
        let expect = AdoptionExpectation {
            sandbox_id: sandbox,
            tenant: claim.tenant,
            generation: claim.generation,
            io_engine: None,
            track_dirty_pages: None,
            vmm_uid: None,
            to_end: true,
        };
        let vm = core
            .driver
            .adopt(owned, &expect)
            .map_err(|source| EngineError::Driver {
                operation: "adopt",
                source,
                location: snafu::location!(),
            })?;
        return Ok(Some(LiveVm {
            vm,
            backend_id: owned.backend_id,
            generation: agentrun_identity::ExecutionGeneration(claim.generation),
            hooks: None,
        }));
    }
    if let Some(backend) = entry.record.backend_id
        && found.unowned.iter().any(|vm| vm.backend_id == backend)
    {
        return Err(EngineError::ambiguous(format!(
            "the VMM {backend} of {sandbox} runs with no claim the node can verify; an operator ends it"
        )));
    }
    Ok(None)
}
