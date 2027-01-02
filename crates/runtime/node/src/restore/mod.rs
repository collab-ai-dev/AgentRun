//! The restore path: a VM started from a checkpoint the node holds, with a new execution, its
//! I/O reconnected, its vCPUs run, and the guest's answer with the restore's seed. A create by
//! restore, a local resume and a rollback all run it; it calls only the engine's primitives and
//! the subsystems. The guest's `after_restore` hook ([`run_after_restore`]) waits for the network
//! and the mounts its caller gives it.
//!
//! A failure says whether a VM of the restore may still run: the caller unwinds where the node
//! proved none runs (the driver answered `not_applied` or `gone`, or a kill proved the VM ended),
//! and quarantines otherwise.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_domain::SandboxClass;
use agentrun_error::Disposition;
use agentrun_guest_wire::RestoreSeed;
use agentrun_identity::{
    ArtifactId, ExecutionGeneration, ExecutionId, OperationId, SandboxId, Tenancy, TenantId,
};
use agentrun_vmm_driver::{
    Driver, DriverError, EndpointKind, EndpointOwner, ExitStatus, MemorySource, NetworkAttachment,
    RestoreRequest, StartRequest, StartSteps, Vm,
};
use agentrun_vmm_ir::{RestoreFormatKey, VmDescription};

use crate::engine::{Core, LiveVm, Patience, StartGuard, random_bytes};
use crate::error::{EngineError, GuestNotReadySnafu};
use crate::guest_settings::{GuestSettings, RunStart};
use crate::metrics::{
    METRICS, PhaseLabel, RestoredMemory, Timeline, record_bound, record_ready, record_steps,
};
use crate::service_guest::{BindFor, is_service};
use crate::settings::HOOK_ANSWER_MARGIN;
use crate::subsystems::{
    CancelFlag, GuestError, GuestHello, GuestTarget, HookOutcome, HookPoint, RestoreHello,
};

/// What a restore starts.
pub(crate) struct RestoreInput<'a> {
    pub sandbox: SandboxId,
    pub tenant: TenantId,
    pub tenancy: Tenancy,
    pub operation: OperationId,
    pub checkpoint: &'a Path,
    /// What the seal retained of its disks, as its record says; none for a checkpoint of files.
    pub disk_chain: Option<&'a serde_json::Value>,
    pub template: &'a str,
    pub generation: ExecutionGeneration,
    pub execution: ExecutionId,
    pub deadline: Instant,
    pub cancel: &'a CancelFlag,
    /// The class of the sandbox the restore starts, none for the class its checkpoint
    /// describes: the VMM runs at its priority, and a best-effort guest takes its class's
    /// reclaim age in its hello.
    pub class: Option<SandboxClass>,
    /// The sandbox's limits, none for the checkpoint's: the VMM's limiters are written before
    /// its vCPUs run.
    pub limits: Option<agentrun_domain::SandboxLimits>,
    /// The remote part of the checkpoint's chain the restore maps from a part device, over the
    /// device of the generations below it that the part's device presents: a chain over a
    /// template pushed here.
    pub part: Option<crate::flat::RemotePart>,
    /// The checkpoint; none for one that the node's store does not name.
    pub artifact: Option<ArtifactId>,
    /// When the sandbox has its guest give back its caches; none is never.
    pub idle_reclaim: Option<agentrun_domain::IdleReclaimAsk>,
    /// Gives the run its network, which holds its slot by then: its admission, with the servers
    /// of the live mounts that it forwards to. The restored guest runs on from its first
    /// instruction with what it had open, so it is asked before the VM exists: what the guest
    /// sent before its gates opened would be lost, and be sent again a second later. A refusal
    /// is the restore's, and costs no VM. The caller closes the admission of a restore that
    /// fails later, before the row says so.
    pub admit: &'a dyn Fn() -> Result<(), EngineError>,
}

