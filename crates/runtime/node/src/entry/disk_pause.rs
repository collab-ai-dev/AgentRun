//! A pause of the disks alone (`filesystem_only`) and the cold boot that resumes it.
//!
//! - **The pause** runs as a memory pause does up to the `pausing` commit and the closing of
//!   egress and mounts; then the guest freezes its filesystems instead of shedding memory, the
//!   driver stops the VM with each disk sealed where it is, and the node stages the checkpoint's
//!   manifest (the VM's description, its template and the boot's fingerprint). No memory is
//!   written. From there it is any pause: placed, retained, recorded, and only then the VM ends. A
//!   crash after the manifest finds a checkpoint that decodes, which recovery seals; one before it
//!   finds a stopped guest, which runs again before the pause does.
//! - **The resume** is a boot, not a restore: a new writer over each disk's sealed chain, the
//!   kernel and command line that this node boots the template with now, the size the resume names
//!   (or the paused one). The checkpoint's boot fingerprint, which covers what the disks depend
//!   on, must be that of the node's boot of its template now. Once the guest
//!   answers, the boot record is applied again: its environment delivered as the new run's first
//!   revision, then the template's application launched and its readiness waited for.
//! - **The boot record** (the row's `boot` section) is what a boot over the disks starts again:
//!   the sandbox environment and the template's application. A create writes it (the
//!   environment it delivered, where it knows the guest's whole map); a pause of the disks alone
//!   reads the guest's map again before it commits `pausing`, so the record holds the map the
//!   guest ran with.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_domain::{BootShape, Size};
use agentrun_guest_wire::operations::{ReclaimStep, StartApplicationRequest};
use agentrun_identity::{ExecutionId, OperationId};
use agentrun_node_store::{OperationDraft, SandboxEntry, SandboxRecord};
use agentrun_vmm_driver::jail::run_dir::RunDir;
use agentrun_vmm_driver::{
    Capture, CaptureForm, CreateRequest as DriverCreate, Driver, MemoryForm, NetworkAttachment,
    StartRequest, Vm,
};
use agentrun_vmm_ir::{
    Backend, DataDisk, OverlayStack, OwnerManifest, Root, VmDescription, VmSpec,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::engine::{Core, LiveVm, OperationRequest, Patience, StartGuard, decode, section};
use crate::entry::capture::{CaptureFate, fate, prepare_staging};
use crate::entry::environment::EnvironmentView;
use crate::entry::pause::{PauseRun, Room, capture_failed, runs_on, seal_and_end, take_back};
use crate::error::{EngineError, Result};
use crate::guest_settings::{GuestSettings, RunStart};
use crate::kp;
use crate::restore::{RestoreFailure, end_after_failure};
use crate::service_guest::BindFor;
use crate::subsystems::{
    EnvironmentDelivery, GuestError, GuestHello, GuestTarget, ResolvedTemplate,
};

/// The memory form of a checkpoint of the disks alone, as the row records it.
pub(crate) const FILESYSTEM_ONLY: &str = "filesystem_only";

/// The manifest of a checkpoint of the disks alone, which the node writes: a checkpoint is
/// sealed on disk when this file exists and decodes.
pub(crate) const DISK_CHECKPOINT_FILE: &str = "disk-checkpoint.json";

/// The manifest's format.
const DISK_CHECKPOINT_VERSION: u32 = 1;

/// The longest the guest takes to freeze its filesystems: the freeze writes back every dirty
/// page of each filesystem first.
const FREEZE_BOUND: Duration = Duration::from_secs(30);

/// The bound of a thaw.
const THAW_BOUND: Duration = Duration::from_secs(5);

/// The bound of a read of the guest's environment before a pause of its disks.
const ENVIRONMENT_READ_BOUND: Duration = Duration::from_secs(5);

/// The row's `boot` section: what a boot over the disks starts again. Its environment's values
/// stay on the node, as the guest's map does.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct BootRecord {
    /// The sandbox environment a boot delivers as its run's first revision; none where the node
    /// does not know the guest's whole map (a restore that delivered none, a take).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub environment: Option<BTreeMap<String, String>>,
    /// The template's application, which a boot launches once the environment is delivered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application: Option<StartApplicationRequest>,
    /// The template's hooks, which a boot hands over before the application.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hooks: Option<agentrun_guest_wire::operations::SetHooksRequest>,
}

