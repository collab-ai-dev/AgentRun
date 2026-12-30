//! What a pause and a snapshot share: the checkpoint directory, built as `.<name>.tmp` and
//! renamed into place; the test of a checkpoint sealed on disk; the capture failure table by the
//! driver's disposition; and the two-step seal (the node database's record of the checkpoint,
//! then the shard's commit that decides the step).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_error::Disposition;
use agentrun_identity::{ArtifactId, BackendId, OperationId, SandboxId};
use agentrun_node_store::{ArtifactRow, BodyCodec, SandboxEntry, SealingStep, WriterUse};
use agentrun_vmm_driver::{Capture, Driver};
use snafu::ResultExt;

use crate::engine::{CheckpointRecord, Core, ErrorRecord};
use crate::error::{EngineError, IoSnafu, Result, StoreSnafu};
use crate::kp;
use crate::restore::describe;

/// A capture that succeeded, its files in their final directory.
#[derive(Debug)]
pub(crate) struct Captured {
    pub capture: Capture,
    pub directory: PathBuf,
}

/// The final and the staging directory of a capture of `backend` (the run of `sandbox` at
/// `generation`) under `operation`, in the run's shard: the VMM's capture and the checkpoint
/// share its filesystem.
pub(crate) fn capture_dirs<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    generation: agentrun_identity::ExecutionGeneration,
    backend: BackendId,
    operation: OperationId,
) -> (PathBuf, PathBuf) {
    let name = format!("{backend}-{operation}");
    let root = core.snapshots_dir_of(sandbox, generation);
    (root.join(&name), root.join(format!(".{name}.tmp")))
}

/// Makes the staging directory empty.
pub(crate) fn prepare_staging(staging: &Path) -> Result<()> {
    let make = || -> io::Result<()> {
        match fs::remove_dir_all(staging) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        fs::create_dir_all(staging)
    };
    make().context(IoSnafu {
        what: "prepare a checkpoint's staging directory",
        path: staging.to_path_buf(),
    })
}

/// Renames a staged capture into place.
pub(crate) fn place(staging: &Path, directory: &Path) -> Result<()> {
    fs::rename(staging, directory).context(IoSnafu {
        what: "place a checkpoint",
        path: directory.to_path_buf(),
    })
}

/// Whether the capture of `directory` is sealed on disk: its manifest exists and decodes. A
/// whole capture a crash left staged is placed first, so the guest's checkpoint is not lost.
pub(crate) fn sealed_on_disk<D: Driver + 'static>(
    core: &Core<D>,
    directory: &Path,
    staging: &Path,
) -> bool {
    if describe(core, directory).is_some() {
        return true;
    }
    if staging.exists() && describe(core, staging).is_some() {
        return match fs::rename(staging, directory) {
            Ok(()) => describe(core, directory).is_some(),
            Err(error) => {
                tracing::warn!(staging = %staging.display(), %error, "a staged checkpoint was not placed");
                false
            }
        };
    }
    false
}

/// What a capture that failed at the VMM call leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaptureFate {
    /// The VM runs on (`not_applied`, `still_running`): the row stays `running` with its
    /// backend; the operation ends `not_applied` with its cause.
    RunsOn,
    /// The VM is gone: the row is quarantined with its backend cleared, the operation in doubt.
    Gone,
    /// The capture applied or its outcome is unknown: the row is quarantined with its backend
    /// kept, the operation in doubt.
    InDoubt,
}

/// The capture failure table by the driver's disposition.
pub(crate) fn fate(disposition: Disposition) -> CaptureFate {
    match disposition {
        Disposition::NotApplied | Disposition::StillRunning => CaptureFate::RunsOn,
        Disposition::Gone => CaptureFate::Gone,
        Disposition::Applied | Disposition::Indeterminate => CaptureFate::InDoubt,
    }
}

