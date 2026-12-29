//! Handoffs on this node: the source's pause that names the next owner, the VM it holds paused
//! at a running handoff's stop, the commit's answers and the rollback; and the target's room held
//! for an inbound move and the closure it holds before the commit.
//!
//! **The source.** A handoff pause carries its plan unchanged into the archive row its seal
//! writes (owner `handoff`), so a restart finds it with the checkpoint. A paused handoff writes
//! the row at once over the checkpoint the sandbox holds. A running handoff journals its pause
//! with the row `running`, commits `pausing`, closes egress and detaches mounts, and has the VMM
//! capture and **hold** the VM paused; the seal makes the row `paused` with the checkpoint, and
//! what the row gives up stays charged to the held VMM. The archive runner publishes the closure
//! and sends `archives:handoff` (every second while unanswered, until `stop_timeout` after the
//! stop); past that, or on a `refused` answer, it asks `archives:abandon` every second with the
//! guest still stopped. Only a decoded answer moves the handoff on:
//!
//! - `committed` (to the commit or the abandon): the held VM ends and the row ends `archived`
//!   with its checkpoint kept as a copy;
//! - `abandoned`, `superseded`: the rollback, which runs the held VM again (or restores the
//!   checkpoint where a restart ended it, or keeps a paused sandbox paused) and tells the
//!   migration where the sandbox is;
//! - `deleted`: the run ends.
//!
//! While a handoff is undecided, a resume of the sandbox is refused; a kill ends the held VM.
//!
//! **The target.** `:hold-inbound` charges the guest's room to the ledger as an offer under
//! the migration, for its ceiling on the monotonic clock, never renewed; a drain gives every
//! hold back, the sweep ends one past its ceiling, and a restore that names the migration takes
//! its room under the ledger's lock: nobody comes in between.

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_domain::ProviderName;
use agentrun_error::Disposition;
use agentrun_identity::{OperationId, SandboxId, SemanticDigest, Uuid};
use agentrun_launch::{ChargedState, Refusal, RefusalCode, SandboxDemand};
use agentrun_node_store::{NodeState, OperationDraft, SandboxEntry, SealingStep, WriterUse};
use agentrun_vmm_driver::{Capture, CaptureRequest, Driver};
use ahash::{AHashMap, AHashSet};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::{Core, Engine, HandoffRecord, LiveVm};
use crate::entry::capture::{Captured, place};
use crate::entry::create::mount_refusal;
use crate::entry::pause::{PauseRun, capture_failed, seal_failed, seal_pause};
use crate::entry::{Mutation, SandboxView, ToolkitImageRef, live_row};
use crate::error::{EngineError, Result, StoreSnafu};
use crate::kp;

/// A VM held paused at a running handoff's stop, with the capture it holds.
pub(crate) struct HeldVm<V> {
    pub live: LiveVm<V>,
    pub capture: Capture,
    /// The deadline the row had running, Unix milliseconds.
    pub running_deadline_ms: i64,
}

/// What a sandbox that is to move here needs of the node.
#[derive(Clone, Debug)]
pub struct InboundNeeds {
    /// The sandbox.
    pub sandbox: SandboxId,
    /// Its size.
    pub size: SandboxDemand,
    /// The provider of each of its live mounts.
    pub mounts: Vec<ProviderName>,
    /// The images of its toolkit mounts.
    pub toolkits: Vec<ToolkitImageRef>,
}

/// Room held for an inbound move.
#[derive(Clone, Copy, Debug)]
struct InboundHold {
    sandbox: SandboxId,
    until: Instant,
}

/// The node's mobility state: held VMs and inbound holds. It lives in memory: a restart ends
/// every held VM (recovery ends a paused row's VMM) and gives every hold back.
pub(crate) struct Mobility<V> {
    held: Mutex<AHashMap<SandboxId, HeldVm<V>>>,
    inbound: Mutex<AHashMap<Uuid, InboundHold>>,
    /// The sandboxes whose pause for a running move goes on, its rounds among it.
    leaving: Mutex<AHashSet<SandboxId>>,
}