impl BootRecord {
    /// The row's boot record, where one was written.
    pub(crate) fn of(record: &SandboxRecord) -> Result<Option<BootRecord>> {
        record
            .boot
            .as_ref()
            .map(|section| decode(section, "a boot record"))
            .transpose()
    }

    /// Writes the record into `record`.
    pub(crate) fn write(&self, record: &mut SandboxRecord) -> Result<()> {
        record.boot = section(self)?;
        Ok(())
    }
}

/// Reads the guest's environment into the boot record of `pausing`, before a pause of its disks
/// commits `pausing`. A guest that does not answer keeps the record as it was.
pub(crate) fn refresh_boot_record<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    operation: OperationId,
    pausing: &mut SandboxRecord,
) -> Result<()> {
    let mut boot = BootRecord::of(pausing)?.unwrap_or_default();
    match core.guest.set_environment(
        target,
        &format!("{operation}:environment:boot"),
        &EnvironmentDelivery::read(),
        Instant::now() + ENVIRONMENT_READ_BOUND,
    ) {
        Ok(held) => boot.environment = Some(held.entries),
        Err(error) => {
            tracing::warn!(sandbox = %target.sandbox_id, %error, "the guest's environment was not read before a pause of its disks");
        }
    }
    boot.write(pausing)
}

/// A checkpoint of the disks alone, as its manifest records it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DiskCheckpoint {
    /// The manifest's format.
    pub version: u32,
    /// The template the VM booted from.
    pub template: String,
    /// The fingerprint of the template's boot the VM ran.
    pub fingerprint: String,
    /// The VM at the pause, its size included.
    pub description: VmDescription,
    /// What a boot over the disks starts again, which travels with the checkpoint to whichever
    /// node boots it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub boot: Option<BootRecord>,
}

impl DiskCheckpoint {
    /// The manifest in `dir`, where it exists and decodes.
    pub(crate) fn read(dir: &Path) -> Option<DiskCheckpoint> {
        let bytes = fs::read(dir.join(DISK_CHECKPOINT_FILE)).ok()?;
        let manifest: DiskCheckpoint = serde_json::from_slice(&bytes).ok()?;
        (manifest.version == DISK_CHECKPOINT_VERSION).then_some(manifest)
    }

    /// Writes the manifest into `dir` (a staging directory, renamed into place whole), mode
    /// 0400.
    fn write(&self, dir: &Path) -> Result<()> {
        let path = dir.join(DISK_CHECKPOINT_FILE);
        let io = |error: io::Error| EngineError::Io {
            what: "write a disk checkpoint's manifest",
            path: path.clone(),
            error,
            location: snafu::location!(),
        };
        let bytes = serde_json::to_vec_pretty(self).map_err(|error| EngineError::Record {
            what: "a disk checkpoint's manifest",
            error,
            location: snafu::location!(),
        })?;
        fs::write(&path, bytes).map_err(io)?;
        let mut permissions = fs::metadata(&path).map_err(io)?.permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o400);
        fs::set_permissions(&path, permissions).map_err(io)
    }

    /// The capture the seal takes: each writable disk sealed where it is, no memory; the
    /// scratch disks dropped, since its resume is a boot.
    pub(crate) fn capture(&self, dir: &Path) -> Capture {
        Capture {
            form: CaptureForm::Ends,
            dir: dir.to_path_buf(),
            files: Vec::new(),
            memory: MemoryForm::Image,
            memory_bytes: 0,
            disks: Vec::new(),
            description: self.description.clone(),
            given_back: Vec::new(),
            drops_scratch: true,
        }
    }
}

