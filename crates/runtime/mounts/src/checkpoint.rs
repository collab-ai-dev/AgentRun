//! A checkpoint of a VM with live filesystems: the guest unmounts each strictly, the driver
//! detaches each device and waits until the guest reports it absent, the VMM snapshots, and the
//! driver attaches each again for the guest to mount. No snapshot carries a live filesystem's
//! data. A detach that fails rolls back what it detached; a rollback that fails is
//! `indeterminate`, and the engine quarantines the sandbox.

use std::fmt;

use agentrun_domain::GuestPath;
use agentrun_error::BoxError;
use agentrun_identity::{OperationId, ProcessEpoch};
use agentrun_vmm_driver::{Driver, DriverError, EndpointOwner};
use agentrun_vmm_ir::{CapabilityMatrix, FsAttachment, GuestOs};
use snafu::ResultExt;

use crate::attachment::{AttachmentRecord, Binding};
use crate::declaration::MountSet;
use crate::error::{
    DriverSnafu, GuestSnafu, IndeterminateSnafu, MountError, Result, conflict, unsupported,
};

/// Refuses a checkpoint of a set with live filesystems where one has a DAX window, or where the
/// backend has no hotplug and vhost-user for the guest.
pub fn check_live_fs_checkpoint(
    set: &MountSet,
    matrix: &CapabilityMatrix,
    os: GuestOs,
) -> Result<()> {
    let mut filesystems = set.filesystems().peekable();
    if filesystems.peek().is_none() {
        return Ok(());
    }
    if let Some(windowed) =
        filesystems.find(|d| d.device_profile().is_some_and(|p| p.dax().is_window()))
    {
        return unsupported(
            "a checkpoint with live filesystems",
            format!("filesystem `{}` has a DAX window", windowed.name()),
        );
    }
    if !(matrix.hotplug.available(os, true) && matrix.vhost_user_fs.available(os, true)) {
        return unsupported(
            "a checkpoint with live filesystems",
            format!(
                "{} has no hotplug of vhost-user-fs for this guest",
                matrix.backend
            ),
        );
    }
    Ok(())
}

/// A live filesystem of a running VM: its device and where the guest mounts it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LiveFilesystem {
    pub device: FsAttachment,
    pub guest_path: GuestPath,
    pub read_only: bool,
}

impl LiveFilesystem {
    /// The live filesystem an armed attachment holds, where it binds one.
    pub fn of(record: &AttachmentRecord) -> Option<Self> {
        let Some(Binding::Filesystem { tag, socket }) = &record.binding else {
            return None;
        };
        let profile = record.declaration.device_profile()?;
        Some(LiveFilesystem {
            device: FsAttachment {
                tag: tag.clone(),
                socket: socket.clone(),
                num_queues: profile.request_queues(),
                queue_size: profile.queue_size(),
            },
            guest_path: record.declaration.guest_path().clone(),
            read_only: record.declaration.read_only(),
        })
    }
}

/// A strict unmount the guest refused.
#[derive(Debug)]
pub enum GuestUnmount {
    /// Processes hold the mount; up to eight are named.
    Busy(Vec<String>),
    /// The unmount failed otherwise.
    Failed(BoxError),
}

/// The guest agent's steps around a checkpoint.
pub trait GuestFilesystems {
    /// Unmounts a filesystem without `MNT_DETACH`, so a busy mount refuses.
    fn unmount(&self, tag: &str, guest_path: &GuestPath) -> std::result::Result<(), GuestUnmount>;

    /// Waits until the guest reports the device of `tag` absent.
    fn wait_absent(&self, tag: &str) -> std::result::Result<(), BoxError>;

    /// Mounts a filesystem again.
    fn mount(
        &self,
        tag: &str,
        guest_path: &GuestPath,
        read_only: bool,
    ) -> std::result::Result<(), BoxError>;
}

/// The VM's filesystem devices.
pub trait FsDevices {
    /// Detaches the device of `tag`.
    fn detach(&self, tag: &str) -> std::result::Result<(), DriverError>;

    /// Attaches a device again.
    fn attach(&self, device: &FsAttachment) -> std::result::Result<(), DriverError>;
}

/// A VM's filesystem devices through its driver, each socket lent from the owner the node holds.
pub struct DriverFsDevices<'a, D: Driver> {
    pub driver: &'a D,
    pub vm: &'a D::Vm,
    pub operation: OperationId,
    /// This control process's epoch, which lends the sockets.
    pub epoch: ProcessEpoch,
    /// Each device's socket, by tag.
    pub sockets: &'a [(String, EndpointOwner)],
}

