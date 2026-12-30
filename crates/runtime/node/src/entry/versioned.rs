//! A sandbox that keeps disk versions, at its start and at every door of a capture: what a
//! start may ask of them, and which captures would lose the disk.

use agentrun_domain::DiskVersionsSpec;
use agentrun_mounts::{CaptureKind, KEEPS_THE_DISK, KeptVersions, versions_verdict};
use agentrun_node_store::{SandboxEntry, SandboxRecord};
use agentrun_vmm_driver::Driver;

use crate::engine::{Core, DiskVersionsSection, VersionedDisk};
use crate::entry::version_imports::{DurableVersion, Wanted};
use crate::entry::{ExpiryAction, LifecyclePolicy, StartOptions};
use crate::error::{EngineError, NotCapturableSnafu, Result};

/// What the row's sandbox keeps versions of; none where it keeps none. A section that does not
/// read is an error, and never "keeps none": that answer would let a capture lose the disk.
pub(crate) fn section_of(record: &SandboxRecord) -> Result<Option<DiskVersionsSection>> {
    record
        .disk_versions
        .as_ref()
        .map(|section| crate::engine::journal::decode(section, "a row's disk versions"))
        .transpose()
}

/// What the row's sandbox keeps versions of, as a capture is judged by.
pub(crate) fn kept_of(record: &SandboxRecord) -> Result<KeptVersions> {
    Ok(section_of(record)?.map_or_else(KeptVersions::default, |section| section.kept()))
}

/// What a row's sandbox keeps versions of, for the record that the node answers: its mounts name
/// no data disk, and a caller that is not told would ask for a capture that loses it.
pub fn row_kept_versions(entry: &SandboxEntry) -> Result<KeptVersions> {
    kept_of(&entry.record)
}

/// Refuses the capture `capture` of the row's sandbox where it would lose a disk that keeps
/// versions, or take the sandbox from the node that has them: before anything is written down
/// or stopped. `archives`: its checkpoint goes to an archive, now or later.
pub(crate) fn keeps_the_disk(
    entry: &SandboxEntry,
    capture: CaptureKind,
    archives: bool,
) -> Result<()> {
    let kept = kept_of(&entry.record)?;
    match versions_verdict(kept, capture, archives) {
        None => Ok(()),
        Some(reason) => NotCapturableSnafu {
            sandbox: entry.sandbox_id,
            reason: format!("{}: {KEEPS_THE_DISK}", reason.as_str()),
        }
        .fail(),
    }
}

/// Refuses a lifecycle whose pause at the expiry keeps the disk alone, beside a data disk that
/// keeps versions: the pause could only be refused, and the sandbox would run past its end.
pub(crate) fn check_lifecycle(
    kept: KeptVersions,
    on_expiry: ExpiryAction,
    expiry_pause_kind: Option<&str>,
) -> Result<()> {
    if kept.data_disk
        && on_expiry == ExpiryAction::Pause
        && expiry_pause_kind == Some(crate::entry::disk_pause::FILESYSTEM_ONLY)
    {
        return Err(EngineError::invalid(format!(
            "an expiry that pauses to the disk alone, beside a data disk that keeps versions: \
             {KEEPS_THE_DISK}"
        )));
    }
    Ok(())
}

/// What a start that restores, or that takes warm stock, carries of disk versions: nothing. A
/// restored sandbox has the disks of its snapshot and keeps no versions.
pub(crate) fn check_restore(options: &StartOptions) -> Result<()> {
    if options.disk_versions.is_some() || versioned_mount(options).is_some() {
        return Err(EngineError::invalid(
            "disk versions are of a boot alone: a restored sandbox has the disks of its snapshot",
        ));
    }
    Ok(())
}

fn versioned_mount(options: &StartOptions) -> Option<&agentrun_mounts::Declaration> {
    (options.mounts.mounts)
        .iter()
        .find(|mount| mount.scratch().is_some_and(|disk| disk.versioned()))
}

/// Checks what a boot asks of disk versions, before the sandbox has a row: what can only fail
/// later is refused now. Answers the row's section; none where the sandbox keeps no versions.
pub(crate) fn check_boot<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: agentrun_identity::SandboxId,
    template: &crate::subsystems::ResolvedTemplate,
    lifecycle: &LifecyclePolicy,
    options: &StartOptions,
) -> Result<Option<DiskVersionsSection>> {
    let mut versioned = (options.mounts.mounts)
        .iter()
        .filter(|mount| mount.scratch().is_some_and(|disk| disk.versioned()));
    let data = versioned.next();
    if versioned.next().is_some() {
        return Err(EngineError::invalid(
            "at most one disk keeps versions: put what belongs together under one mount point",
        ));
    }
    let spec: Option<DiskVersionsSpec> = options.disk_versions;
    let root = spec.is_some_and(|spec| spec.root);
    let root_origin = spec.and_then(|spec| spec.root_from_version);
    if data.is_none() && !root && root_origin.is_none() {
        return match spec {
            Some(_) => Err(EngineError::invalid(
                "rules of disk versions are named and no disk keeps versions",
            )),
            None => Ok(None),
        };
    }
    let matrix = core.driver.capabilities();
    if !matrix.disk_versions {
        return Err(unsupported(format!(
            "disk versions on a {} guest: its backend cuts no running disk",
            matrix.backend
        )));
    }
    if let Some(version) = root_origin {
        core.check_root_origin(sandbox, version, template)?;
    }
    let origin = data
        .and_then(|mount| mount.scratch())
        .and_then(|disk| Some((disk.from_version?, disk.size_bytes)));
    let durable = origin.and_then(|(version, _)| options.durable_of(version));
    let origin_document = durable.map(|durable| durable.document.clone());
    let origin_document_bytes = durable.and_then(DurableVersion::document_bytes);
    if let Some((version, size_bytes)) = origin {
        let wanted = Wanted {
            version,
            size_bytes,
            document: origin_document.as_deref(),
        };
        core.check_data_origin(sandbox, wanted, &template.reference, root_origin)?;
    }
    let rules = spec.map(|spec| spec.rules).unwrap_or_default();
    rules
        .check()
        .map_err(|error| EngineError::invalid(error.to_string()))?;
    if options
        .archive_target
        .as_deref()
        .is_some_and(|target| target != "none")
        || options.archive_after_secs.is_some()
        || options.replica_period_secs.is_some()
    {
        return Err(EngineError::invalid(format!(
            "an archive target, an archive delay or a replica period, beside disk versions: \
             neither carries them; {KEEPS_THE_DISK}"
        )));
    }
    let section = DiskVersionsSection {
        data: data.and_then(|mount| {
            Some(VersionedDisk {
                mount: mount.name().to_string(),
                size_bytes: mount.scratch()?.size_bytes,
                origin: mount.scratch()?.from_version,
                origin_document,
                origin_document_bytes,
            })
        }),
        root,
        root_origin,
        rules,
    };
    check_lifecycle(
        section.kept(),
        lifecycle.on_expiry,
        lifecycle.expiry_pause_kind.as_deref(),
    )?;
    Ok(Some(section))
}

fn unsupported(what: impl Into<String>) -> EngineError {
    EngineError::Unsupported {
        what: what.into(),
        location: snafu::location!(),
    }
}

#[cfg(test)]
#[path = "versioned.test.rs"]
mod tests;