/// The error a capture in doubt answers: ambiguous and retryable.
pub(crate) fn in_doubt_error(sandbox: SandboxId) -> ErrorRecord {
    ErrorRecord::new(
        agentrun_error::InternalCode::Ambiguous,
        format!("the capture of {sandbox} has an unknown outcome"),
        true,
    )
}

/// The checkpoint record of a capture of `entry`. The scratch disks that the capture dropped are
/// named in the checkpoint first, so that its files say it too.
pub(crate) fn checkpoint_record(
    entry: &SandboxEntry,
    operation: OperationId,
    captured: &Captured,
    disk_chain: Option<serde_json::Value>,
) -> Result<CheckpointRecord> {
    let record = &entry.record;
    let scratch = crate::entry::capture_mounts::dropped_scratch(entry, &captured.capture);
    if let Some(disks) = &scratch {
        crate::entry::carried_scratch::write(&captured.directory, disks)?;
    }
    Ok(CheckpointRecord {
        sandbox_id: entry.sandbox_id,
        operation_id: operation,
        directory: captured.directory.display().to_string(),
        template: record.start.template_version.clone(),
        boot_shape: record.boot_shape,
        size: captured.capture.description.spec().size,
        disk_mib: crate::engine::demand_of(record).disk_mib,
        memory_form: "image".to_owned(),
        before_checkpoint: record.before_checkpoint,
        after_restore: record.after_restore,
        agent_wire: record.agent_wire,
        cpu_template: record.cpu_template.clone(),
        memory_base: record.memory_base,
        tenancy: record.tenancy.0,
        generation: record.execution_generation.0,
        disk_chain,
        memory_chain: None,
        toolkits: crate::entry::toolkits::row_toolkits(entry),
        scratch,
        envd: crate::envd::CapturedEnvd::of(record),
        layout: sealed_layout(&captured.directory),
    })
}

/// The files of a sealed closure, as its record keeps them; none where the directory does not
/// list, whose publication then reads the closure as it lies.
pub(crate) fn sealed_layout(directory: &std::path::Path) -> Option<Vec<(String, u64)>> {
    match crate::entry::publish::closure_files(directory) {
        Ok(files) => Some(files),
        Err(error) => {
            tracing::warn!(directory = %directory.display(), %error, "a sealed closure's files were not listed");
            None
        }
    }
}

/// The first step of a seal: the node database records the checkpoint, under its writer alone,
/// while the step registers as sealing. The guard is dropped after the shard's commit.
pub(crate) fn record_checkpoint<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    artifact_id: ArtifactId,
    kind: &str,
    record: &CheckpointRecord,
    operation: &OperationId,
) -> Result<agentrun_node_store::SealGuard> {
    record_checkpoint_with(core, artifact_id, kind, record, operation, None)
}

/// The first step of a seal that owes an archive: the checkpoint's record and its archive, in
/// one transaction of the node database.
pub(crate) fn record_checkpoint_with<D: Driver + 'static>(
    core: &Arc<Core<D>>,
    artifact_id: ArtifactId,
    kind: &str,
    record: &CheckpointRecord,
    operation: &OperationId,
    archive: Option<&agentrun_node_store::ArchiveRow>,
) -> Result<agentrun_node_store::SealGuard> {
    core.check_alive()?;
    let guard = core.store.begin_sealing(SealingStep {
        sandbox_id: record.sandbox_id,
        artifact_id,
        directory: record.directory.clone(),
    });
    let body = BodyCodec::json("artifacts", record).context(StoreSnafu)?;
    let row = ArtifactRow {
        artifact_id,
        kind: kind.to_owned(),
        created_at_ms: core.now_ms(),
        body,
    };
    kp::before_commit(operation);
    core.store
        .node()
        .write(WriterUse::StepRecords, |txn| {
            txn.put_artifact(&row)?;
            if let Some(archive) = archive {
                txn.put_archive(archive)?;
            }
            Ok(())
        })
        .context(StoreSnafu)?;
    kp::after_commit(operation);
    Ok(guard)
}

