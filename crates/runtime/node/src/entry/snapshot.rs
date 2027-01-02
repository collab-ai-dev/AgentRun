//! Snapshot: an online capture, a fork source with no children. The guest keeps running and
//! keeps its data plane. The seal commits the checkpoint in the node database, then `running`
//! and the operation in the shard; the answer is final there.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_error::Disposition;
use agentrun_identity::{ArtifactId, ArtifactPurpose, OperationId, SandboxId};
use agentrun_mounts::CaptureKind;
use agentrun_node_store::{NodeState, OperationDraft, OperationPhase, SandboxEntry, WriterUse};
use agentrun_vmm_driver::{CaptureRequest, Driver};

use crate::engine::{
    Access, Core, Engine, ErrorRecord, OperationRequest, SNAPSHOT_KIND, advance, applied, begin,
    failed, replay,
};
use crate::entry::capture::{
    Captured, capture_dirs, checkpoint_record, place, prepare_staging, record_checkpoint,
};
use crate::entry::pause::{before_checkpoint, capture_failed, goes_on, hook_bound, never_stopped};
use crate::entry::{
    Command, Mutation, SnapshotOutcome, SnapshotRequest, check_accepts, check_run, live_row,
};
use crate::error::{EngineError, NotCapturableSnafu, Result};
use crate::kp;
use crate::subsystems::{Cut, GuestTarget};

/// A snapshot to run: what its journal entry keeps.
#[derive(Clone, Debug)]
pub(crate) struct SnapshotRun {
    pub operation: OperationDraft,
    pub artifact_id: ArtifactId,
    pub directory: PathBuf,
    pub staging: PathBuf,
    /// How long its guest may take to prepare; none where it is not asked to.
    pub hook_wait: Option<Duration>,
}

impl SnapshotRun {
    /// The snapshot a journal entry keeps.
    pub(crate) fn of(operation: &agentrun_node_store::OperationEntry) -> Result<SnapshotRun> {
        match OperationRequest::of(operation)? {
            OperationRequest::ForkSource {
                artifact_id,
                directory,
                hook_wait_ms,
                ..
            } => {
                let directory = PathBuf::from(directory);
                Ok(SnapshotRun {
                    operation: operation.to_draft(),
                    artifact_id,
                    staging: crate::entry::pause::staging_of(&directory),
                    directory,
                    hook_wait: hook_wait_ms.map(Duration::from_millis),
                })
            }
            _ => Err(EngineError::ambiguous(format!(
                "operation {} is not a fork source",
                operation.operation_id
            ))),
        }
    }
}

fn artifact_of(answer: Option<serde_json::Value>) -> Option<ArtifactId> {
    answer
        .as_ref()
        .and_then(|value| value.get("artifact_id"))
        .and_then(serde_json::Value::as_str)
        .and_then(|text| ArtifactId::parse(text).ok())
}