/// The fingerprint of a template's boot on `backend`: what the checkpoint's disks depend on, and so
/// what a boot over them must find unchanged, as a SHA-256. That is the guest's system and
/// architecture, the template's content, how its root is attached, and its data disks. A boot
/// starts a new guest, with the kernel, command line, agent, network profile and CPU template of
/// the node it runs on: none of them is a part, and each may have changed since the pause.
pub(crate) fn boot_fingerprint(backend: Backend, template: &ResolvedTemplate) -> Result<String> {
    // Every field is named, so that a new one is placed on one side or the other.
    let ResolvedTemplate {
        reference,
        identity,
        spec,
        disk_mib: _,
        kernel: _,
        boot_args: _,
        hooks: _,
        agent_wire: _,
        network_adapter_profile_version: _,
    } = template;
    let VmSpec {
        runtime,
        root,
        overlay,
        data_disks,
        root_keeps_versions,
        boot: _,
        size: _,
        cpu_template: _,
        limits: _,
        priority: _,
        tools: _,
        filesystems: _,
        nics: _,
        metadata_service: _,
        free_page_hinting: _,
        disk_atime: _,
        dev_shm_mib: _,
        sentry: _,
    } = spec;
    // Where this node keeps an image, and by which device it offers it, is its own.
    let root = match root {
        Root::Block {
            layout,
            block_size,
            backing: _,
        } => serde_json::json!({ "layout": layout, "block_size": block_size }),
        Root::Pmem { image } => serde_json::json!({ "pmem": image.digest }),
    };
    let overlay = overlay.as_ref().map(|stack| {
        let OverlayStack {
            images,
            direct,
            transport: _,
            served: _,
        } = stack;
        let images: Vec<_> = images.iter().map(|image| image.digest).collect();
        serde_json::json!({ "images": images, "direct": direct })
    });
    let data_disks: Vec<_> = data_disks
        .iter()
        .map(|disk| {
            let DataDisk {
                path: _,
                size_bytes,
                read_only,
                scratch,
                keeps_versions,
                block_size,
            } = disk;
            serde_json::json!([size_bytes, read_only, scratch, keeps_versions, block_size])
        })
        .collect();
    let facts = serde_json::json!({
        "backend": backend.as_str(),
        "reference": reference,
        "identity": identity,
        "runtime": runtime,
        "root": root,
        "root_keeps_versions": root_keeps_versions,
        "overlay": overlay,
        "data_disks": data_disks,
    });
    let bytes = serde_json::to_vec(&facts).map_err(|error| EngineError::Record {
        what: "a boot fingerprint",
        error,
        location: snafu::location!(),
    })?;
    let digest = Sha256::digest(&bytes);
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

impl PauseRun {
    /// Whether the pause's capture drops the scratch disks: one that may leave this node or this
    /// memory (an archive, a move, the disks alone). A recovery that seals the capture again
    /// reads it from the journal as the capture chose it.
    pub(crate) fn drops_scratch(&self) -> bool {
        self.leaves_node() || self.filesystem_only()
    }

    /// Whether another node may start the next run from the pause's capture.
    pub(crate) fn leaves_node(&self) -> bool {
        self.archive.is_some() || self.handoff.is_some()
    }

    /// Whether the pause keeps the disks alone.
    pub(crate) fn filesystem_only(&self) -> bool {
        self.operation
            .record
            .request
            .as_ref()
            .and_then(|section| decode::<OperationRequest>(section, "a pause's request").ok())
            .is_some_and(|request| {
                matches!(
                    request,
                    OperationRequest::Pause {
                        filesystem_only: true,
                        ..
                    }
                )
            })
    }
}

/// Makes `run`, not journaled yet, a pause of the disks alone.
pub(crate) fn keep_disks_alone(run: &mut PauseRun) -> Result<()> {
    let Some(asked) = run.operation.record.request.as_ref() else {
        return Err(EngineError::invalid("a pause names no request"));
    };
    let mut request: OperationRequest = decode(asked, "a pause's request")?;
    if let OperationRequest::Pause {
        filesystem_only, ..
    } = &mut request
    {
        *filesystem_only = true;
    }
    run.operation.record.request = section(&request)?;
    Ok(())
}

/// Whether the row stands on a checkpoint of the disks alone.
pub(crate) fn is_cold(entry: &SandboxEntry) -> bool {
    entry
        .record
        .snapshot
        .as_ref()
        .is_some_and(|snapshot| snapshot.memory_form == FILESYSTEM_ONLY)
}

/// The time that the readiness check of the application in the boot record of `entry` may take,
/// which a boot over its disks waits for; none where it has none.
pub(crate) fn readiness_of(entry: &SandboxEntry) -> Duration {
    let boot = BootRecord::of(&entry.record).ok().flatten();
    let application = boot.and_then(|boot| boot.application);
    application.map_or(Duration::ZERO, |application| {
        Duration::from_millis(u64::from(application.readiness.timeout_ms))
    })
}

/// Freezes the guest's filesystems before its disks are taken alone. A guest whose agent does
/// not freeze is synced instead, as a memory pause's shed syncs it, and taken as a power cut after
/// the sync would leave it. Answers whether the guest froze. A guest whose agent knows neither
/// refuses the pause: its disks alone would lack what its programs were told is written.
pub(crate) fn quiesce<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    operation: OperationId,
) -> Result<bool> {
    let key = operation.to_string();
    match core.guest.freeze_filesystems(target, &key, FREEZE_BOUND) {
        Ok(()) => Ok(true),
        Err(error) => {
            tracing::warn!(sandbox = %target.sandbox_id, %error, "the guest did not freeze its filesystems; it is synced instead");
            thaw(core, target, operation);
            let freezes = !matches!(error, GuestError::Unsupported { .. });
            let syncs = crate::entry::pause::shed(core, target, &[ReclaimStep::Sync]);
            if freezes || syncs {
                return Ok(false);
            }
            Err(EngineError::Unsupported {
                what: format!(
                    "a pause of the disks alone: the guest neither freezes its filesystems nor \
                     syncs them ({error})"
                ),
                location: snafu::location!(),
            })
        }
    }
}