/// A restore that failed.
#[derive(Debug)]
pub(crate) enum RestoreFailure<V> {
    /// No VM of the restore runs: the node proved it.
    NotStarted(EngineError),
    /// A VM of the restore may run; its handle where the node holds one.
    InDoubt {
        vm: Option<LiveVm<V>>,
        error: EngineError,
    },
}

/// The VM a checkpoint holds, as its backend describes it; none where the checkpoint's files
/// are gone or do not decode.
pub(crate) fn describe<D: Driver + 'static>(
    core: &Core<D>,
    checkpoint: &Path,
) -> Option<VmDescription> {
    describe_with_format(core, checkpoint).map(|(description, _)| description)
}

/// [`describe`] with the format of the VM's state. A checkpoint of the disks alone holds no state,
/// and any node boots it: the format is this node's.
pub(crate) fn describe_with_format<D: Driver + 'static>(
    core: &Core<D>,
    checkpoint: &Path,
) -> Option<(VmDescription, RestoreFormatKey)> {
    // A checkpoint of the disks alone describes itself in the node's own manifest.
    if let Some(disks) = crate::entry::disk_pause::DiskCheckpoint::read(checkpoint) {
        let format = core.driver.restore_format_key();
        return Some((disks.description.for_next_run(), format));
    }
    match core.driver.describe_snapshot(checkpoint) {
        Ok(Some(described)) => Some((described.description.for_next_run(), described.format_key)),
        Ok(None) => None,
        Err(error) => {
            tracing::warn!(
                checkpoint = %checkpoint.display(),
                %error,
                "a checkpoint does not describe itself"
            );
            None
        }
    }
}

/// The name of the guest link that the memory of a checkpoint in `directory`, of the VM `spec`,
/// holds. A checkpoint of the disks alone holds none, and its guest takes that of the node it
/// boots on.
pub(crate) fn saved_link(directory: &Path, spec: &agentrun_vmm_ir::VmSpec) -> Option<String> {
    let key = spec.nics.first()?.link_key()?;
    crate::entry::disk_pause::DiskCheckpoint::read(directory)
        .is_none()
        .then_some(key)
}

/// A fresh restore seed: a new machine ID, which also names the restore, and the wall clock.
fn seed<D: Driver + 'static>(core: &Core<D>) -> Result<RestoreSeed, EngineError> {
    let bytes: [u8; 16] = random_bytes().map_err(|error| {
        EngineError::invalid(format!("no randomness for a restore's seed: {error}"))
    })?;
    let machine_id = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(RestoreSeed {
        machine_id,
        wall_clock_unix_nanos: wall_clock(core),
    })
}

/// The wall clock, in nanoseconds since the Unix epoch.
fn wall_clock<D: Driver + 'static>(core: &Core<D>) -> u64 {
    u64::try_from(core.now_ms())
        .unwrap_or(0)
        .saturating_mul(1_000_000)
}