impl<D: Driver + 'static> Engine<D> {
    /// Captures a running sandbox online; it runs on.
    pub fn snapshot(
        &self,
        sandbox: SandboxId,
        request: SnapshotRequest,
    ) -> Result<SnapshotOutcome> {
        self.trimmed_snapshot(sandbox, request, CaptureKind::Snapshot, None)
    }

    /// The source of a fork: a snapshot, refused where the live mounts forbid a fork, and once
    /// `not_after_ms` (Unix milliseconds) passed: nobody waits for it then, and its guest is asked
    /// nothing.
    pub fn fork_source(
        &self,
        sandbox: SandboxId,
        request: SnapshotRequest,
        not_after_ms: Option<i64>,
    ) -> Result<SnapshotOutcome> {
        self.trimmed_snapshot(sandbox, request, CaptureKind::Fork, not_after_ms)
    }

    /// Refuses a fork source of `sandbox` that would be refused now, without its lock and without
    /// a word to its guest. What holds the lock may change the row: it is checked under the lock
    /// then, and so is all of this again.
    pub fn check_fork_source(&self, sandbox: SandboxId, mutation: &Mutation) -> Result<()> {
        let core = &self.core;
        core.check_alive()?;
        if self.has_operation(sandbox, mutation.operation_id)? {
            return Ok(());
        }
        let entry = live_row(core, sandbox)?;
        if core.locks.is_held(&sandbox) {
            return Ok(());
        }
        self.check_capture(&entry, mutation, CaptureKind::Fork)
    }

    /// Whether the journal of `sandbox` has `operation`.
    pub fn has_operation(&self, sandbox: SandboxId, operation: OperationId) -> Result<bool> {
        Ok(self.core.operation(&sandbox, &operation)?.is_some())
    }

    /// Whether the run of `entry` can be captured online now.
    fn check_capture(
        &self,
        entry: &SandboxEntry,
        mutation: &Mutation,
        capture: CaptureKind,
    ) -> Result<()> {
        let core = &self.core;
        let sandbox = entry.sandbox_id;
        check_accepts(core, entry, Command::Snapshot)?;
        check_run(entry, mutation.run)?;
        crate::entry::versioned::keeps_the_disk(entry, capture, false)?;
        core.admit_capture_disk("a snapshot", sandbox, entry.record.execution_generation)?;
        match core.mounts.capturable(sandbox, capture) {
            Ok(()) => Ok(()),
            Err(reason) => NotCapturableSnafu { sandbox, reason }.fail(),
        }
    }

    fn trimmed_snapshot(
        &self,
        sandbox: SandboxId,
        request: SnapshotRequest,
        capture: CaptureKind,
        not_after_ms: Option<i64>,
    ) -> Result<SnapshotOutcome> {
        self.core.check_alive()?;
        self.still_awaited(not_after_ms)?;
        // The guest trims its disks before the lock: the capture holds none of what it deleted.
        crate::entry::trim::trim_before_capture(&self.core, sandbox, request.mutation.operation_id);
        self.snapshot_as(sandbox, request, None, true, capture, not_after_ms)
    }

    /// Refuses a capture whose `not_after_ms` passed.
    fn still_awaited(&self, not_after_ms: Option<i64>) -> Result<()> {
        if not_after_ms.is_some_and(|not_after| self.core.now_ms() > not_after) {
            return Err(EngineError::refused(agentrun_launch::Refusal::new(
                agentrun_launch::RefusalCode::RequestDeadlineExceeded,
                "the capture's not_after passed before it began",
            )));
        }
        Ok(())
    }

    /// The startup checkpoint of a version that carries its source's memory: the running source
    /// captured as `artifact` with its disks, once its guest discarded every block it had freed
    /// and prepared for the checkpoint, as for any other: a hook that aborts it fails this.
    /// Whoever may create from `version` reads those disks block for block. Answers too whether
    /// the guest swept all of them before `deadline`; what it did not is in the checkpoint, and a
    /// version that every tenant may create from is refused for it, with nothing captured.
    pub fn snapshot_source(
        &self,
        sandbox: SandboxId,
        mut request: SnapshotRequest,
        artifact: ArtifactId,
        version: ArtifactId,
        deadline: std::time::Instant,
    ) -> Result<(SnapshotOutcome, bool)> {
        self.core.check_alive()?;
        let operation = request.mutation.operation_id;
        // The sweep leaves the hook its time, and at least half of what there is.
        let left = deadline.saturating_duration_since(Instant::now());
        let of_hook = self.core.settings.hook_bound + crate::settings::HOOK_ANSWER_MARGIN;
        let until = deadline - of_hook.min(left / 2);
        let swept = crate::entry::trim::sweep_before_capture(&self.core, sandbox, operation, until);
        if !swept && version.is_published() {
            return Err(EngineError::Unsupported {
                what: "a published template with its source's memory from a sandbox whose guest did \
                       not discard every block it freed: its disk may hold deleted files, and every \
                       tenant could read them"
                    .to_owned(),
                location: snafu::location!(),
            });
        }
        let hook = crate::restore::hook_wait(self.core.settings.hook_bound, deadline)
            .ok_or_else(|| crate::entry::create::out_of_time(sandbox))?;
        let asked = (request.hook_timeout_ms).map_or(hook, Duration::from_millis);
        request.hook_timeout_ms = u64::try_from(asked.min(hook).as_millis()).ok();
        let capture = CaptureKind::TemplatePublication;
        let captured = self.snapshot_as(sandbox, request, Some(artifact), true, capture, None)?;
        Ok((captured, swept))
    }

    /// An online capture named `artifact` where one is given (a replica round's recovery
    /// checkpoint), running the guest's hooks only where `hooks` says. The live mounts' policy
    /// allows or refuses it as a `capture`. Past `not_after_ms` it captures nothing.
    pub(crate) fn snapshot_as(
        &self,
        sandbox: SandboxId,
        request: SnapshotRequest,
        artifact: Option<ArtifactId>,
        hooks: bool,
        capture: CaptureKind,
        not_after_ms: Option<i64>,
    ) -> Result<SnapshotOutcome> {
        let core = &self.core;
        core.check_alive()?;
        let _lock = core.lock(sandbox, Access::Mutate)?;
        let mutation = request.mutation;
        if let Some(entry) = core.operation(&sandbox, &mutation.operation_id)? {
            if entry.record.digest != Some(mutation.digest) {
                return Err(EngineError::IdempotencyConflict {
                    operation: mutation.operation_id,
                    location: snafu::location!(),
                });
            }
            let answer = replay(&entry)?;
            let artifact_id = artifact_of(answer)
                .ok_or_else(|| EngineError::ambiguous("a sealed snapshot names no artifact"))?;
            return Ok(SnapshotOutcome {
                artifact_id,
                sandbox: self.view(live_row(core, sandbox)?),
            });
        }
        self.still_awaited(not_after_ms)?;
        let entry = live_row(core, sandbox)?;
        self.check_capture(&entry, &mutation, capture)?;
        let Some((backend, generation)) = core.live.filed(&sandbox) else {
            return Err(EngineError::recovering(format!(
                "sandbox {sandbox}: the node does not hold its VM"
            )));
        };
        let target = core
            .target(&entry, backend, generation)
            .ok_or_else(|| EngineError::invalid("a running row names no execution"))?;
        let hook_wait = (hooks && entry.record.before_checkpoint)
            .then(|| hook_bound(core, request.hook_timeout_ms, false))
            .filter(|bound| !bound.is_zero());
        let artifact_id = artifact.unwrap_or_else(|| {
            ArtifactId::of_operation(
                false,
                sandbox.tenant(),
                mutation.operation_id,
                ArtifactPurpose::ForkSource,
            )
        });
        let (directory, staging) =
            capture_dirs(core, sandbox, generation, backend, mutation.operation_id);
        let request = OperationRequest::ForkSource {
            artifact_id,
            directory: directory.display().to_string(),
            child_plan: None,
            hook_wait_ms: hook_wait.and_then(|wait| u64::try_from(wait.as_millis()).ok()),
        };
        let run = SnapshotRun {
            operation: begin(
                mutation.operation_id,
                sandbox,
                &request,
                Some(mutation.digest),
            )?,
            artifact_id,
            directory,
            staging,
            hook_wait,
        };
        if hook_wait.is_some() {
            // Before its guest is asked: a process that starts after this one ended finds that the
            // application prepared, and goes on from there.
            let journaled = core.journal(WriterUse::Step, &run.operation, None)?;
            if journaled.is_replay() {
                replay(journaled.entry())?;
            }
        }
        let running = snapshot_running(core, &entry, &target, &run)?;
        Ok(SnapshotOutcome {
            artifact_id,
            sandbox: self.view(running),
        })
    }
}

