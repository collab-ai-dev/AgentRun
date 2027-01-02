//! Local resume: a restore of the sandbox's own checkpoint on this node under a new execution.
//!
//! The restore is planned before anything is written; the `resuming` commit admits what the
//! resume adds to the row's charge and journals the operation; the VM is restored, its guest
//! answers, gets its mounts and runs its `after_restore` hook, and its application is replaced
//! where the request says so; the `running` commit decides the step. A resume that fails where the node proves no
//! VM of it runs leaves the row `paused` on the same checkpoint; one whose VM may run is
//! quarantined. A failed resume never deletes its checkpoint.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_domain::Size;
use agentrun_error::Disposition;
use agentrun_identity::{ExecutionId, OperationId, SandboxId};
use agentrun_launch::StartKind as PlanStart;
use agentrun_node_store::{
    NodeState, OperationDraft, OperationEntry, OperationPhase, SandboxEntry, WriterUse,
};
use agentrun_vmm_driver::Driver;

use crate::engine::{
    Access, AttemptGuard, Core, Engine, ErrorRecord, Intent, LiveVm, OperationRequest, StartGuard,
    advance, applied, begin, failed, next_generation, replay, section, timing,
};
use crate::entry::admit::close_admission;
use crate::entry::memory_start::MemoryStart;
use crate::entry::resume_mounts::{self, Resumed};
use crate::entry::{
    Command, Mutation, NO_DEADLINE, SandboxView, check_accepts, check_run, live_row,
    running_deadline,
};
use crate::error::{EngineError, Result};
use crate::kp;
use crate::metrics::{OperationLabel, PhaseLabel, Timeline};
use crate::restore::{RestoreFailure, RestoreInput, describe, end_after_failure, restore_vm};
use crate::subsystems::GuestTarget;

/// The restore of a sandbox's own checkpoint into a new run: a resume, a rollback, and their
/// recovery all run it. The row is `resuming` or `rolling_back`, at the generation the new VM's
/// claim names.
pub(crate) struct OwnRestore<'a> {
    pub row: &'a Arc<SandboxEntry>,
    pub operation: &'a OperationDraft,
    pub directory: PathBuf,
    pub execution: ExecutionId,
    /// Whether the application is replaced once `after_restore` passed.
    pub restarts: bool,
    /// The attempt that a kill, or the end of the process, cancels.
    pub attempt: &'a AttemptGuard,
}

/// A local resume that may name a size and replace the template's application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResumeRequest {
    /// The mutation.
    pub mutation: Mutation,
    /// The vCPUs the resumed sandbox runs at; none keeps the paused size's.
    pub vcpus: Option<u32>,
    /// The memory the resumed sandbox runs at, in MiB; none keeps the paused size's.
    pub mem_mib: Option<u64>,
    /// Replace the template's application once `after_restore` passed.
    pub restart_application: bool,
}

/// Who asked for a resume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    /// A caller, whose repeat of an operation is answered what the operation came to.
    ByCaller,
    /// A request that met the sandbox paused.
    ByTraffic,
}

impl ResumeRequest {
    /// A resume at the paused size that keeps the application.
    pub fn plain(mutation: Mutation) -> Self {
        ResumeRequest {
            mutation,
            vcpus: None,
            mem_mib: None,
            restart_application: false,
        }
    }
}