/// Restores the checkpoint into a VM and waits for its guest. A failure carries the handle of a
/// VM that may run, so the rare path pays the size.
#[allow(clippy::result_large_err)]
pub(crate) fn restore_vm<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    input: &RestoreInput<'_>,
    guard: StartGuard<'_, D>,
    timeline: &mut Timeline<'_>,
) -> Result<LiveVm<D::Vm>, RestoreFailure<D::Vm>> {
    let not_started = RestoreFailure::NotStarted;
    let patience = Patience {
        until: input.deadline,
        cancel: input.cancel,
    };
    patience.check(input.sandbox).map_err(not_started)?;
    let saved = describe(core, input.checkpoint).ok_or_else(|| {
        not_started(EngineError::ArtifactUnavailable {
            what: format!("the checkpoint in {}", input.checkpoint.display()),
            location: snafu::location!(),
        })
    })?;
    let networked = core
        .row(&input.sandbox)
        .is_some_and(|row| crate::entry::admit::binding_of(&row).is_some());
    crate::entry::admit::check_link(core.network.as_ref(), saved.spec(), networked)
        .map_err(not_started)?;
    let settings = GuestSettings::of_start(
        RunStart::Restore,
        saved.spec(),
        core.settings.trim_free_lists_secs,
        input.idle_reclaim,
    )
    .map_err(not_started)?;
    crate::entry::disk_plan::check_held(core, input.disk_chain).map_err(not_started)?;
    if let Err(error) = core.driver.validate_snapshot(input.checkpoint) {
        return Err(not_started(EngineError::Driver {
            operation: "validate a checkpoint",
            source: error,
            location: snafu::location!(),
        }));
    }
    // Before the start takes a process or a network: it may have to encode what the last run wrote.
    let paged = match &input.artifact {
        Some(artifact) if guard.mapped().is_none() && input.part.is_none() => {
            crate::entry::paged::chain_over_layers(core, input.checkpoint, artifact)
                .map_err(not_started)?
        }
        _ => None,
    };
    timeline.lap(PhaseLabel::Validate);
    // A filesystem's daemon serves one connection: one the earlier run's device ended starts
    // again before the restore adds the device.
    if !saved.spec().filesystems.is_empty() {
        core.mounts
            .rebind_filesystems(input.sandbox)
            .map_err(|error| {
                not_started(Core::<D>::subsystem(
                    "mount plane",
                    "start a filesystem's daemon again",
                    error,
                ))
            })?;
    }
    // A NIC takes a stocked process born holding a slot's TAP queue, with that slot, where the
    // driver keeps one; else its slot's TAP queue and the hub are lent for the start, and the
    // start takes its VMM process with them. The disks are laid out in that process's chain
    // directory.
    let claimed = crate::entry::admit::claim_pooled(
        core,
        &input.operation,
        input.sandbox,
        input.generation.0,
        saved.spec(),
    );
    crate::kp::kp_cr5(&input.operation);
    let lent = crate::entry::admit::lend_network(
        core,
        &input.operation,
        input.sandbox,
        input.generation.0,
        saved.spec(),
        input.deadline,
    )
    .map_err(not_started)?;
    let network = match lent
        .as_ref()
        .map(|lent| lent.attachment(core.identity.process_epoch()))
    {
        None => NetworkAttachment::None,
        Some(Ok(network)) => network,
        Some(Err(error)) => {
            return Err(not_started(EngineError::Driver {
                operation: "lend the network",
                source: error,
                location: snafu::location!(),
            }));
        }
    };
    let admit = networked.then(|| timeline.begin(PhaseLabel::NetworkAdmit));
    let admitted = (input.admit)();
    if let Some(admit) = admit {
        timeline.end_nested(admit);
    }
    admitted.map_err(not_started)?;
    timeline.lap(PhaseLabel::Network);
    if claimed.is_some() {
        timeline.say("process", "stocked");
    }
    let process = match claimed {
        Some(process) => process,
        None => crate::entry::admit::TakenProcess::take(
            core,
            input.operation,
            (input.sandbox, input.generation.0),
            saved.spec(),
            &network,
            input.deadline,
        )
        .map_err(not_started)?,
    };
    timeline.lap(PhaseLabel::VmmProcess);
    let _laying_out = core.reads.lay_out(input.checkpoint).map_err(|error| {
        not_started(Core::<D>::subsystem(
            "start assembly",
            "read the closure a run stands on",
            error,
        ))
    })?;
    let laid = core
        .assembly
        .lay_out_restore(
            input.sandbox,
            input.generation,
            input.checkpoint,
            &saved,
            process.id(),
            crate::flat::PlannedMemory {
                image: guard.mapped(),
                part: input.part.as_ref(),
                paged: paged.as_ref(),
            },
        )
        .map_err(|error| {
            not_started(Core::<D>::subsystem(
                "start assembly",
                "lay out a restore",
                error,
            ))
        })?;
    // The CPU template stays the checkpoint's: its guest runs on with the CPU it saw, which a node
    // that pins another one may have qualified too.
    let mut spec = laid.spec;
    // The restore runs at the sandbox's class and limits, not the checkpoint's.
    if let Some(class) = input.class {
        spec.priority = class;
    }
    if let Some(limits) = input.limits {
        spec.limits = limits;
    }
    let unwind = |error: EngineError| {
        if let Err(unwound) = core.assembly.unwind(input.sandbox, input.generation) {
            tracing::warn!(sandbox = %input.sandbox, %unwound, "an unwound restore's layout was not given back");
        }
        RestoreFailure::NotStarted(error)
    };
    // An image left in another node's decoded store is one this node's VMM may not read: the
    // restore is refused before the VMM is asked, so the cell moves on to another node.
    let left = crate::entry::registered::localize_overlay(
        spec.overlay.as_mut(),
        &core.settings.shard_dirs(),
    );
    if let Some(index) = left.first() {
        return Err(unwind(EngineError::ArtifactUnavailable {
            what: format!(
                "the checkpoint's overlay image {index} is not decoded on this node ({} of {} left)",
                left.len(),
                spec.overlay
                    .as_ref()
                    .map_or(0, |overlay| overlay.images.len())
            ),
            location: snafu::location!(),
        }));
    }
    // The recorded tools drive, from this node's pool: fetched again where the pool let it go.
    if let Err(error) = crate::entry::pushed_tools::hold_recorded_tools(
        core,
        &mut spec.tools,
        Some(input.checkpoint),
        input.deadline,
    ) {
        return Err(unwind(error));
    }
    let description = VmDescription::new(spec)
        .map_err(|error| unwind(EngineError::invalid(error.to_string())))?;
    let claim = core
        .identity
        .sign_claim(input.sandbox, Some(input.tenant), input.generation.0)
        .map_err(unwind)?;
    let mut seed = seed(core).map_err(unwind)?;
    timeline.lap(PhaseLabel::RootfsDeviceOrder);
    let layered = core.assembly.memory_layers(input.sandbox, input.generation);
    // A part the run maps from its device until a filled copy is held: its chain is wanted by
    // the build, which fills the copy the next restore maps.
    let part_device = core
        .assembly
        .memory_part_device(input.sandbox, input.generation);
    if let Some(part) = &part_device
        && core
            .parts
            .find(part.chain, part.first, part.last, None)
            .is_none()
    {
        core.flat_builds
            .note_beside(part.chain, input.sandbox.tenant(), input.checkpoint);
    }
    // A served closure's memory is what the remote process's pager gives its guest, or the process's
    // memory device, which the VMM maps.
    let pager = core.assembly.memory_pager(input.sandbox, input.generation);
    let device = match core.assembly.memory_device(input.sandbox, input.generation) {
        Some(node) => Some(
            EndpointOwner::from_path("memory device", EndpointKind::Device, &node).map_err(
                |error| {
                    unwind(EngineError::Io {
                        what: "observe a memory device",
                        path: node.clone(),
                        error,
                        location: snafu::location!(),
                    })
                },
            )?,
        ),
        None => None,
    };
    let lent_device = match &device {
        Some(owner) => Some(owner.lend(core.identity.process_epoch()).map_err(|error| {
            unwind(EngineError::Driver {
                operation: "lend the memory device",
                source: error,
                location: snafu::location!(),
            })
        })?),
        None => None,
    };
    let mapped_from = match (&layered, lent_device) {
        // Layers a checkpoint of the run wrote over the device lie over it: the device is the
        // base the plan's runs fall through to.
        (Some(layered), Some(_)) if !layered.layers.is_empty() => MemorySource::Layers {
            base: &layered.base,
            layers: &layered.layers,
            runs: layered.runs.as_deref(),
        },
        (_, Some(device)) => MemorySource::Device { device },
        (Some(layered), None) => MemorySource::Layers {
            base: &layered.base,
            layers: &layered.layers,
            runs: layered.runs.as_deref(),
        },
        (None, None) => MemorySource::LocalImage {
            path: &laid.memory.image,
            lineage: &laid.memory.lineage,
        },
    };
    let memory = match (&pager, &layered) {
        (Some(pager), Some(layered)) => MemorySource::Pager {
            pager: pager.as_ref(),
            base: &layered.base,
        },
        _ => mapped_from,
    };
    let mapped = guard.mapped();
    let form = memory_map(
        mapped.is_some(),
        mapped.is_some_and(|image| image.part.is_some()),
        part_device.is_some(),
        device.is_some(),
        layered
            .as_ref()
            .is_some_and(|layered| !layered.layers.is_empty()),
    );
    let form = match &pager {
        Some(_) => RestoredMemory::Paged,
        None => form,
    };
    METRICS.restore_memory_total.with(form).inc();
    timeline.say("memory", form.text());
    tracing::info!(
        sandbox = %input.sandbox,
        memory = form.text(),
        image = %mapped.map(|image| image.id.to_string()).unwrap_or_default(),
        "a restore's memory is mapped"
    );
    // The image's first reads are read ahead while the VMM loads, by the driver, gated there.
    if let Some(mapped) = guard
        .mapped()
        .filter(|mapped| !mapped.read_first.is_empty())
    {
        core.driver
            .read_ahead(&mapped.image, &mapped.read_ahead_runs());
    }
    timeline.lap(PhaseLabel::MemoryServingStart);
    // The last look before a VMM starts: what was served and lent for it goes back.
    patience.check(input.sandbox).map_err(unwind)?;
    let steps = StartSteps::new();
    let started = core.driver.restore(
        input.operation,
        RestoreRequest {
            start: StartRequest {
                description: &description,
                owner: &claim,
                template: input.template,
                network_adapter_profile_version: 1,
                network,
                devices: Vec::new(),
                deadline: input.deadline,
                process: process.id(),
                steps: Some(&steps),
            },
            checkpoint: input.checkpoint,
            memory,
            mode: laid.mode,
        },
    );
    timeline.lap(PhaseLabel::Restore);
    record_steps(timeline, &steps);
    let vm = match started {
        Ok(vm) => vm,
        Err(error) => {
            let disposition = error.disposition();
            let error = EngineError::Driver {
                operation: "restore",
                source: error,
                location: snafu::location!(),
            };
            return Err(if disposition.may_release() {
                process.left_no_vm();
                unwind(error)
            } else {
                RestoreFailure::InDoubt { vm: None, error }
            });
        }
    };
    // A VM may exist from here: the VMM's launch keeps what the start held until it exits.
    core.launched(input.sandbox, input.generation, &vm, guard.hand_over());
    // A run on a memory device or a served disk has chains to fill: its jobs go first.
    core.hydration.started_running(input.sandbox);
    let mut live = LiveVm {
        backend_id: vm.backend_id(),
        generation: input.generation,
        hooks: None,
        vm,
    };
    let reconnect = timeline.begin(PhaseLabel::CreateIoReconnect);
    let reconnected = core.driver.reconnect_io(input.operation, &live.vm);
    timeline.end_nested(reconnect);
    let woken = reconnected.and_then(|()| {
        let resume = timeline.begin(PhaseLabel::CreateGuestResume);
        let resumed = core.driver.resume_restored(input.operation, &live.vm);
        timeline.end_nested(resume);
        resumed
    });
    if let Err(error) = woken {
        let error = EngineError::Driver {
            operation: "resume a restored VM",
            source: error,
            location: snafu::location!(),
        };
        return Err(end_after_failure(core, input.operation, live, error));
    }
    // The restored run takes the network and the data plane a capture held, as a boot does.
    let activate = timeline.begin(PhaseLabel::CreateNetworkActivate);
    let handed = core.network.hand_over(input.sandbox);
    timeline.end_nested(activate);
    if let Err(error) = handed {
        let error = Core::<D>::subsystem("network", "hand the network over", error);
        return Err(end_after_failure(core, input.operation, live, error));
    }
    let target = core.run_target(
        input.sandbox,
        input.tenancy,
        input.execution,
        live.backend_id,
        input.generation,
    );
    let class = input.class.unwrap_or(saved.spec().priority);
    let service = is_service(description.spec());
    // The load took its time: the guest's clock is set to what it is now.
    seed.wall_clock_unix_nanos = wall_clock(core);
    let restore = RestoreHello {
        seed: &seed,
        reclaim_min_age_ms: core.settings.restored_reclaim_age(class),
    };
    let hello = GuestHello {
        // A service was told its new run by its binding.
        restore: (!service).then_some(restore),
        settings,
    };
    let backend = core.driver.capabilities().backend;
    let mut expected = crate::subsystems::ready_expectation(&description, backend);
    expected.restored = service.then(|| seed.machine_id.clone());
    timeline.lap(PhaseLabel::CreateResume);
    let waiting = input.cancel.or_exit(core.driver.when_ended(&live.vm));
    let run = BindFor::Restore(&seed.machine_id);
    let wait = core.answer_wait(description.spec(), input.deadline);
    let ready = core
        .bind_service(description.spec(), &target, run, wait.until, &waiting)
        .and_then(|bound| {
            record_bound(timeline, bound.as_ref());
            core.guest
                .wait_ready_timed(&target, hello, &expected, wait.until, &waiting)
        });
    let waited = timeline.lap(PhaseLabel::Readiness);
    match ready {
        Ok((_, parts)) => {
            record_ready(timeline, waited, &parts);
            live.hooks = parts.hooks;
        }
        Err(error) => {
            let error = core.answer_failure(input.sandbox, wait, error, &waiting);
            return Err(end_after_failure(core, input.operation, live, error));
        }
    }
    core.driver.guest_answered(&live.vm);
    Ok(live)
}