/// Thaws what a freeze of `operation` froze, where the guest runs on.
pub(crate) fn thaw<D: Driver + 'static>(
    core: &Core<D>,
    target: &GuestTarget,
    operation: OperationId,
) {
    if let Err(error) = core
        .guest
        .thaw_filesystems(target, &operation.to_string(), THAW_BOUND)
    {
        tracing::debug!(sandbox = %target.sandbox_id, %error, "a thaw had no answer");
    }
}

/// The VM's description: the driver's, else its owner manifest's.
pub(crate) fn vm_description<D: Driver + 'static>(
    core: &Core<D>,
    vm: &D::Vm,
) -> Result<VmDescription> {
    if let Some(description) = core.driver.vm_description(vm) {
        return Ok(description);
    }
    let path = RunDir::new(&core.settings.system_dir, vm.backend_id()).owner_manifest();
    let bytes = fs::read(&path).map_err(|error| EngineError::Io {
        what: "read a VM's owner manifest",
        path: path.clone(),
        error,
        location: snafu::location!(),
    })?;
    OwnerManifest::decode(&bytes)
        .map(|manifest| manifest.spec)
        .map_err(|error| EngineError::invalid(format!("a VM's owner manifest: {error}")))
}

/// The manifest of a pause of `pausing`'s disks alone, from its running VM.
fn manifest_of<D: Driver + 'static>(
    core: &Core<D>,
    pausing: &SandboxEntry,
    vm: &D::Vm,
) -> Result<DiskCheckpoint> {
    let reference = pausing
        .record
        .start
        .template_version
        .clone()
        .ok_or_else(|| EngineError::Unsupported {
            what: "a pause of the disks alone of a sandbox that booted from no template".into(),
            location: snafu::location!(),
        })?;
    let template =
        core.known_template(&reference)
            .map_err(|error| EngineError::ArtifactUnavailable {
                what: format!("template {reference}: {error}"),
                location: snafu::location!(),
            })?;
    Ok(DiskCheckpoint {
        version: DISK_CHECKPOINT_VERSION,
        template: reference,
        fingerprint: boot_fingerprint(core.driver.capabilities().backend, &template)?,
        description: vm_description(core, vm)?,
        boot: BootRecord::of(&pausing.record)?,
    })
}

/// Step 11 of a pause of the disks alone and its seal, under the caller's lock: the VM stopped with
/// its disks sealed, the manifest staged, and from there as any pause. A failure gives the guest
/// back, thawed and running.
pub(crate) fn seal_disks_alone<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    pausing: &Arc<SandboxEntry>,
    checkpointing: &OperationDraft,
    run: &PauseRun,
    live: LiveVm<D::Vm>,
    target: &GuestTarget,
    room: &mut Room<'_>,
) -> Result<Arc<SandboxEntry>> {
    let operation = run.operation.operation_id;
    let prepared =
        prepare_staging(&run.staging).and_then(|()| manifest_of(core, pausing, &live.vm));
    let manifest = match prepared {
        Ok(manifest) => manifest,
        Err(error) => {
            thaw(core, target, operation);
            return Err(runs_on(core, pausing, checkpointing, live, error)?);
        }
    };
    // A VMM that dies meanwhile keeps its layout until the seal took the disks.
    let _release = core.hold_release(live.backend_id);
    kp::kp_p2(&operation);
    if let Err(error) = core
        .driver
        .checkpoint_disks(operation, &live.vm, &run.staging)
    {
        let disposition = error.disposition();
        let error = EngineError::Driver {
            operation: "checkpoint disks",
            source: error,
            location: snafu::location!(),
        };
        if fate(disposition) == CaptureFate::RunsOn {
            thaw(core, target, operation);
        }
        return Err(capture_failed(
            core,
            pausing,
            checkpointing,
            Some(live),
            disposition,
            error,
        )?);
    }
    // The manifest says that the checkpoint is whole: only once the disks are sealed.
    let capture = manifest.capture(&run.staging);
    if let Err(error) = manifest.write(&run.staging) {
        return Err(take_back(
            core,
            pausing,
            checkpointing,
            run,
            live,
            &capture,
            error,
        )?);
    }
    kp::kp_p3(&operation);
    seal_and_end(core, pausing, checkpointing, run, live, capture, room)
}