impl<D: Driver> fmt::Debug for DriverFsDevices<'_, D> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DriverFsDevices")
            .field("vm", &self.vm)
            .field("operation", &self.operation)
            .finish_non_exhaustive()
    }
}

impl<D: Driver> FsDevices for DriverFsDevices<'_, D> {
    fn detach(&self, tag: &str) -> std::result::Result<(), DriverError> {
        self.driver.detach_fs(self.operation, self.vm, tag)
    }

    fn attach(&self, device: &FsAttachment) -> std::result::Result<(), DriverError> {
        let Some((_, owner)) = self.sockets.iter().find(|(tag, _)| *tag == device.tag) else {
            return Err(DriverError::unsupported(
                "attach_fs",
                format!("the node holds no socket for filesystem `{}`", device.tag),
            ));
        };
        let socket = owner.lend(self.epoch)?;
        self.driver
            .attach_fs(self.operation, self.vm, device, socket)
    }
}

/// Steps 2 and 3 of the checkpoint: the guest unmounts each filesystem, then the driver detaches
/// each device and waits until the guest reports it absent. A failure rolls back what was done;
/// a busy filesystem is a conflict naming its holders, with the guest running on.
pub fn detach_live_filesystems(
    devices: &dyn FsDevices,
    guest: &dyn GuestFilesystems,
    filesystems: &[LiveFilesystem],
) -> Result<()> {
    for (i, fs) in filesystems.iter().enumerate() {
        let refused = match guest.unmount(&fs.device.tag, &fs.guest_path) {
            Ok(()) => continue,
            Err(refused) => refused,
        };
        remount(guest, &filesystems[..i])?;
        return match refused {
            GuestUnmount::Busy(holders) => conflict(
                format!(
                    "filesystem `{}` is held by {}",
                    fs.device.tag,
                    holders.join(", ")
                ),
                "a busy filesystem refuses the checkpoint",
            ),
            GuestUnmount::Failed(source) => Err(source).context(GuestSnafu {
                verb: "unmount",
                tag: fs.device.tag.clone(),
            }),
        };
    }
    for (i, fs) in filesystems.iter().enumerate() {
        let detached = devices
            .detach(&fs.device.tag)
            .context(DriverSnafu {
                verb: "detach a filesystem",
            })
            .and_then(|()| {
                guest.wait_absent(&fs.device.tag).context(GuestSnafu {
                    verb: "report absent",
                    tag: fs.device.tag.clone(),
                })
            });
        if let Err(error) = detached {
            // A device whose detach was asked may be gone: attach it again with the others.
            let undone = if matches!(error, MountError::Guest { .. }) {
                &filesystems[..=i]
            } else {
                &filesystems[..i]
            };
            reattach(devices, undone)?;
            remount(guest, filesystems)?;
            return Err(error);
        }
    }
    Ok(())
}

/// Step 6: the driver attaches each device again and the guest mounts it. A failure leaves the
/// guest without a filesystem it had: `indeterminate`.
pub fn reattach_live_filesystems(
    devices: &dyn FsDevices,
    guest: &dyn GuestFilesystems,
    filesystems: &[LiveFilesystem],
) -> Result<()> {
    reattach(devices, filesystems)?;
    remount(guest, filesystems)
}

fn reattach(devices: &dyn FsDevices, filesystems: &[LiveFilesystem]) -> Result<()> {
    for fs in filesystems {
        if let Err(error) = devices.attach(&fs.device) {
            tracing::error!(tag = %fs.device.tag, ?error, "a filesystem device could not be attached again");
            return IndeterminateSnafu {
                what: format!("the attach of filesystem `{}`", fs.device.tag),
            }
            .fail();
        }
    }
    Ok(())
}

fn remount(guest: &dyn GuestFilesystems, filesystems: &[LiveFilesystem]) -> Result<()> {
    for fs in filesystems {
        if let Err(error) = guest.mount(&fs.device.tag, &fs.guest_path, fs.read_only) {
            tracing::error!(tag = %fs.device.tag, ?error, "a filesystem could not be mounted again");
            return IndeterminateSnafu {
                what: format!("the mount of filesystem `{}`", fs.device.tag),
            }
            .fail();
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "checkpoint.test.rs"]
mod tests;