/// How long an `after_restore` hook may run, `most` at most, in a start that ends at `deadline`:
/// the guest has time to say afterwards how it ended. None where no time is left for it.
pub(crate) fn hook_wait(most: Duration, deadline: Instant) -> Option<Duration> {
    const LEAST: Duration = Duration::from_millis(100);
    let left = deadline.saturating_duration_since(Instant::now());
    let wait = left - HOOK_ANSWER_MARGIN.min(left / 2);
    (wait >= LEAST).then(|| wait.min(most))
}

/// Runs the `after_restore` hook of the guest of `target` for at most `bound`, after the guest has
/// its network and its mounts: the hook finds what the application uses. Answers the reason of an
/// abort; a hook that did not pass otherwise, or gave no answer, stops no start. Once `cut` says
/// that the start has no use for it any more, its answer is not waited for. It is asked wherever
/// the guest holds one: a restored guest starts none of its checks and restarts before.
pub(crate) fn run_after_restore<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    operation: &OperationId,
    bound: Duration,
    cut: &dyn Fn() -> bool,
) -> std::result::Result<(), String> {
    let sandbox = target.sandbox_id;
    let key = format!("{operation}:{}", HookPoint::AfterRestore.as_str());
    let (guest, asked) = (Arc::clone(&core.guest), target.clone());
    let ran = crate::engine::haste::unless(&sandbox, cut, move || {
        guest.run_hook(&asked, HookPoint::AfterRestore, &key, bound)
    });
    let Some(ran) = ran else {
        return Err("its start was cancelled during its after_restore hook".to_owned());
    };
    match ran {
        Ok(HookOutcome::Aborted { reason, .. }) => {
            return Err(format!("its after_restore hook aborted: {reason}"));
        }
        Ok(HookOutcome::Ran) => {}
        Ok(outcome) => {
            tracing::warn!(%sandbox, ?outcome, "after_restore did not pass");
        }
        Err(error) => {
            tracing::warn!(%sandbox, %error, "after_restore had no answer");
        }
    }
    Ok(())
}