/// The pause of one running move, for as long as it goes on.
pub(crate) struct Leaving<'a, V> {
    mobility: &'a Mobility<V>,
    sandbox: SandboxId,
}

impl<V> Drop for Leaving<'_, V> {
    fn drop(&mut self) {
        self.mobility.leaving.lock().remove(&self.sandbox);
    }
}

impl<V> Default for Mobility<V> {
    fn default() -> Self {
        Mobility {
            held: Mutex::new(AHashMap::new()),
            inbound: Mutex::new(AHashMap::new()),
            leaving: Mutex::new(AHashSet::new()),
        }
    }
}

impl<V> Mobility<V> {
    pub(crate) fn hold(&self, sandbox: SandboxId, vm: HeldVm<V>) {
        self.held.lock().insert(sandbox, vm);
    }

    pub(crate) fn take(&self, sandbox: &SandboxId) -> Option<HeldVm<V>> {
        self.held.lock().remove(sandbox)
    }

    pub(crate) fn holds(&self, sandbox: &SandboxId) -> bool {
        self.held.lock().contains_key(sandbox)
    }

    /// `sandbox` is on the move until the answer is dropped.
    pub(crate) fn leave(&self, sandbox: SandboxId) -> Leaving<'_, V> {
        self.leaving.lock().insert(sandbox);
        Leaving {
            mobility: self,
            sandbox,
        }
    }

    /// Whether the pause of a running move of `sandbox` goes on, which holds its lock for as long
    /// as the rounds of its memory take.
    pub(crate) fn is_moving(&self, sandbox: &SandboxId) -> bool {
        self.leaving.lock().contains(sandbox)
    }
}

/// Why a handoff did not move its sandbox, and where the sandbox is: what the migration is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HandoffFailure {
    /// The reason, as a migration names it (`stop_timeout`, `target_failed`, `aborted`, ...).
    pub reason: &'static str,
    /// Where the sandbox is.
    pub outcome: HandoffOutcome,
}

/// Where a handoff that did not move its sandbox left it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandoffOutcome {
    /// The guest runs again on this node.
    RunningOnSource,
    /// The sandbox stays paused on this node with its checkpoint.
    PausedOnSource,
    /// The run ended.
    Ended,
}

/// The rollback a step decided, run once the sandbox's lock is let go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Owed {
    /// Nothing further.
    Nothing,
    /// The checkpoint is restored by a local resume; the migration is told after it.
    Restore { reason: &'static str },
}