/// Checks the size a resume of a memory checkpoint names against the row's boot shape, writing
/// nothing: answers the size the caller resizes to after the restore, where it differs from the
/// paused one. A vCPU change needs a resizable boot and a count in `1..=vcpus_max`, a memory
/// change a memory resize and at most its maximum (each `409` otherwise); a memory shrink needs
/// `grow_and_shrink` (`409`: a filesystem-only pause resizes down). A grow of one and a shrink of
/// the other is `400`, and so is a size the boot cannot run at (a memory below the one it booted
/// with, or between two steps): the resize after the restore would refuse it with the sandbox
/// running.
pub fn resume_size(
    entry: &SandboxEntry,
    vcpus: Option<u32>,
    mem_mib: Option<u64>,
) -> Result<Option<Size>> {
    if crate::entry::disk_pause::is_cold(entry) {
        // A cold boot runs at the size it names: nothing is resized after.
        return crate::entry::disk_pause::cold_size(entry, vcpus, mem_mib).map(|_| None);
    }
    let current = entry.record.size;
    let boot = entry.record.boot_shape;
    let target_vcpus = vcpus.unwrap_or(current.vcpus());
    let target_mem = mem_mib.unwrap_or(current.mem_mib());
    if target_vcpus == current.vcpus() && target_mem == current.mem_mib() {
        return Ok(None);
    }
    let conflict = |what: &'static str| EngineError::conflict(entry.sandbox_id, entry.state, what);
    if target_vcpus != current.vcpus()
        && (!boot.resizable() || target_vcpus == 0 || target_vcpus > boot.vcpus_max())
    {
        return Err(conflict("a resume to a vCPU count its boot does not hold"));
    }
    if target_mem != current.mem_mib() {
        let Some(resize) = boot.mem_resize() else {
            return Err(conflict("a resume to a memory its boot does not resize to"));
        };
        if target_mem > resize.max_mib() {
            return Err(conflict("a resume to a memory above its boot's maximum"));
        }
        if target_mem < current.mem_mib()
            && resize.mode() != agentrun_domain::MemResizeMode::GrowAndShrink
        {
            return Err(conflict(
                "a memory restore shrinks only a grow_and_shrink boot: pause it filesystem_only",
            ));
        }
    }
    let grows = target_vcpus > current.vcpus() || target_mem > current.mem_mib();
    let shrinks = target_vcpus < current.vcpus() || target_mem < current.mem_mib();
    if grows && shrinks {
        return Err(EngineError::invalid(
            "a resume grows one resource and shrinks the other: send them apart",
        ));
    }
    let size = Size::new(target_vcpus, target_mem)
        .and_then(|size| boot.check(size).map(|()| size))
        .map_err(|error| EngineError::invalid(error.to_string()))?;
    Ok(Some(size))
}

