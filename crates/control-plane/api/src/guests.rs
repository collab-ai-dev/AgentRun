//! What the guests of a template or of a node cannot be asked, refused before anything is written,
//! charged or placed. The node refuses the same: this answers sooner, and names what was asked.

use agentrun_api::models as public;
use agentrun_artifact_format::profile::{self, LINUX, UNIMPLEMENTED};
use agentrun_artifact_format::{
    Architecture, Boot, Firmware, GuestOperation, GuestProfile, Os, Platform, Runtime,
    SectorGeometry, VmShape,
};
use agentrun_error::PublicCode;
use agentrun_identity::ObjectDigest;
use agentrun_internal_api::models::{self as internal, template_platform};

use crate::error::{ApiError, Result};

/// The runtime a version's record names, as the document it was read from does; none where the
/// firmware it names has no digest.
pub(crate) fn runtime_of(record: &internal::TemplateRuntime) -> Option<Runtime> {
    let os = match record.platform.os {
        template_platform::Os::Linux => Os::Linux,
        template_platform::Os::Android => Os::Android,
        template_platform::Os::Windows => Os::Windows,
        template_platform::Os::Macos => Os::Macos,
    };
    let architecture = match record.platform.architecture {
        template_platform::Architecture::X8664 => Architecture::X86_64,
        template_platform::Architecture::Aarch64 => Architecture::Aarch64,
    };
    let boot = match &record.boot {
        internal::TemplateRuntimeBoot::TemplateKernelBoot(_) => Boot::LinuxKernel,
        internal::TemplateRuntimeBoot::TemplateFirmwareBoot(boot) => Boot::Uefi {
            firmware: Firmware {
                sha256: ObjectDigest::parse(&format!("sha256:{}", boot.firmware.sha256)).ok()?,
                size_bytes: boot.firmware.size_bytes,
            },
            disk: SectorGeometry {
                logical_sector_bytes: boot.disk.logical_sector_bytes,
                physical_sector_bytes: boot.disk.physical_sector_bytes,
            },
            vm_shape: boot.vm_shape.as_ref().map(|shape| VmShape {
                vcpus: shape.vcpus,
                memory_mib: shape.memory_mib,
            }),
        },
    };
    Some(Runtime {
        platform: Platform { os, architecture },
        boot,
    })
}

/// The profile of the guests of a version whose record names `runtime`; Linux ones where it names
/// none.
pub(crate) fn profile_of(runtime: Option<&internal::TemplateRuntime>) -> &'static GuestProfile {
    match runtime {
        None => &LINUX,
        Some(runtime) => runtime_of(runtime).map_or(&UNIMPLEMENTED, |runtime| runtime.profile()),
    }
}

/// The profile of the guests of a node that states `capabilities`; Linux ones where it states no
/// other system.
pub(crate) fn profile_among(capabilities: &[String]) -> &'static GuestProfile {
    (capabilities.iter())
        .filter_map(|capability| capability.strip_prefix("guest."))
        .find_map(profile::of_system)
        .unwrap_or(&LINUX)
}

/// Refuses `operation` where guests of `profile` cannot do it.
pub(crate) fn admit(profile: &GuestProfile, operation: GuestOperation) -> Result<()> {
    profile
        .require(operation)
        .map_err(|why| ApiError::refused(PublicCode::UnsupportedCombination, why))
}

/// Refuses each of `asked` that is asked and that guests of `profile` cannot do.
fn admit_all<const N: usize>(
    profile: &GuestProfile,
    asked: [(GuestOperation, bool); N],
) -> Result<()> {
    (asked.into_iter())
        .filter(|(_, asked)| *asked)
        .try_for_each(|(operation, _)| admit(profile, operation))
}

fn any<T>(items: Option<&Vec<T>>) -> bool {
    items.is_some_and(|items| !items.is_empty())
}

/// Refuses what the registered `start` of a version asks of its guests, which are of `profile`,
/// and where it `mounts` anything, by a slot or a scratch disk, that.
pub(crate) fn check_version(
    profile: &GuestProfile,
    start: Option<&public::TemplateStart>,
    mounts: bool,
) -> Result<()> {
    admit_all(
        profile,
        [
            (GuestOperation::Mount, mounts),
            (
                GuestOperation::TemplateStart,
                start.is_some_and(|start| {
                    !start.argv.is_empty() || start.envd == Some(true) || any(start.prime.as_ref())
                }),
            ),
            (
                GuestOperation::Hooks,
                start.is_some_and(|start| start.hooks.is_some()),
            ),
            (
                GuestOperation::Environment,
                start.is_some_and(|start| !start.env.is_empty()),
            ),
        ],
    )
}

/// Refuses what `request` asks of guests of `profile`.
pub(crate) fn check_create(
    profile: &GuestProfile,
    request: &public::CreateSandboxRequest,
    lifecycle: &internal::LifecyclePolicy,
) -> Result<()> {
    let resizes = match &request.source {
        public::CreateSource::BootSource(boot) => {
            boot.vcpus_resize.is_some() || boot.mem_resize.is_some()
        }
        public::CreateSource::RestoreSource(_) => false,
    };
    admit_all(
        profile,
        [
            (
                GuestOperation::Mount,
                any(request.mounts.as_ref())
                    || any(request.toolkits.as_ref())
                    || request.exports.is_some()
                    || request.data_disk.is_some()
                    || request.disk_versions.is_some(),
            ),
            (GuestOperation::Resize, resizes),
            (
                GuestOperation::TemplateStart,
                request.restart_application == Some(true),
            ),
            (
                GuestOperation::Environment,
                request.env.as_ref().is_some_and(|env| !env.is_empty()),
            ),
            (
                GuestOperation::DiskSnapshot,
                lifecycle.expiry_pause_kind == Some(internal::PauseKind::FilesystemOnly),
            ),
        ],
    )?;
    if request.memory_guard.is_some() && !profile.reclaim {
        return Err(ApiError::refused(
            PublicCode::UnsupportedCombination,
            "memory_guard: the guest runtime does not support a memory guard",
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "guests.test.rs"]
mod tests;