/// A snapshot of a `running` row, under the caller's lock: its guest prepares where the run says
/// so, the row says `snapshotting`, and the capture is taken and sealed. Answers the row,
/// `running` again. A guest that prepared is told that it runs on, whatever came of the capture,
/// and nobody waits for that.
pub(crate) fn snapshot_running<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    entry: &Arc<SandboxEntry>,
    target: &GuestTarget,
    run: &SnapshotRun,
) -> Result<Arc<SandboxEntry>> {
    let sandbox = entry.sandbox_id;
    let operation = run.operation.operation_id;
    let prepared = match run.hook_wait {
        Some(bound) => before_checkpoint(core, entry, target, operation, bound)
            .map_err(|abort| abort.into_error(sandbox)),
        None => Ok(()),
    };
    let mut row = entry.to_draft();
    row.state = NodeState::Snapshotting;
    row.updated_at_ms = core.now_ms();
    let checkpointing = advance(&run.operation, OperationPhase::Checkpointing);
    let begun = prepared
        // The capture starts the record of written pages again: until its seal, no handoff
        // round knows what the guest's memory lies over.
        .and_then(|()| crate::entry::memory_start::capturing(&mut row.record, run.artifact_id))
        .and_then(|()| {
            let operations = std::slice::from_ref(&checkpointing);
            core.commit(
                &operation,
                WriterUse::Step,
                sandbox,
                Some(row),
                operations,
                None,
            )
        })
        .and_then(|row| {
            row.ok_or_else(|| EngineError::invalid("a snapshotting commit wrote no row"))
        });
    let captured = match begun {
        Ok(snapshotting) => {
            let run = SnapshotRun {
                operation: checkpointing,
                ..run.clone()
            };
            run_snapshot(core, &snapshotting, &run)
        }
        Err(error) => {
            // Only one whose guest was asked is in the journal yet.
            if run.hook_wait.is_some()
                && let Err(refused) = never_stopped(core, entry, &run.operation, &error)
            {
                tracing::warn!(%sandbox, error = %refused, "the end of a snapshot that was not taken is not written");
            }
            Err(error)
        }
    };
    if run.hook_wait.is_some() {
        goes_on(core, target, operation);
    }
    captured
}