impl<D: Driver + 'static> Engine<D> {
    /// Resumes a paused sandbox from its checkpoint, and where the request says so replaces
    /// its application once `after_restore` passed, before the sandbox is called running: one
    /// whose new application is not ready stays paused. A size the request names is checked before
    /// anything is written; a memory restore runs at the paused size, and the caller resizes it
    /// after ([`resume_size`] names the target).
    pub fn resume_with(&self, sandbox: SandboxId, request: ResumeRequest) -> Result<SandboxView> {
        self.resume_under(sandbox, request, None)
    }

    /// [`Engine::resume_with`], its network bound under `authority`, the tenant's as the caller
    /// knows it; none takes what the node knows.
    pub fn resume_under(
        &self,
        sandbox: SandboxId,
        request: ResumeRequest,
        authority: Option<&agentrun_internal_api::models::NodeNetworkAuthority>,
    ) -> Result<SandboxView> {
        let core = &self.core;
        core.check_alive()?;
        if request.vcpus.is_some() || request.mem_mib.is_some() {
            let entry = live_row(core, sandbox)?;
            // A replay is answered by the resume itself; a fresh request is checked first.
            if core
                .operation(&sandbox, &request.mutation.operation_id)?
                .is_none()
            {
                resume_size(&entry, request.vcpus, request.mem_mib)?;
            }
        }
        // A cold boot launches the application its boot record holds: a restart asked of one
        // that holds none is refused before anything is written, and one that holds it is
        // the boot's own launch.
        if request.restart_application {
            let entry = live_row(core, sandbox)?;
            if crate::entry::disk_pause::is_cold(&entry)
                && core
                    .operation(&sandbox, &request.mutation.operation_id)?
                    .is_none()
                && crate::entry::disk_pause::BootRecord::of(&entry.record)?
                    .and_then(|boot| boot.application)
                    .is_none()
            {
                return Err(EngineError::invalid(
                    "a cold boot restarts no application: its template declares no start",
                ));
            }
        }
        self.resume_sized(sandbox, request, Asked::ByCaller, authority)
    }

    /// Resumes a paused sandbox from its checkpoint.
    pub fn resume(&self, sandbox: SandboxId, mutation: Mutation) -> Result<SandboxView> {
        self.resume_sized(
            sandbox,
            ResumeRequest::plain(mutation),
            Asked::ByCaller,
            None,
        )
    }

    /// Resumes the paused sandbox that a request of its data plane met. Every request of one pause
    /// names one operation, so they join one resume; where that one changed nothing, the next
    /// request begins it again. Refuses a sandbox that only an explicit resume may resume.
    pub fn wake(&self, sandbox: SandboxId, mutation: Mutation) -> Result<SandboxView> {
        self.resume_sized(
            sandbox,
            ResumeRequest::plain(mutation),
            Asked::ByTraffic,
            None,
        )
    }

    /// Resumes a paused sandbox from its checkpoint; a cold boot of a checkpoint of the disks
    /// alone boots at the size the request names. A sandbox that runs already is answered as it
    /// is.
    fn resume_sized(
        &self,
        sandbox: SandboxId,
        request: ResumeRequest,
        asked: Asked,
        authority: Option<&agentrun_internal_api::models::NodeNetworkAuthority>,
    ) -> Result<SandboxView> {
        let core = &self.core;
        core.check_alive()?;
        let mut timeline = timing::timeline(OperationLabel::Resume);
        let resumed = self.resume_timed(sandbox, request, asked, authority, &mut timeline);
        let begun = PhaseLabel::CreatingCommit;
        timing::ended(core, timeline, Some(sandbox), "", begun, &resumed);
        resumed
    }

    fn resume_timed(
        &self,
        sandbox: SandboxId,
        request: ResumeRequest,
        asked: Asked,
        authority: Option<&agentrun_internal_api::models::NodeNetworkAuthority>,
        timeline: &mut Timeline<'_>,
    ) -> Result<SandboxView> {
        let core = &self.core;
        let ResumeRequest {
            mutation,
            vcpus,
            mem_mib,
            restart_application,
        } = request;
        let _lock = core.lock(sandbox, Access::Mutate)?;
        timeline.lap(PhaseLabel::LockWait);
        if let Some(entry) = core.operation(&sandbox, &mutation.operation_id)? {
            if entry.record.digest != Some(mutation.digest) {
                return Err(EngineError::IdempotencyConflict {
                    operation: mutation.operation_id,
                    location: snafu::location!(),
                });
            }
            // The next request of a pause finds the sandbox as the failed one left it: its VM
            // ended, and no route ever named its run.
            if asked == Asked::ByCaller || !changed_nothing(&entry) {
                replay(&entry)?;
                let row = live_row(core, sandbox)?;
                return Ok(self.view(row));
            }
        }
        let entry = live_row(core, sandbox)?;
        check_accepts(core, &entry, Command::Resume)?;
        if entry.state == NodeState::Running {
            // Another's resume was faster, or nobody paused it. Who asked for a new application
            // did not get one. A request goes to whatever run there is.
            if asked == Asked::ByCaller {
                check_run(&entry, mutation.run)?;
            }
            if restart_application {
                let what = "a resume that restarts the application";
                return Err(EngineError::conflict(sandbox, entry.state, what));
            }
            return Ok(self.view(entry));
        }
        // A boot over the disks launches the application itself.
        let restarts = restart_application && !crate::entry::disk_pause::is_cold(&entry);
        // A kill ends the resume from here on, before it waits for the lock.
        let attempt = enter_own(core, &entry, restarts);
        // The refills make way for a resume.
        let _hot = crate::entry::HotWork::begin(core);
        // The archive is settled first, on the node.
        self.settle_archive_for_resume(&entry)?;
        if core.mobility.goes_back(&sandbox) {
            // The guest is here yet, stopped by a move that did not commit: it runs on in the VM
            // it has, or that VM ends before another starts.
            if restart_application {
                self.end_held(&sandbox, mutation.operation_id);
            } else {
                self.go_back_again(sandbox)?;
            }
            let entry = live_row(core, sandbox)?;
            if entry.state == NodeState::Running {
                check_run(&entry, mutation.run)?;
                return Ok(self.view(entry));
            }
        }
        let entry = live_row(core, sandbox)?;
        check_accepts(core, &entry, Command::Resume)?;
        check_run(&entry, mutation.run)?;
        if asked == Asked::ByTraffic {
            traffic_may_resume(&entry)?;
        }
        let Some(snapshot) = entry.record.snapshot.clone() else {
            return Err(EngineError::conflict(sandbox, entry.state, "resume"));
        };
        let directory = PathBuf::from(&snapshot.directory);
        // A handoff's held capture taken after rounds, paused here again by its rollback, holds
        // only the pages written since their last set: its memory is whole only over the chain
        // its publication sealed over the rounds, never from its own file. A fetched closure of
        // one is whole over the device its served record names; one whose fetch laid the chain
        // out whole records an image.
        let served = crate::entry::remote::is_fetched_closure(&directory)
            && crate::entry::create::served_chain(&directory).is_some();
        let over_rounds = !served
            && (self.pending_parent(snapshot.artifact_id)?.is_some()
                || crate::entry::rounds::is_diff_over_rounds(core, &directory));
        // The checkpoint's chain: the one its settled encode installed, else, for a diff over
        // rounds, the one its publication sealed.
        let chain = snapshot
            .memory_chain
            .as_ref()
            .and_then(|section| crate::entry::encode::identity_of(section.value()))
            .or_else(|| {
                over_rounds
                    .then(|| crate::entry::publish::sealed_chain(core, &snapshot.artifact_id))
                    .flatten()
            });
        // A cold boot maps no memory.
        let cold = crate::entry::disk_pause::is_cold(&entry);
        let chain = match chain {
            None if over_rounds && !cold => self.chain_over_rounds(snapshot.artifact_id)?,
            named => named,
        };
        // The plan of the checkpoint's memory: a flat image of its whole chain where the node
        // holds one, leased at once.
        let plan = || {
            core.plan_flat_in(&directory, chain)
                // A held chain over a part whose base was a device: an image of the generations
                // below the part in the device's place.
                .or_else(|| core.plan_under_part(&directory))
        };
        let flat = if cold {
            None
        } else {
            core.plan_and_lease(&plan)?
        };
        // A diff over rounds with no image of its chain would answer zeros for every page it
        // does not hold: the resume is refused before anything is admitted, and retryably, as
        // the build makes the image its chain is wanted for.
        if over_rounds && flat.is_none() && !cold {
            if let Some(chain) = chain {
                core.flat_builds
                    .note_whole(chain, sandbox.tenant(), &directory);
            }
            return Err(EngineError::ArtifactUnavailable {
                what: match chain {
                    Some(chain) => format!(
                        "the memory of checkpoint {} is a diff over its rounds' chain {chain}, \
                         of which this node holds no image yet",
                        snapshot.artifact_id
                    ),
                    None => format!(
                        "the memory of checkpoint {} is a diff over its rounds, whose chain is \
                         not encoded yet",
                        snapshot.artifact_id
                    ),
                },
                location: snafu::location!(),
            });
        }
        let Some(saved) = describe(core, &directory) else {
            return Err(EngineError::conflict(sandbox, entry.state, "resume"));
        };
        // A cold boot checks its size and its boot before anything is written.
        let (size, boot_shape) = if cold {
            crate::entry::disk_pause::cold_size(&entry, vcpus, mem_mib)?
                .unwrap_or((entry.record.size, entry.record.boot_shape))
        } else {
            (entry.record.size, entry.record.boot_shape)
        };
        let generation = next_generation(entry.record.execution_generation)?;
        let request = OperationRequest::Resume {
            artifact_id: snapshot.artifact_id,
            generation: generation.0,
            restart_application: restarts,
        };
        let operation = begin(
            mutation.operation_id,
            sandbox,
            &request,
            Some(mutation.digest),
        )?;
        core.admit_disk("a resume")?;
        if cold {
            crate::entry::disk_pause::DiskCheckpoint::read(&directory)
                .ok_or_else(|| EngineError::conflict(sandbox, entry.state, "resume"))
                .and_then(|checkpoint| crate::entry::disk_pause::check_boot(core, &checkpoint))?;
        }
        // The images its guest reads are there before it runs: one the node lost is fetched.
        self.hold_row_toolkits(&entry)?;
        // Bound before the row changes: a policy the node cannot bind leaves it paused.
        let bound = crate::entry::authority::resumed_network(
            core,
            &mutation.operation_id,
            &entry,
            authority,
        );
        let network = match bound {
            Ok(network) => network,
            Err(error) => {
                return Err(error);
            }
        };
        let start = if cold {
            PlanStart::Boot
        } else {
            PlanStart::Restore
        };
        // What its previous VMM still holds is counted beside what this resume takes: near the
        // node's limits both do not fit.
        let waits = timeline.begin(PhaseLabel::ReleaseWait);
        wait_release(core, sandbox, core.settings.resume_release_wait);
        timeline.end_nested(waits);
        let mut guard = StartGuard::new(core);
        if let Some(leased) = flat {
            guard.hold_flat(leased.lease, leased.image);
        }
        let planned = core
            .plan_launch_of(start, size.mem_mib(), entry.record.network.is_some())
            .and_then(|lease| {
                guard.hold_lease(lease);
                core.reserve_memory(saved.spec().priority, size.mem_mib())
            });
        match planned {
            Ok(reservation) => guard.hold_reservation(reservation),
            Err(refusal) => {
                let error = EngineError::refused(refusal);
                return Err(error);
            }
        }
        if let Err(error) = core.publication.stop(sandbox) {
            tracing::warn!(%sandbox, %error, "a publication of a resumed sandbox did not stop");
        }

        let mut resuming = entry.to_draft();
        resuming.state = NodeState::Resuming;
        resuming.updated_at_ms = core.now_ms();
        resuming.record.execution_generation = generation;
        resuming.record.network = network;
        // A cold boot commits at its size: the charge rises at this commit.
        resuming.record.size = size;
        resuming.record.boot_shape = boot_shape;
        if cold {
            // It boots under this node's template, whichever its last run had.
            resuming.record.cpu_template = core.cpu_templates.pinned.to_string();
        }
        let restoring = advance(&operation, OperationPhase::Restoring);
        timeline.lap(PhaseLabel::Preflight);
        let resuming = match core.commit_admitted(
            &mutation.operation_id,
            WriterUse::Step,
            resuming,
            std::slice::from_ref(&restoring),
        )? {
            Ok(row) => row,
            Err(refusal) => {
                let error = EngineError::refused(refusal);
                if size != entry.record.size {
                    // A cold boot refused after it was prepared keeps the size it named.
                    refuse_resized(core, &entry, &operation, size, boot_shape, &error)?;
                }
                return Err(error);
            }
        };
        timeline.lap(PhaseLabel::CreatingCommit);
        kp::kp_rs2(&mutation.operation_id);
        let restore = OwnRestore {
            row: &resuming,
            operation: &restoring,
            directory,
            execution: ExecutionId::of_local_resume(mutation.operation_id),
            restarts,
            attempt: &attempt,
        };
        let running = restore_own(core, &restore, guard, timeline)?;
        Ok(self.view(running))
    }
}