/// Captures a running handoff's VM and holds it paused, then seals: the row `paused` with the
/// checkpoint, the archive row with the handoff, the VM filed as held.
pub(crate) fn hold_at_stop<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    pausing: &Arc<SandboxEntry>,
    checkpointing: &OperationDraft,
    run: &PauseRun,
    live: LiveVm<D::Vm>,
) -> Result<Arc<SandboxEntry>> {
    let sandbox = pausing.sandbox_id;
    let operation = run.operation.operation_id;
    let backend = live.backend_id;
    let held = core.driver.checkpoint_held(
        operation,
        &live.vm,
        CaptureRequest {
            dir: &run.staging,
            memory: core.assembly.memory_form(sandbox, live.generation),
            deadline: Instant::now() + core.settings.hook_bound,
        },
    );
    let mut capture = match held {
        Ok(capture) => capture,
        Err(error) => {
            crate::entry::rounds::remove_rounds(&run.directory);
            let disposition = error.disposition();
            let error = EngineError::Driver {
                operation: "checkpoint_held",
                source: error,
                location: snafu::location!(),
            };
            return Err(capture_failed(
                core,
                pausing,
                checkpointing,
                Some(live),
                disposition,
                error,
            )?);
        }
    };
    kp::kp_p3(&operation);
    // The held capture is the rest of the rounds, which the VMM's journal keeps until the
    // commit is decided: its memory is owed as one more generation of their chain. Then their
    // directory has served its purpose. The row names the checkpoint only once the seal is done:
    // until then the step says that it will, or a reconcile takes the encode away.
    let sealing = core.store.begin_sealing(SealingStep {
        sandbox_id: sandbox,
        artifact_id: run.artifact_id,
        directory: run.directory.display().to_string(),
    });
    let owed = crate::entry::rounds::owe_stop(core, run, sandbox, &sealing);
    kp::after_commit(&operation);
    crate::entry::rounds::remove_rounds(&run.directory);
    if let Err(error) = owed {
        // Nothing names the capture yet: the VM ends, and the seal's failure ends the run.
        if let Err((handle, _)) = core.end_vm(operation, live)
            && let Some(live) = handle
        {
            core.live.outlive(live);
        }
        return Err(seal_failed(core, pausing, checkpointing, error)?);
    }
    capture.dir = run.directory.clone();
    let captured = Captured {
        capture: capture.clone(),
        directory: run.directory.clone(),
    };
    if let Err(error) = place(&run.staging, &run.directory) {
        // Nothing names the capture yet: the VM ends, and the seal's failure ends the run.
        if let Err((handle, _)) = core.end_vm(operation, live)
            && let Some(live) = handle
        {
            core.live.outlive(live);
        }
        return Err(seal_failed(core, pausing, checkpointing, error)?);
    }
    let running_deadline_ms = pausing.record.deadline_ms;
    // The seal pauses the row, and a paused row's network goes back to the node: the held run
    // keeps its own, which its guest runs on with where the move does not commit.
    core.network.hold_run(sandbox);
    match seal_pause(core, pausing, run, &captured, Some(backend)) {
        Ok(paused) => {
            core.mobility.hold(
                sandbox,
                HeldVm {
                    live,
                    capture,
                    running_deadline_ms,
                },
            );
            kp::kp_h3(&operation);
            Ok(paused)
        }
        Err(error) => {
            // The seal ended the run: the held VM ends with it.
            if let Err((handle, _)) = core.end_vm(operation, live)
                && let Some(live) = handle
            {
                core.live.outlive(live);
            }
            core.network.held_ended(sandbox);
            Err(error)
        }
    }
}

/// Tells the migration that a running handoff's rounds failed the move before any stop: the
/// guest runs on at the source.
pub(crate) fn tell_rounds_failure<D: Driver + 'static>(
    core: &Core<D>,
    entry: &SandboxEntry,
    run: &PauseRun,
    reason: &'static str,
) {
    let Some(handoff) = run.handoff.as_deref() else {
        return;
    };
    let failure = HandoffFailure {
        reason,
        outcome: HandoffOutcome::RunningOnSource,
    };
    let migration = OperationId::from_uuid(handoff.migration);
    crate::entry::failures::owe_handoff(core, migration, entry.sandbox_id, failure);
}