/// The size and boot shape a cold boot of `entry` runs at, where the resume names a size other
/// than the paused one: each dimension the named value or the current one. A vCPU change needs a
/// resizable boot and a count in `1..=vcpus_max`, a memory change a memory resize and at most its
/// maximum (each `409`); the maximum less the memory must be whole steps of 128 MiB (`400`). Any
/// size up to the maxima is allowed, smaller included, and a mixed grow and shrink.
pub(crate) fn cold_size(
    entry: &SandboxEntry,
    vcpus: Option<u32>,
    mem_mib: Option<u64>,
) -> Result<Option<(Size, BootShape)>> {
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
        return Err(conflict(
            "a cold boot at a vCPU count its boot does not hold",
        ));
    }
    if target_mem != current.mem_mib() {
        let Some(resize) = boot.mem_resize() else {
            return Err(conflict(
                "a cold boot at a memory its boot does not resize to",
            ));
        };
        if target_mem > resize.max_mib() {
            return Err(conflict("a cold boot at a memory above its boot's maximum"));
        }
    }
    let size = Size::new(target_vcpus, target_mem)
        .map_err(|error| EngineError::invalid(error.to_string()))?;
    let shape = boot
        .cold_boot(size)
        .map_err(|error| EngineError::invalid(error.to_string()))?;
    Ok(Some((size, shape)))
}

/// Checks that this node's boot of the checkpoint's template takes the checkpoint's disks.
pub(crate) fn check_boot<D: Driver + 'static>(
    core: &Core<D>,
    checkpoint: &DiskCheckpoint,
) -> Result<ResolvedTemplate> {
    let template = core.known_template(&checkpoint.template).map_err(|error| {
        EngineError::ArtifactUnavailable {
            what: format!("template {}: {error}", checkpoint.template),
            location: snafu::location!(),
        }
    })?;
    let backend = core.driver.capabilities().backend;
    if boot_fingerprint(backend, &template)? != checkpoint.fingerprint {
        return Err(EngineError::ArtifactUnavailable {
            what: format!(
                "this node's boot of template {} does not take the checkpoint's disks: its backend, \
                 architecture or content is another",
                checkpoint.template
            ),
            location: snafu::location!(),
        });
    }
    Ok(template)
}

/// What a cold boot starts.
pub(crate) struct ColdBoot<'a> {
    pub row: &'a SandboxEntry,
    pub operation: OperationId,
    pub checkpoint: &'a DiskCheckpoint,
    pub directory: &'a Path,
    pub execution: ExecutionId,
    pub patience: Patience<'a>,
}

/// A guest that booted over a checkpoint's disks and answers. It holds nothing of its run yet:
/// no mount, no environment, no hook and no application.
pub(crate) struct DiskBooted<V> {
    /// The VM.
    pub live: LiveVm<V>,
    /// How its guest is reached.
    pub target: GuestTarget,
    /// What the caller applies again once the guest has what its run needs, the application last.
    pub record: BootRecord,
}

/// A cold boot's guest, given its boot record again.
pub(crate) struct ColdBooted<V> {
    /// The VM.
    pub live: LiveVm<V>,
    /// The environment the boot delivered, which the running commit records.
    pub environment: Option<EnvironmentView>,
    /// What the bring-up of the row's SDK daemon left, where the boot made one.
    pub envd: Option<crate::envd::Brought>,
}