/// A cold boot at another size refused at its `resuming` commit: the row is written back
/// `paused` at the size the resume named, which it keeps, and the operation `not_applied`.
fn refuse_resized<D: Driver + 'static>(
    core: &Core<D>,
    entry: &Arc<SandboxEntry>,
    operation: &OperationDraft,
    size: Size,
    boot_shape: agentrun_domain::BootShape,
    error: &EngineError,
) -> Result<()> {
    let now = core.now_ms();
    let mut paused = entry.to_draft();
    paused.updated_at_ms = now;
    paused.record.size = size;
    paused.record.boot_shape = boot_shape;
    let record = failed(
        operation,
        Disposition::NotApplied,
        &ErrorRecord::of(error),
        now,
    )?;
    core.commit(
        &operation.operation_id,
        WriterUse::Step,
        entry.sandbox_id,
        Some(paused),
        &[record],
        None,
    )?;
    Ok(())
}

/// Whether an operation ended with the sandbox as it was before it.
fn changed_nothing(operation: &OperationEntry) -> bool {
    operation.record.phase == OperationPhase::Failed
        && operation.record.disposition == Some(Disposition::NotApplied)
}

/// Refuses a resume of a paused sandbox that traffic does not resume: its owner said so, or it
/// would boot from its disks alone.
fn traffic_may_resume(entry: &SandboxEntry) -> Result<()> {
    let why = if !entry.record.lifecycle.auto_resume {
        "its lifecycle does not resume it by itself"
    } else if crate::entry::disk_pause::is_cold(entry) {
        "its checkpoint holds its disks alone"
    } else {
        return Ok(());
    };
    Err(EngineError::OnlyExplicit {
        sandbox: entry.sandbox_id,
        why,
        location: snafu::location!(),
    })
}