/// Steps 4 and 5 of a snapshot of a `snapshotting` row, under the caller's lock: the online
/// capture and the seal. Answers the row, `running` again.
pub(crate) fn run_snapshot<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    snapshotting: &Arc<SandboxEntry>,
    run: &SnapshotRun,
) -> Result<Arc<SandboxEntry>> {
    let sandbox = snapshotting.sandbox_id;
    let operation: OperationId = run.operation.operation_id;
    let Some(live) = core.live.take(&sandbox) else {
        return Err(EngineError::recovering(format!(
            "sandbox {sandbox}: the node does not hold its VM"
        )));
    };
    // Before anything is asked of the guest: a disk with no room for a directory costs it nothing.
    if let Err(error) = prepare_staging(&run.staging) {
        return Err(capture_failed(
            core,
            snapshotting,
            &run.operation,
            Some(live),
            Disposition::NotApplied,
            error,
        )?);
    }
    // The guest runs on: its live mounts' servers stay, and it unmounts them, and the scratch
    // disks a fork's children do not carry, for the capture alone.
    let target = core.target(snapshotting, live.backend_id, live.generation);
    let held = crate::entry::capture_mounts::hold_sessions(core, sandbox, Cut::Source);
    let unmounted = match &target {
        Some(target) => {
            crate::entry::capture_mounts::unmount(core, target, &live.vm, &operation, Cut::Source)
        }
        None => Ok(()),
    };
    if let Err(error) = unmounted {
        // Refused before the capture: the guest runs on, unless a live filesystem's detach was
        // not rolled back.
        let disposition = crate::entry::capture_mounts::disposition_of(&error);
        return Err(capture_failed(
            core,
            snapshotting,
            &run.operation,
            Some(live),
            disposition,
            error,
        )?);
    }
    kp::kp_s1(&operation);
    let discards = core.assembly.memory_discards(sandbox, live.generation);
    let captured = core.driver.snapshot(
        operation,
        &live.vm,
        CaptureRequest {
            dir: &run.staging,
            memory: core.assembly.memory_form(sandbox, live.generation),
            discards: discards.as_deref(),
            deadline: Instant::now() + core.settings.hook_bound,
        },
    );
    crate::entry::capture_mounts::mount_again(
        core,
        snapshotting,
        target.as_ref(),
        &live.vm,
        &operation,
        false,
    );
    drop(held);
    let capture = match captured {
        Ok(capture) => {
            kp::kp_s2(&operation);
            core.file(sandbox, live);
            capture
        }
        Err(error) => {
            let disposition = error.disposition();
            let error = EngineError::Driver {
                operation: "snapshot",
                source: error,
                location: snafu::location!(),
            };
            let handle = (disposition != Disposition::Gone).then_some(live);
            return Err(capture_failed(
                core,
                snapshotting,
                &run.operation,
                handle,
                disposition,
                error,
            )?);
        }
    };
    if let Err(error) = place(&run.staging, &run.directory) {
        return Err(snapshot_seal_failed(
            core,
            snapshotting,
            &run.operation,
            error,
        )?);
    }
    let mut capture = capture;
    capture.dir = run.directory.clone();
    // Any snapshot may be a fork's source: it keeps no scratch disk's data.
    capture.drops_scratch = true;
    let captured = Captured {
        capture,
        directory: run.directory.clone(),
        format: core.driver.restore_format_key(),
        stopped: None,
    };
    seal_snapshot(core, snapshotting, run, &captured)
}