/// The error of a start of `sandbox` that its `after_restore` hook aborted, for `reason`.
pub(crate) fn hook_aborted(sandbox: SandboxId, reason: String) -> EngineError {
    EngineError::HookAborted {
        sandbox,
        reason,
        disks_alone_at_expiry: false,
        location: snafu::location!(),
    }
}

/// The error of a guest that did not answer as asked.
pub(crate) fn guest_failure(sandbox: SandboxId, error: GuestError) -> EngineError {
    match error {
        GuestError::Cancelled => EngineError::Cancelled {
            sandbox,
            location: snafu::location!(),
        },
        // An older agent than the request needs: no retry makes it ready.
        GuestError::Unsupported { reason } => EngineError::Unsupported {
            what: format!("the guest of {sandbox}: {reason}"),
            location: snafu::location!(),
        },
        other => GuestNotReadySnafu {
            sandbox,
            reason: other.to_string(),
        }
        .build(),
    }
}

/// The error of a start whose wait for its guest, under `waiting`, failed. A VMM that exited
/// before the guest was ready says whose fault that is: a guest that ended itself ends its
/// VMM in order, and a VMM that failed or was killed is the host's, for another node to try.
pub(crate) fn wait_failure(
    sandbox: SandboxId,
    error: GuestError,
    waiting: &CancelFlag,
) -> EngineError {
    let gone = match error {
        GuestError::Disqualified { .. } | GuestError::Unsupported { .. } => None,
        _ if waiting.is_set() => None,
        _ => waiting.vmm_exit(),
    };
    match gone {
        None => guest_failure(sandbox, error),
        Some(ExitStatus::Exited(0)) => GuestNotReadySnafu {
            sandbox,
            reason: "it ended itself before it was ready",
        }
        .build(),
        Some(status) => EngineError::Driver {
            operation: "wait for the guest",
            source: DriverError::failed(
                "the VMM",
                Disposition::NotApplied,
                format!("it {status} before the guest was ready"),
            ),
            location: snafu::location!(),
        },
    }
}