/// Waits up to `wait` for the launch of the sandbox's previous VMM to be released: the VMM holds
/// its capacity until it exits. A launch still held after the wait lets the resume go on.
pub(crate) fn wait_release<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    wait: Duration,
) {
    if core.live.filed(&sandbox).is_none()
        && !core.live.wait_released(&sandbox, Instant::now() + wait)
    {
        tracing::info!(%sandbox, "a resume goes on while its previous VMM still exits");
    }
}

/// What the seal of the checkpoint a row stands on retained of its disks.
pub(crate) fn held_chains(
    record: &agentrun_node_store::SandboxRecord,
) -> Option<&serde_json::Value> {
    let snapshot = record.snapshot.as_ref()?;
    snapshot.disk_chain.as_ref().map(|section| section.value())
}

/// Restores the row's checkpoint into its new run and commits `running`; settles a failure. Its
/// stages are laps of `timeline`.
pub(crate) fn restore_own<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    restore: &OwnRestore<'_>,
    guard: StartGuard<'_, D>,
    timeline: &mut Timeline<'_>,
) -> Result<Arc<SandboxEntry>> {
    let row = restore.row;
    let sandbox = row.sandbox_id;
    let operation_id = restore.operation.operation_id;
    let template = row
        .record
        .start
        .template_version
        .clone()
        .unwrap_or_default();
    let _line = (core.guest).hold_line(sandbox, row.record.execution_generation);
    // A checkpoint of the disks alone is booted, not restored.
    if let Some(checkpoint) = crate::entry::disk_pause::DiskCheckpoint::read(&restore.directory) {
        let boot = crate::entry::disk_pause::ColdBoot {
            row,
            operation: operation_id,
            checkpoint: &checkpoint,
            directory: &restore.directory,
            execution: restore.execution,
            patience: restore.attempt.patience(),
        };
        // The application a boot launches finds its volumes there.
        let set_up = |target: &GuestTarget, vm: &D::Vm| {
            resume_mounts::set_up(
                core,
                row,
                &operation_id,
                target,
                vm,
                Resumed::Booted,
                restore.attempt.patience(),
            )
        };
        let booted = match crate::entry::disk_pause::cold_boot_vm(core, &boot, guard, &set_up) {
            Ok(booted) => booted,
            Err(failure) => return Err(settle_own(core, row, restore.operation, failure)?),
        };
        timeline.lap(PhaseLabel::Boot);
        let committed = commit_running(
            core,
            row,
            restore.operation,
            restore.execution,
            booted.live,
            booted.environment,
            Some(MemoryStart::boot()),
            booted.envd,
        );
        timeline.lap(PhaseLabel::RunningCommit);
        return committed;
    }
    let generation = row.record.execution_generation;
    let connected = std::cell::OnceCell::new();
    let connect = || {
        let resumed = Resumed::Restored(None);
        resume_mounts::connect(core, row, operation_id, generation, resumed)
    };
    let input = RestoreInput {
        sandbox,
        tenant: sandbox.tenant(),
        tenancy: row.record.tenancy,
        operation: operation_id,
        checkpoint: &restore.directory,
        disk_chain: held_chains(&row.record),
        template: &template,
        generation: row.record.execution_generation,
        execution: restore.execution,
        deadline: restore.attempt.deadline(),
        cancel: restore.attempt.cancel_flag(),
        // A row that keeps no class takes its checkpoint's, and its limits.
        class: row.record.class,
        limits: row.record.class.map(|_| row.record.limits()),
        part: None,
        artifact: (row.record.snapshot.as_ref()).map(|snapshot| snapshot.artifact_id),
        idle_reclaim: row.record.idle_reclaim,
        admit: &|| connect().map(|given| drop(connected.set(given))),
    };
    let live = match restore_vm(core, &input, guard, timeline) {
        Ok(live) => live,
        Err(failure) => return Err(settle_own(core, row, restore.operation, failure)?),
    };
    let target = core.run_target(
        sandbox,
        row.record.tenancy,
        restore.execution,
        live.backend_id,
        live.generation,
    );
    let given = connected.into_inner().map_or_else(connect, Ok);
    let given = given.and_then(|given| {
        let (hooks, patience) = (Resumed::Restored(live.hooks), restore.attempt.patience());
        given.give(core, &target, &live.vm, hooks, patience)
    });
    if let Err(error) = given {
        let failure = end_after_failure(core, operation_id, live, error);
        return Err(settle_own(core, row, restore.operation, failure)?);
    }
    if restore.restarts
        && let Err(error) = replace_application(core, &target, operation_id, restore.attempt)
    {
        let failure = end_after_failure(core, operation_id, live, error);
        return Err(settle_own(core, row, restore.operation, failure)?);
    }
    timeline.lap(PhaseLabel::CreateGuestSetup);
    let committed = commit_restored(
        core,
        row,
        restore.operation,
        restore.execution,
        live,
        restore.attempt,
    );
    timeline.lap(PhaseLabel::RunningCommit);
    committed
}