/// The seal of a snapshot: the node database records the checkpoint, then the shard commits
/// `running` and the operation. A preparation that fails leaves the sandbox running and the
/// operation failed; its files are named by no row and the sweep removes them.
pub(crate) fn seal_snapshot<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    snapshotting: &Arc<SandboxEntry>,
    run: &SnapshotRun,
    captured: &Captured,
) -> Result<Arc<SandboxEntry>> {
    let sandbox = snapshotting.sandbox_id;
    let operation = run.operation.operation_id;
    let sealed = (core.assembly.seal(sandbox, &captured.capture))
        .map_err(|error| Core::<D>::subsystem("start assembly", "retain a capture's disks", error))
        .and_then(|chain| {
            let policies = core.policies.as_ref();
            checkpoint_record(snapshotting, policies, operation, captured, chain)
        });
    let mut record = match sealed {
        Ok(record) => record,
        Err(error) => {
            return Err(snapshot_seal_failed(
                core,
                snapshotting,
                &run.operation,
                error,
            )?);
        }
    };
    if snapshotting.record.role == Some(agentrun_node_store::SandboxRole::Build) {
        // What starts from it maps its memory.
        record.memory_base = Some(run.artifact_id);
    }
    let sealing = match record_checkpoint(core, run.artifact_id, SNAPSHOT_KIND, &record, &operation)
    {
        Ok(guard) => guard,
        Err(error) => {
            return Err(snapshot_seal_failed(
                core,
                snapshotting,
                &run.operation,
                error,
            )?);
        }
    };
    let now = core.now_ms();
    let mut running = snapshotting.to_draft();
    running.state = NodeState::Running;
    running.updated_at_ms = now;
    let noted = crate::entry::memory_start::captured(&mut running.record, run.artifact_id);
    if let Err(error) = noted {
        return Err(snapshot_seal_failed(
            core,
            snapshotting,
            &run.operation,
            error,
        )?);
    }
    let done = applied(
        &run.operation,
        Some(serde_json::json!({ "artifact_id": run.artifact_id.to_string() })),
        now,
    );
    let committed = core.commit(
        &operation,
        WriterUse::Seal,
        sandbox,
        Some(running),
        &[done],
        None,
    );
    drop(sealing);
    committed?.ok_or_else(|| EngineError::invalid("a seal wrote no row"))
}

fn snapshot_seal_failed<D: Driver + 'static>(
    core: &Core<D>,
    snapshotting: &Arc<SandboxEntry>,
    operation: &OperationDraft,
    error: EngineError,
) -> Result<EngineError> {
    let sandbox = snapshotting.sandbox_id;
    let now = core.now_ms();
    let mut running = snapshotting.to_draft();
    running.state = NodeState::Running;
    running.updated_at_ms = now;
    let record = failed(
        operation,
        Disposition::NotApplied,
        &ErrorRecord::of(&error),
        now,
    )?;
    core.commit(
        &operation.operation_id,
        WriterUse::Step,
        sandbox,
        Some(running),
        &[record],
        None,
    )?;
    Ok(error)
}