/// Boots the row's checkpoint of the disks alone at the row's size and waits for its guest. A
/// failure carries the handle of a VM that may run.
#[allow(clippy::result_large_err)]
pub(crate) fn boot_disks<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    boot: &ColdBoot<'_>,
    guard: StartGuard<'_, D>,
) -> std::result::Result<DiskBooted<D::Vm>, RestoreFailure<D::Vm>> {
    let not_started = RestoreFailure::NotStarted;
    let row = boot.row;
    let sandbox = row.sandbox_id;
    let generation = row.record.execution_generation;
    boot.patience.check(sandbox).map_err(not_started)?;
    let template = check_boot(core, boot.checkpoint).map_err(not_started)?;
    // The row's record, else the one the checkpoint carries (a boot of an archive elsewhere).
    let record = BootRecord::of(&row.record)
        .map_err(not_started)?
        .or_else(|| boot.checkpoint.boot.clone())
        .unwrap_or_default();
    let mut spec = boot.checkpoint.description.spec().clone();
    spec.size = row.record.size;
    spec.boot = row.record.boot_shape;
    spec.cpu_template = core.cpu_templates.pinned;
    // The boot runs at the sandbox's class and limits, where its row keeps them.
    if let Some(class) = row.record.class {
        spec.priority = class;
        spec.limits = row.record.limits();
    }
    // The recorded tools drive, from this node's pool: fetched again where the pool let it go.
    crate::entry::pushed_tools::hold_recorded_tools(
        core,
        &mut spec.tools,
        Some(boot.directory),
        boot.patience.until,
    )
    .map_err(not_started)?;
    let saved = VmDescription::new(spec)
        .map_err(|error| not_started(EngineError::invalid(error.to_string())))?;
    let settings = GuestSettings::of_start(
        RunStart::Boot,
        saved.spec(),
        core.settings.trim_free_lists_secs,
        row.record.idle_reclaim,
    )
    .map_err(not_started)?;
    // A filesystem's daemon serves one connection: one the paused run's device ended starts
    // again before the boot connects to it.
    if !saved.spec().filesystems.is_empty() {
        core.mounts.rebind_filesystems(sandbox).map_err(|error| {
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
        &boot.operation,
        sandbox,
        generation.0,
        saved.spec(),
    );
    let lent = crate::entry::admit::lend_network(
        core,
        &boot.operation,
        sandbox,
        generation.0,
        saved.spec(),
        boot.patience.until,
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
    let process = match claimed {
        Some(process) => process,
        None => crate::entry::admit::TakenProcess::take(
            core,
            boot.operation,
            (sandbox, generation.0),
            saved.spec(),
            &network,
            boot.patience.until,
        )
        .map_err(not_started)?,
    };
    let _laying_out = core.reads.lay_out(boot.directory).map_err(|error| {
        not_started(Core::<D>::subsystem(
            "start assembly",
            "read the closure a run stands on",
            error,
        ))
    })?;
    let mut laid = core
        .assembly
        .lay_out_cold_boot(sandbox, generation, boot.directory, &saved, process.id())
        .map_err(|error| {
            not_started(Core::<D>::subsystem(
                "start assembly",
                "lay out a cold boot",
                error,
            ))
        })?;
    let unwind = |error: EngineError| {
        if let Err(unwound) = core.assembly.unwind(sandbox, generation) {
            tracing::warn!(%sandbox, %unwound, "an unwound cold boot's layout was not given back");
        }
        RestoreFailure::NotStarted(error)
    };
    crate::entry::admit::renew_nic(core.network.as_ref(), &mut laid);
    let description = VmDescription::new(laid)
        .map_err(|error| unwind(EngineError::invalid(error.to_string())))?;
    let claim = core
        .identity
        .sign_claim(sandbox, Some(sandbox.tenant()), generation.0)
        .map_err(unwind)?;
    let created = core.driver.create(
        boot.operation,
        DriverCreate {
            start: StartRequest {
                description: &description,
                owner: &claim,
                template: &template.reference,
                network_adapter_profile_version: template.network_adapter_profile_version,
                network,
                devices: Vec::new(),
                deadline: boot.patience.until,
                process: process.id(),
                steps: None,
            },
            kernel: template.kernel.as_ref(),
            boot_args: &template.boot_args,
            boot_line: core.boot_line(description.spec().priority),
        },
    );
    let vm = match created {
        Ok(vm) => vm,
        Err(error) => {
            let disposition = error.disposition();
            let error = EngineError::Driver {
                operation: "create",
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
    core.launched(sandbox, generation, &vm, guard.hand_over());
    let live = LiveVm {
        backend_id: vm.backend_id(),
        generation,
        hooks: None,
        vm,
    };
    if let Err(error) = core.network.hand_over(sandbox) {
        let error = Core::<D>::subsystem("network", "hand the network over", error);
        return Err(end_after_failure(core, boot.operation, live, error));
    }
    let target = core.run_target(
        sandbox,
        row.record.tenancy,
        boot.execution,
        live.backend_id,
        generation,
    );
    let waiting = (boot.patience.cancel).or_exit(core.driver.when_ended(&live.vm));
    let expected =
        crate::subsystems::ready_expectation(&description, core.driver.capabilities().backend);
    let hello = GuestHello {
        restore: None,
        settings,
    };
    let spec = description.spec();
    let wait = core.answer_wait(spec, boot.patience.until);
    let ready = core
        .bind_service(spec, &target, BindFor::Boot, wait.until, &waiting)
        .and_then(|_| {
            core.guest
                .wait_ready(&target, hello, &expected, wait.until, &waiting)
        });
    if let Err(error) = ready {
        let error = core.answer_failure(sandbox, wait, error, &waiting);
        return Err(end_after_failure(core, boot.operation, live, error));
    }
    core.driver.guest_answered(&live.vm);
    Ok(DiskBooted {
        live,
        target,
        record,
    })
}

/// Boots the row's checkpoint of the disks alone ([`boot_disks`]), has `set_up` give the guest
/// what its run needs, and applies the row's boot record again: the application starts last, the
/// row's SDK daemon beside it. A failure carries the handle of a VM that may run.
#[allow(clippy::result_large_err)]
pub(crate) fn cold_boot_vm<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    boot: &ColdBoot<'_>,
    guard: StartGuard<'_, D>,
    set_up: &dyn Fn(&GuestTarget, &D::Vm) -> Result<()>,
) -> std::result::Result<ColdBooted<D::Vm>, RestoreFailure<D::Vm>> {
    let row = boot.row;
    let DiskBooted {
        live,
        target,
        record,
    } = boot_disks(core, boot, guard)?;
    if let Err(error) = set_up(&target, &live.vm) {
        return Err(end_after_failure(core, boot.operation, live, error));
    }
    // The boot record again: the environment, then the application.
    let environment = match record.environment.as_ref() {
        Some(entries) => {
            match crate::entry::environment::deliver_start(
                core,
                &target,
                boot.operation,
                crate::subsystems::EnvironmentMode::Replace,
                entries,
                boot.patience.until,
            ) {
                Ok(delivered) => delivered.map(|delivered| delivered.view),
                Err(error) => return Err(end_after_failure(core, boot.operation, live, error)),
            }
        }
        None => None,
    };
    // A new agent guards as it does by default: the sandbox's own choice is told again.
    if let Some(early_kill) = row.record.early_kill {
        let bound = boot
            .patience
            .until
            .saturating_duration_since(Instant::now());
        if let Err(error) = core.guest.set_memory_guard(&target, early_kill, bound) {
            let error = crate::restore::guest_failure(row.sandbox_id, error);
            return Err(end_after_failure(core, boot.operation, live, error));
        }
    }
    if let Some(hooks) = record.hooks.as_ref()
        && let Err(error) = crate::entry::create::set_hooks(
            core,
            &target,
            boot.operation,
            hooks,
            boot.patience.until,
        )
    {
        return Err(end_after_failure(core, boot.operation, live, error));
    }
    let application = record.application.as_ref();
    let waiting = (boot.patience.cancel).or_exit(core.driver.when_ended(&live.vm));
    let patience = Patience {
        until: boot.patience.until,
        cancel: &waiting,
    };
    let launch = || match application {
        None => Ok(live),
        Some(application) => match crate::entry::create::start_application(
            core,
            &target,
            boot.operation,
            application,
            patience,
        ) {
            Ok(()) => Ok(live),
            Err(error) => Err(end_after_failure(core, boot.operation, live, error)),
        },
    };
    let daemon = || {
        crate::envd::bring_up_restored(
            core,
            &target,
            &row.record,
            record.environment.as_ref(),
            patience,
        )
    };
    let (live, envd) = match application {
        Some(_) => crate::envd::beside(daemon, launch)?,
        None => (launch()?, daemon()),
    };
    Ok(ColdBooted {
        live,
        environment,
        envd,
    })
}

#[cfg(test)]
#[path = "disk_pause.test.rs"]
mod tests;