/// Whether the interrupted restore `operation` replaces its guest's application.
pub(crate) fn restarts(operation: &OperationEntry) -> bool {
    matches!(
        OperationRequest::of(operation),
        Ok(OperationRequest::Resume {
            restart_application: true,
            ..
        })
    )
}

/// Replaces the application of the restored guest of `target`, whose row does not say `running`
/// yet, and waits for the new one's readiness within `attempt`, which a kill cancels.
pub(crate) fn replace_application<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    operation: OperationId,
    attempt: &AttemptGuard,
) -> Result<()> {
    let sandbox = target.sandbox_id;
    let deadline = attempt
        .deadline()
        .min(Instant::now() + crate::entry::environment::MAX_RESTART);
    let cancel = attempt.cancel_flag();
    let (guest, asked) = (Arc::clone(&core.guest), target.clone());
    let replaced = crate::engine::haste::unless(&sandbox, &|| cancel.is_set(), move || {
        // The replacement reads the map that the guest holds, and the epoch it holds it under.
        crate::entry::environment::replace_at_start(
            guest.as_ref(),
            &asked,
            operation,
            None,
            deadline,
        )
    });
    attempt.patience().check(sandbox)?;
    let reason = match replaced {
        Some(Ok(())) => return Ok(()),
        Some(Err(reason)) => reason,
        None => "its start was cancelled".to_owned(),
    };
    Err(EngineError::StartFailed {
        sandbox,
        reason,
        output: None,
        location: snafu::location!(),
    })
}