impl<D: Driver + 'static> Engine<D> {
    /// The source's pause of a handoff. A paused handoff archives the checkpoint the sandbox
    /// holds; a running one stops the guest, captures it and holds the VM paused. Either way
    /// the archive runner commits it. A sandbox in another state is refused.
    pub fn handoff_pause(
        &self,
        sandbox: SandboxId,
        mutation: Mutation,
        handoff: HandoffRecord,
    ) -> Result<SandboxView> {
        let core = &self.core;
        core.check_alive()?;
        if !core.archives.available() {
            return Err(EngineError::Unsupported {
                what: "a handoff needs a control plane to commit to".into(),
                location: snafu::location!(),
            });
        }
        let plan = crate::entry::archive::ArchivePlan {
            owner: crate::entry::archive::ArchiveOwner::Handoff,
            delay_secs: 0,
        };
        if handoff.running {
            let entry = live_row(core, sandbox)?;
            if entry.state == NodeState::Paused || entry.state == NodeState::Archiving {
                let held = self.handoff_of(&sandbox)?;
                if held.is_some_and(|held| held.migration == handoff.migration) {
                    // A redelivery of the pause after its seal answers the paused row. Another
                    // migration's plan was not taken, and is told so.
                    return Ok(self.view(entry));
                }
                return Err(EngineError::conflict(sandbox, entry.state, "handoff"));
            }
            return self.pause_handoff(sandbox, mutation, plan, Box::new(handoff));
        }
        let _lock = core.lock(sandbox, crate::engine::Access::Mutate)?;
        let entry = live_row(core, sandbox)?;
        if !matches!(entry.state, NodeState::Paused | NodeState::Archiving) {
            return Err(EngineError::conflict(sandbox, entry.state, "handoff"));
        }
        let Some(snapshot) = entry.record.snapshot.clone() else {
            return Err(EngineError::conflict(sandbox, entry.state, "handoff"));
        };
        let moved = agentrun_mounts::CaptureKind::PausedMove;
        crate::entry::versioned::keeps_the_disk(&entry, moved, false)?;
        if let Err(reason) = core.mounts.capturable(sandbox, moved) {
            return crate::error::NotCapturableSnafu { sandbox, reason }.fail();
        }
        crate::entry::pause::check_portable(&snapshot, "a move")?;
        let existing = self.archive_stage(&sandbox)?;
        match existing {
            Some((_, Some(record))) if record.migration == handoff.migration => {
                return Ok(self.view(entry));
            }
            Some((crate::entry::archive::ArchiveStage::Due, None)) | None => {}
            Some(_) => {
                return Err(EngineError::ArchiveSettling {
                    sandbox,
                    reason: "an archive of the sandbox is in flight".to_owned(),
                    location: snafu::location!(),
                });
            }
        }
        crate::entry::capture_mounts::stores_hold(core, sandbox)?;
        let mut handoff = handoff;
        handoff.stopped_at_ms = core.now_ms();
        let row = crate::entry::archive::archive_row(
            sandbox,
            snapshot.artifact_id,
            mutation.operation_id,
            entry.record.tenancy.0,
            plan,
            Some(handoff),
            core.now_ms(),
        )?;
        core.check_alive()?;
        kp::before_commit(&mutation.operation_id);
        core.store
            .node()
            .write(WriterUse::StepRecords, |txn| txn.put_archive(&row))
            .context(StoreSnafu)?;
        kp::after_commit(&mutation.operation_id);
        core.archive_tasks.sealed(&row, core.now_ms());
        Ok(self.view(entry))
    }

    fn pause_handoff(
        &self,
        sandbox: SandboxId,
        mutation: Mutation,
        plan: crate::entry::archive::ArchivePlan,
        handoff: Box<HandoffRecord>,
    ) -> Result<SandboxView> {
        let core = &self.core;
        let _lock = core.lock(sandbox, crate::engine::Access::Mutate)?;
        if let Some(entry) = core.operation(&sandbox, &mutation.operation_id)? {
            if entry.record.digest != Some(mutation.digest) {
                return Err(EngineError::IdempotencyConflict {
                    operation: mutation.operation_id,
                    location: snafu::location!(),
                });
            }
            crate::engine::replay(&entry)?;
            let row = live_row(core, sandbox)?;
            return Ok(self.view(row));
        }
        let entry = live_row(core, sandbox)?;
        crate::entry::check_accepts(&entry, crate::entry::Command::Pause)?;
        let run = crate::entry::pause::prepare_pause(
            core,
            &entry,
            agentrun_mounts::CaptureKind::RunningMove,
            mutation.operation_id,
            Some(mutation.digest),
            false,
            None,
            false,
            Some(plan),
            Some(handoff),
        )?;
        let journaled = core.journal(WriterUse::Step, &run.operation, None)?;
        if journaled.is_replay() {
            crate::engine::replay(journaled.entry())?;
        }
        kp::kp_p1(&mutation.operation_id);
        let _leaving = core.mobility.leave(sandbox);
        let paused = crate::entry::pause::run_pause(core, &entry, &run)?;
        Ok(self.view(paused))
    }

    /// Whether a handoff of `sandbox` is undecided on this node.
    pub fn handoff_of(&self, sandbox: &SandboxId) -> Result<Option<HandoffRecord>> {
        Ok(self
            .archive_stage(sandbox)?
            .and_then(|(_, handoff)| handoff))
    }

    /// The node's wall clock, Unix milliseconds.
    pub fn now_ms(&self) -> i64 {
        self.core.now_ms()
    }

    /// Whether the node holds `sandbox`'s VM paused at a handoff's stop.
    pub fn holds_vm(&self, sandbox: &SandboxId) -> bool {
        self.core.mobility.holds(sandbox)
    }

    /// The committed handoff's end on the source: the held VM ends (its exit gives back what
    /// it kept charged).
    pub(crate) fn end_held(&self, sandbox: &SandboxId, operation: OperationId) {
        let core = &self.core;
        if let Some(held) = core.mobility.take(sandbox) {
            self.end_held_vm(*sandbox, held, operation);
        }
    }

    /// Runs a held VM again after a handoff that did not commit, in the order that keeps a
    /// stopped guest from running where it must not: a passed deadline or a row that cannot
    /// run ends it; the VMM takes its pages back; egress, mounts and admission reopen; the row
    /// is `running` again with its deadline, and the charge the seal kept settles. Where no VM
    /// is held, a running handoff restores the checkpoint after the lock is let go.
    pub(crate) fn roll_back(
        &self,
        entry: &Arc<SandboxEntry>,
        handoff: &HandoffRecord,
        reason: &'static str,
    ) -> Result<(Owed, HandoffFailure)> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        let operation = OperationId::new_create();
        let paused = HandoffFailure {
            reason,
            outcome: HandoffOutcome::PausedOnSource,
        };
        if !handoff.running {
            return Ok((Owed::Nothing, paused));
        }
        let Some(held) = core.mobility.take(&sandbox) else {
            return Ok((Owed::Restore { reason }, paused));
        };
        let now = core.now_ms();
        if held.running_deadline_ms > 0 && held.running_deadline_ms <= now {
            self.end_held_vm(sandbox, held, operation);
            return Ok((Owed::Nothing, paused));
        }
        let current = core.row_any(&sandbox)?;
        let Some(current) = current.filter(|row| row.state == NodeState::Paused) else {
            self.end_held_vm(sandbox, held, operation);
            return Ok((
                Owed::Nothing,
                HandoffFailure {
                    reason,
                    outcome: HandoffOutcome::Ended,
                },
            ));
        };
        if let Err(error) = core
            .driver
            .resume_held(operation, &held.live.vm, &held.capture)
        {
            let disposition = error.disposition();
            tracing::warn!(%sandbox, %error, "a held VM did not run again");
            self.end_held_vm(sandbox, held, operation);
            if disposition == Disposition::Indeterminate {
                // The guest may have written the disks its checkpoint shares.
                let mut draft = current.to_draft();
                draft.state = NodeState::Quarantined;
                draft.updated_at_ms = core.now_ms();
                core.commit(&operation, WriterUse::Step, sandbox, Some(draft), &[], None)?;
                return Ok((
                    Owed::Nothing,
                    HandoffFailure {
                        reason,
                        outcome: HandoffOutcome::Ended,
                    },
                ));
            }
            return Ok((Owed::Nothing, paused));
        }
        let backend = held.live.backend_id;
        let generation = held.live.generation;
        if let Err(error) = core.assembly.ran_again(sandbox, generation) {
            // The guest runs; its next capture finds no open writer and is refused.
            tracing::warn!(%sandbox, %error, "no memory writer stands for the next capture");
        }
        let _ = core.network.open_egress(sandbox);
        // The run goes on: another admission forwarding its live mounts' servers, which the
        // guest mounts again with the scratch disks it parked.
        let target = core.target(&current, backend, generation);
        crate::entry::capture_mounts::mount_again(
            core,
            &current,
            target.as_ref(),
            &held.live.vm,
            &operation,
            true,
        );
        if let Some(target) = &target {
            crate::entry::capture_mounts::release(core, target, &operation);
        }
        let artifact = current.record.snapshot.as_ref().map(|s| s.artifact_id);
        let mut running = current.to_draft();
        running.state = NodeState::Running;
        running.updated_at_ms = core.now_ms();
        running.record.backend_id = Some(backend);
        running.record.deadline_ms = held.running_deadline_ms;
        running.record.snapshot = None;
        // The room the seal kept charged to the held VMM is the run's again, with no check a
        // new run would meet (the fence of a draining node refuses those, not this one) and no
        // moment at which another start could take it.
        let settles = core.with_book(|book| book.runs_again(sandbox, backend, &running.record));
        let committed = core.commit(
            &operation,
            WriterUse::Step,
            sandbox,
            Some(running),
            &[],
            settles,
        )?;
        core.live.file(sandbox, held.live);
        core.network.held_runs_on(sandbox);
        // The SDK daemon is watched again: a watch the hold outlasted was forgotten while the row
        // was paused, and a new one stands over any that held on.
        if let Some(committed) = &committed {
            crate::envd::after_running(core, committed, None);
        }
        // Only then the checkpoint's record goes; a failure is left to the sweep.
        if let Some(artifact) = artifact
            && let Err(error) = core
                .store
                .node()
                .write(WriterUse::StepRecords, |txn| txn.delete_artifact(&artifact))
        {
            tracing::debug!(%sandbox, %error, "a rolled-back checkpoint's record stays for the sweep");
        }
        Ok((
            Owed::Nothing,
            HandoffFailure {
                reason,
                outcome: HandoffOutcome::RunningOnSource,
            },
        ))
    }

    /// Ends a held VM and gives back the network its run kept. A VM that did not end is ended
    /// again when it exits, and what it was lent goes back after it.
    fn end_held_vm(&self, sandbox: SandboxId, held: HeldVm<D::Vm>, operation: OperationId) {
        let core = &self.core;
        if let Err((handle, error)) = core.end_vm(operation, held.live) {
            tracing::warn!(%sandbox, %error, "a held VM did not end");
            if let Some(live) = handle {
                core.live.outlive(live);
            }
        }
        core.network.held_ended(sandbox);
    }

    /// The restore a rollback owes where no VM is held: a local resume of the checkpoint.
    /// Answers where the sandbox is.
    pub(crate) fn restore_after_rollback(&self, sandbox: SandboxId) -> HandoffOutcome {
        let operation = OperationId::new_create();
        let mutation = Mutation {
            operation_id: operation,
            digest: SemanticDigest::of_bytes(operation.to_string().as_bytes()),
            run: None,
        };
        match self.resume(sandbox, mutation) {
            Ok(view) if view.state() == NodeState::Running => HandoffOutcome::RunningOnSource,
            Ok(_) => HandoffOutcome::PausedOnSource,
            Err(error) => {
                tracing::warn!(%sandbox, %error, "a rolled-back handoff's checkpoint did not restore");
                HandoffOutcome::PausedOnSource
            }
        }
    }

    // ---- the target

    /// Holds the room of an inbound move under its migration until `ceiling` passes: the
    /// guest's full charge as an offer of the ledger, and a place at the server of each of its
    /// live mounts. Answers whether the hold was there already. A draining node, one where the
    /// guest does not fit and one that cannot serve its mounts refuse.
    pub fn hold_inbound(
        &self,
        migration: Uuid,
        needs: &InboundNeeds,
        ceiling: Duration,
    ) -> Result<bool> {
        let core = &self.core;
        if core.fence.has(crate::engine::FenceReason::Drain) {
            return Err(EngineError::refused(Refusal::new(
                RefusalCode::NodeDraining,
                "the node is draining",
            )));
        }
        let mut inbound = core.mobility.inbound.lock();
        if inbound.contains_key(&migration) {
            return Ok(true);
        }
        let sandbox = needs.sandbox;
        if !needs.toolkits.is_empty() && core.network.gateway().is_none() {
            return Err(EngineError::refused(Refusal::new(
                RefusalCode::NodeInfeasible,
                "the node has no open native network, which a toolkit mount needs",
            )));
        }
        core.mounts
            .await_live(sandbox, &needs.mounts)
            .map_err(|refusal| mount_refusal(sandbox, refusal))?;
        let conditions = core.conditions();
        let operation = OperationId::from_uuid(migration);
        let reserved = core.with_book(|book| {
            let room = book.charge_demand(&needs.size, ChargedState::Running);
            book.reserve_offer(operation, room, conditions)
        });
        if let Err(refusal) = reserved {
            core.mounts.end_awaited(sandbox);
            return Err(EngineError::refused(refusal));
        }
        inbound.insert(
            migration,
            InboundHold {
                sandbox,
                until: Instant::now() + ceiling,
            },
        );
        drop(inbound);
        kp::kp_h1(&operation);
        Ok(false)
    }

    /// Gives back the room of an inbound move; answers whether a hold was there.
    pub fn release_inbound(&self, migration: Uuid) -> bool {
        let core = &self.core;
        let mut inbound = core.mobility.inbound.lock();
        let held = inbound.remove(&migration);
        if let Some(hold) = held {
            self.end_inbound(&inbound, migration, hold);
        }
        held.is_some()
    }

    /// Gives back what `hold` kept, which is out of `inbound` by now.
    fn end_inbound(
        &self,
        inbound: &AHashMap<Uuid, InboundHold>,
        migration: Uuid,
        hold: InboundHold,
    ) {
        let core = &self.core;
        core.with_book(|book| book.release_offer(&OperationId::from_uuid(migration)));
        // A later move of the sandbox holds its places as its own.
        if !inbound.values().any(|other| other.sandbox == hold.sandbox) {
            core.mounts.end_awaited(hold.sandbox);
        }
    }

    /// The restore of the migration's guest took the held room for its own.
    pub(super) fn take_inbound(&self, migration: Uuid) {
        let held = self.core.mobility.inbound.lock().remove(&migration);
        if let Some(hold) = held {
            // Those of its mounts are its own since it was admitted; none is left behind.
            self.core.mounts.end_awaited(hold.sandbox);
        }
    }

    /// Whether the node holds room for the migration.
    pub fn holds_inbound(&self, migration: Uuid) -> bool {
        self.core.mobility.inbound.lock().contains_key(&migration)
    }

    /// Ends every inbound hold past its ceiling, or every one while the node drains. Answers
    /// how many ended.
    pub(crate) fn sweep_inbound(&self) -> usize {
        let core = &self.core;
        let draining = core.fence.has(crate::engine::FenceReason::Drain);
        let now = Instant::now();
        let mut inbound = core.mobility.inbound.lock();
        let ended: Vec<(Uuid, InboundHold)> = inbound
            .iter()
            .filter(|(_, hold)| draining || hold.until <= now)
            .map(|(id, hold)| (*id, *hold))
            .collect();
        for (migration, hold) in &ended {
            inbound.remove(migration);
            self.end_inbound(&inbound, *migration, *hold);
        }
        ended.len()
    }

    /// The inbound holds the node keeps.
    pub fn inbound_holds(&self) -> usize {
        self.core.mobility.inbound.lock().len()
    }
}

#[cfg(test)]
#[path = "handoff.test.rs"]
mod tests;