/// Ends a VM a failed start holds: the failure is `not started` where the kill proved the VM
/// ended, and in doubt with the handle otherwise.
pub(crate) fn end_after_failure<D: Driver + 'static>(
    core: &Core<D>,
    operation: OperationId,
    live: LiveVm<D::Vm>,
    error: EngineError,
) -> RestoreFailure<D::Vm> {
    match core.end_vm(operation, live) {
        Ok(_) => RestoreFailure::NotStarted(error),
        Err((vm, kill)) => {
            tracing::error!(%kill, "a failed start's VM did not end");
            RestoreFailure::InDoubt { vm, error }
        }
    }
}

/// How a restore maps its memory, as its line names it: a flat image with the filled part of the
/// chain's newer generations laid over it (`image+part`), with a device of those generations over
/// it (`image+part-device`) or alone (`image`); a device of a part alone (`part-device`); the
/// checkpoint's layers over the closure's device (`layers+device`), the device (`device`), the
/// layers over their base (`layers`); else the checkpoint's own memory file (`file`).
pub(crate) fn memory_map(
    image: bool,
    filled_part: bool,
    part_device: bool,
    device: bool,
    layers: bool,
) -> RestoredMemory {
    match (image, filled_part, part_device, device, layers) {
        (true, true, _, _, _) => RestoredMemory::ImagePart,
        (true, false, true, _, _) => RestoredMemory::ImagePartDevice,
        (true, false, false, _, _) => RestoredMemory::Image,
        (false, _, true, _, _) => RestoredMemory::PartDevice,
        (false, _, false, true, true) => RestoredMemory::LayersDevice,
        (false, _, false, true, false) => RestoredMemory::Device,
        (false, _, false, false, true) => RestoredMemory::Layers,
        (false, _, false, false, false) => RestoredMemory::File,
    }
}

#[cfg(test)]
#[path = "mod.test.rs"]
mod tests;