/// What a restore of a sandbox's own checkpoint may take beside what its guest's hook and its
/// application ask for: as long as a create may.
const OWN_START: Duration = Duration::from_secs(60);

/// Enters the restore of the checkpoint that `row` stands on, whose lock the caller holds. Its
/// callers name no deadline, so it has one of its own: [`OWN_START`], the bound of its
/// `after_restore` hook where it has one, and, where its application starts anew over its disks,
/// the time that its readiness check may take. One that replaces the application of a restored
/// memory (`restarts`) has as long as a create may: the guest alone knows its check.
pub(crate) fn enter_own<D: Driver + 'static>(
    core: &Core<D>,
    row: &SandboxEntry,
    restarts: bool,
) -> AttemptGuard {
    let hook = match row.record.after_restore {
        true => core.settings.after_restore_bound,
        false => Duration::ZERO,
    };
    let most = core.settings.max_create_budget;
    let budget = match restarts {
        true => most,
        false => (OWN_START + hook + crate::entry::disk_pause::readiness_of(row)).min(most),
    };
    core.enter_start(row.sandbox_id, row.record.execution_id, budget)
}

/// Settles a restore of the row's own checkpoint that failed: one whose VM ended gives back what
/// it took for its guest first, and its failure is one with no effect, whichever step it was. One
/// that the end of the process cancelled leaves its row as it is: the next start of the process
/// finds it, and restores it again.
fn settle_own<D: Driver + 'static>(
    core: &Core<D>,
    row: &Arc<SandboxEntry>,
    operation: &OperationDraft,
    failure: RestoreFailure<D::Vm>,
) -> Result<EngineError> {
    let failure = match failure {
        RestoreFailure::NotStarted(error) => {
            resume_mounts::give_back(core, row.sandbox_id, &operation.operation_id);
            if matches!(error, EngineError::Cancelled { .. }) && core.attempts.is_closed() {
                return Ok(error);
            }
            RestoreFailure::NotStarted(error.with_nothing_left())
        }
        in_doubt => in_doubt,
    };
    settle_failed_restore(core, row, operation, failure)
}

/// The `running` commit of a restored run whose guest has its mounts, with its new execution and
/// its SDK daemon, and the handle filed.
pub(crate) fn commit_restored<D: Driver + 'static>(
    core: &Core<D>,
    row: &Arc<SandboxEntry>,
    operation: &OperationDraft,
    execution: ExecutionId,
    live: LiveVm<D::Vm>,
    attempt: &AttemptGuard,
) -> Result<Arc<SandboxEntry>> {
    let target = core.run_target(
        row.sandbox_id,
        row.record.tenancy,
        execution,
        live.backend_id,
        live.generation,
    );
    let snapshot = row.record.snapshot.as_ref();
    let memory = snapshot.map(|snapshot| MemoryStart::restored(snapshot.artifact_id));
    let envd = restored_daemon(core, row, &target, attempt);
    commit_running(core, row, operation, execution, live, None, memory, envd)
}

/// The SDK daemon of a run restored over its row's checkpoint; none where its template runs none.
///
/// The memory holds the daemon of its capture. Where that one lacked nothing there is nothing to
/// bring up: its route opens with the running commit, and the watch attached after the commit
/// finds out whether the daemon lived through the capture. The checkpoint says it, not the row,
/// whose daemon may be the one of a run that a rollback replaced.
fn restored_daemon<D: Driver + 'static>(
    core: &Core<D>,
    row: &SandboxEntry,
    target: &GuestTarget,
    attempt: &AttemptGuard,
) -> Option<crate::envd::Brought> {
    row.record.envd.as_ref()?;
    let checkpoint = row.record.snapshot.as_ref().and_then(|snapshot| {
        crate::entry::create::load_checkpoint(core, &snapshot.artifact_id).ok()
    });
    let still_up = checkpoint.and_then(|held| crate::envd::still_up(&row.record, &held));
    match still_up {
        Some(run) => Some(crate::envd::Brought { run, session: None }),
        None => crate::envd::bring_up_restored(core, target, &row.record, None, attempt.patience()),
    }
}