/// Takes the manifest out of a checkpoint whose guest is to run again. Without it no start of the
/// node takes the checkpoint for a whole one: its memory would go with disks that the guest wrote
/// after it. Its other files stay until the guest runs.
pub(crate) fn unmake_checkpoint<D: Driver + 'static>(core: &Core<D>, directory: &Path) {
    let files = [
        core.driver.checkpoint_manifest_file(),
        Some(crate::entry::disk_pause::DISK_CHECKPOINT_FILE),
    ];
    for file in files.into_iter().flatten() {
        match fs::remove_file(directory.join(file)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                tracing::warn!(directory = %directory.display(), file, %error, "a checkpoint that is taken back keeps its manifest");
            }
            _ => {}
        }
    }
}

/// Removes a checkpoint's files: its backend's, then its directory.
pub(crate) fn remove_checkpoint<D: Driver + 'static>(
    core: &Core<D>,
    operation: OperationId,
    directory: &Path,
) -> std::result::Result<(), EngineError> {
    if let Err(error) = core.driver.delete_snapshot(operation, directory) {
        tracing::debug!(directory = %directory.display(), %error, "the backend kept a checkpoint's files");
    }
    if let Err(error) = core.assembly.release_checkpoint(directory) {
        tracing::warn!(directory = %directory.display(), %error, "a checkpoint's hold was not released");
    }
    match fs::remove_dir_all(directory) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(EngineError::Io {
            what: "remove a checkpoint",
            path: directory.to_path_buf(),
            error,
            location: snafu::location!(),
        }),
        _ => Ok(()),
    }
}

/// Has the running guest of `sandbox` trim its disks before a capture of `operation`, so the
/// blocks it deleted are in no checkpoint, seal or publication: one `fstrim` within the startup
/// build's trim budget. A trim never fails its capture: one that did not run, or was not
/// answered, is counted and logged.
pub(crate) fn trim_before_capture<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    operation: OperationId,
) {
    use agentrun_guest_wire::operations::{ReclaimResult, ReclaimStep};

    use crate::metrics::{METRICS, PHASES, PhaseLabel};
    let Some(entry) = core.row(&sandbox) else {
        return;
    };
    if entry.state != agentrun_node_store::NodeState::Running {
        return;
    }
    let Some((backend, generation)) = core.live.filed(&sandbox) else {
        return;
    };
    let Some(target) = core.target(&entry, backend, generation) else {
        return;
    };
    let plan = &core.settings.startup_build;
    let request = crate::entry::startup::trim_request(generation.0, plan);
    let started = std::time::Instant::now();
    let answered = core.guest.reclaim(
        &target,
        &format!("{operation}:capture-trim"),
        &request,
        crate::entry::startup::reclaim_bound(plan.trim_budget, 1),
    );
    PHASES.observe(PhaseLabel::CaptureTrim, started.elapsed());
    match answered {
        Ok(outcomes) => match outcomes
            .iter()
            .find(|done| done.step == ReclaimStep::Fstrim)
        {
            Some(done) => {
                METRICS
                    .capture_trim_bytes_total
                    .add(done.bytes.unwrap_or(0));
                if done.outcome != ReclaimResult::Ran {
                    METRICS.capture_trims_unfinished_total.inc();
                    tracing::info!(%sandbox, outcome = ?done.outcome, "a capture's trim did not run to its end");
                }
            }
            None => {
                METRICS.capture_trims_failed_total.inc();
                tracing::info!(%sandbox, "a capture's trim answered no fstrim");
            }
        },
        Err(error) => {
            METRICS.capture_trims_failed_total.inc();
            tracing::info!(%sandbox, %error, "a capture's trim was not answered");
        }
    }
}

#[cfg(test)]
#[path = "capture.test.rs"]
mod tests;
