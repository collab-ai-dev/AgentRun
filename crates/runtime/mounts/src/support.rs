//! What a backend serves of each source, which start may carry which mounts, and the
//! compatibility fingerprint of a checkpoint's filesystem devices.

use agentrun_vmm_ir::{Backend, CapabilityMatrix, GuestOs, HostPath};

use crate::declaration::{Dax, Declaration, ExportId, MountSet, Source, SourceKind};
use crate::error::{Result, invalid, unsupported};

/// What a backend does with a source.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Support {
    /// The backend serves it.
    Served,
    /// Accepted, and no guest mounts it (the simulated backend's scratch disks).
    AcceptedUnmounted,
    /// Accepted with a warning: the node mediates nothing (an in-band mount).
    AcceptedWarned,
    /// Refused at admission.
    Refused(&'static str),
}

/// What `matrix`'s backend does with a source of `kind` for a guest of `os`.
pub fn backend_support(matrix: &CapabilityMatrix, os: GuestOs, kind: SourceKind) -> Support {
    match kind {
        SourceKind::InBand => Support::AcceptedWarned,
        SourceKind::Ephemeral => match matrix.backend {
            Backend::Firecracker => Support::Served,
            Backend::Simulated => Support::AcceptedUnmounted,
            Backend::CloudHypervisor if os == GuestOs::Linux => Support::Served,
            Backend::CloudHypervisor => {
                Support::Refused("the backend gives scratch disks to Linux guests alone")
            }
        },
        SourceKind::HostDirectory | SourceKind::ExternalSocket => {
            if matrix.vhost_user_fs.available(os, true) {
                Support::Served
            } else {
                Support::Refused("the backend has no vhost-user-fs for this guest")
            }
        }
        SourceKind::Provider => match matrix.backend {
            Backend::Firecracker => Support::Served,
            Backend::CloudHypervisor | Backend::Simulated => {
                Support::Refused("live mounts are served over the native network alone")
            }
        },
    }
}

/// Checks a start's mounts against the backend. A live mount needs the VM's network. Answers the
/// mounts accepted with a warning.
pub fn check_backend<'a>(
    set: &'a MountSet,
    matrix: &CapabilityMatrix,
    os: GuestOs,
    networked: bool,
) -> Result<Vec<&'a Declaration>> {
    let mut warned = Vec::new();
    for declaration in set {
        match backend_support(matrix, os, declaration.kind()) {
            Support::Refused(reason) => {
                return unsupported(
                    "a mount",
                    format!(
                        "{} mount `{}` on {}: {reason}",
                        declaration.kind(),
                        declaration.name(),
                        matrix.backend
                    ),
                );
            }
            Support::AcceptedWarned => warned.push(declaration),
            Support::Served | Support::AcceptedUnmounted => {}
        }
        if declaration.kind() == SourceKind::Provider && !networked {
            return unsupported(
                "a live mount",
                format!("mount `{}` needs the VM's network", declaration.name()),
            );
        }
    }
    Ok(warned)
}

/// Checks each mount of a path of the host: the operator lists the path itself. A path below a
/// listed directory is not enough, since a guest that writes the directory could turn it into a
/// link to anywhere.
pub fn check_host_paths(set: &MountSet, listed: &[HostPath]) -> Result<()> {
    for declaration in set {
        let path = match declaration.source() {
            Source::HostDirectory(directory) => &directory.path,
            Source::ExternalSocket(socket) => &socket.socket_path,
            Source::Ephemeral(_) | Source::Provider(_) | Source::InBand(_) => continue,
        };
        if !listed.contains(path) {
            return invalid(
                "a mount",
                format!(
                    "mount `{}`: this node lets no sandbox mount {path}",
                    declaration.name()
                ),
            );
        }
    }
    Ok(())
}

/// A start, as the mounts it may carry see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StartKind {
    /// A boot: the template's mounts and the request's.
    Boot,
    /// A restore of a startup checkpoint or of a checkpoint: the request adds live mounts alone.
    Restore,
    /// A build of warm stock: stock is built with no request mount.
    WarmStockBuild,
    /// A take of warm stock: the stock's mounts as built, and the request's live mounts.
    Take,
    /// A restore from another node or from an archive: the record's live mounts alone.
    MovedRestore,
}

/// Checks the request's mounts against what the start may carry. The template's mounts are
/// carried by every start.
pub fn check_start(kind: StartKind, request: &[Declaration]) -> Result<()> {
    match kind {
        StartKind::Boot => Ok(()),
        StartKind::WarmStockBuild => match request.first() {
            Some(declaration) => unsupported(
                "a mount of warm stock",
                format!(
                    "stock is built with no request mount; `{}` is one",
                    declaration.name()
                ),
            ),
            None => Ok(()),
        },
        StartKind::Restore | StartKind::Take | StartKind::MovedRestore => {
            match request.iter().find(|d| d.kind() != SourceKind::Provider) {
                Some(declaration) => unsupported(
                    "a mount of a restore",
                    format!(
                        "a restore or a take adds live mounts alone; `{}` is a {} mount",
                        declaration.name(),
                        declaration.kind()
                    ),
                ),
                None => Ok(()),
            }
        }
    }
}

/// What a checkpoint's compatibility pins of a filesystem device.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeviceFingerprint {
    /// The tag: the mount's name.
    pub tag: String,
    /// The export identity: an external daemon's, where it names one.
    pub export: Option<ExportId>,
    pub kind: SourceKind,
    pub read_only: bool,
    pub dax: Dax,
    pub request_queues: u16,
    pub queue_size: u16,
}

/// The fingerprints of a set's filesystem devices, in tag order.
pub fn device_fingerprints(set: &MountSet) -> Vec<DeviceFingerprint> {
    set.filesystems()
        .filter_map(|declaration| {
            let profile = declaration.device_profile()?;
            let export = match declaration.source() {
                Source::ExternalSocket(socket) => socket.export_id.clone(),
                _ => None,
            };
            Some(DeviceFingerprint {
                tag: declaration.name().to_string(),
                export,
                kind: declaration.kind(),
                read_only: declaration.read_only(),
                dax: profile.dax(),
                request_queues: profile.request_queues(),
                queue_size: profile.queue_size(),
            })
        })
        .collect()
}

/// Checks a checkpoint's filesystem devices against a restore's: a checkpoint whose device
/// mounts differ fails the compatibility check.
pub fn check_device_compatibility(
    checkpoint: &[DeviceFingerprint],
    restore: &[DeviceFingerprint],
) -> Result<()> {
    if checkpoint != restore {
        return unsupported(
            "a restore",
            "the checkpoint's filesystem devices differ from the restore's",
        );
    }
    Ok(())
}

#[cfg(test)]
#[path = "support.test.rs"]
mod tests;