/// The `running` commit of a run restored or booted over the row's checkpoint, with its new
/// execution, the environment a boot delivered and where its memory came from, its SDK daemon,
/// and the handle filed. A daemon that did not come up leaves the route closed, the sandbox kept
/// and a replacement due.
#[allow(clippy::too_many_arguments)]
fn commit_running<D: Driver + 'static>(
    core: &Core<D>,
    row: &Arc<SandboxEntry>,
    operation: &OperationDraft,
    execution: ExecutionId,
    live: LiveVm<D::Vm>,
    environment: Option<crate::entry::environment::EnvironmentView>,
    memory: Option<MemoryStart>,
    envd: Option<crate::envd::Brought>,
) -> Result<Arc<SandboxEntry>> {
    let sandbox = row.sandbox_id;
    let now = core.now_ms();
    let mut running = row.to_draft();
    running.state = NodeState::Running;
    running.updated_at_ms = now;
    running.record.execution_id = Some(execution);
    running.record.execution_generation = live.generation;
    running.record.backend_id = Some(live.backend_id);
    running.record.display = core.shows_display(live.backend_id);
    live.note_hooks(&mut running.record);
    running.record.deadline_ms = running_deadline(core, row.record.lifecycle.ttl_secs, now);
    running.record.end_reason = None;
    // A restored guest holds the environment of its capture, under the epoch it had there: the next
    // read asks the guest. A boot holds the revision it was delivered.
    running.record.environment = match environment {
        Some(view) => section(&view)?,
        None => None,
    };
    match memory {
        Some(memory) => memory.write(&mut running.record)?,
        None => running.record.memory = None,
    }
    let backend = live.backend_id;
    let mut session = None;
    if let Some(brought) = envd {
        brought.run.write(&mut running.record)?;
        session = brought.session;
    }
    core.file(sandbox, live);
    let done = applied(
        operation,
        Some(serde_json::json!({ "execution_id": execution.to_string() })),
        now,
    );
    let running = core
        .commit(
            &operation.operation_id,
            WriterUse::Step,
            sandbox,
            Some(running),
            &[done],
            None,
        )?
        .ok_or_else(|| EngineError::invalid("a running commit wrote no row"))?;
    core.live.with_launch(&backend, |launch| {
        if let Some(reservation) = &launch.reservation {
            core.host_memory.guest_ready(reservation);
        }
    });
    crate::envd::after_running(core, &running, session);
    Ok(running)
}

/// A restore of the row's own checkpoint that failed: where the node proved no VM of it runs,
/// the row returns to `paused` on the checkpoint and the operation ends with its cause; where a
/// VM may run, the row is quarantined and the operation is in doubt.
pub(crate) fn settle_failed_restore<D: Driver + 'static>(
    core: &Core<D>,
    row: &Arc<SandboxEntry>,
    operation: &OperationDraft,
    failure: RestoreFailure<D::Vm>,
) -> Result<EngineError> {
    let sandbox = row.sandbox_id;
    let now = core.now_ms();
    // Before the row says that the run is gone, or in doubt: whoever watches the rows gives the
    // slot of a paused one back at that commit, and a guest that nobody controls keeps no
    // network.
    if let Err(error) = close_admission(core, &operation.operation_id, sandbox) {
        tracing::warn!(%sandbox, %error, "the admission of a failed restore was not closed");
    }
    match failure {
        RestoreFailure::NotStarted(error) => {
            let mut paused = row.to_draft();
            paused.state = NodeState::Paused;
            paused.updated_at_ms = now;
            paused.record.backend_id = None;
            paused.record.deadline_ms = NO_DEADLINE;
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
                Some(paused),
                &[record],
                None,
            )?;
            Ok(error)
        }
        RestoreFailure::InDoubt { vm, error } => {
            let backend = vm.as_ref().map(|live| live.backend_id);
            if let Some(live) = vm {
                core.file(sandbox, live);
            }
            let mut quarantined = row.to_draft();
            quarantined.state = NodeState::Quarantined;
            quarantined.updated_at_ms = now;
            quarantined.record.backend_id = backend;
            quarantined.record.end_reason = Some(format!(
                "a restore in doubt: {}",
                crate::error::with_causes(&error)
            ));
            let record = failed(
                operation,
                Disposition::Indeterminate,
                &ErrorRecord::of(&error),
                now,
            )?;
            core.commit(
                &operation.operation_id,
                WriterUse::Step,
                sandbox,
                Some(quarantined),
                &[record],
                Some(Intent::default()),
            )?;
            Ok(error)
        }
    }
}

#[cfg(test)]
#[path = "resume.test.rs"]
mod tests;
