//! A served read-only device as a drive's base: the device's alias in the VM's directory (a
//! symbolic link to its block device node, which a jailed VMM's start makes a node of the same
//! device in place: the VMM opens no node of `/dev`) and a device descriptor that binds a writer
//! to that one incarnation of the device. The descriptor's inode is the VM's lease of the device:
//! the VM's directory keeps it while the VM lives, and the VMM checks the binding at its open.

use std::fs;
use std::os::fd::AsFd;
use std::path::Path;

use agentrun_block_sys::{BlockIdentity, ExpectedDevice};
use agentrun_cow::DeviceDescriptor;
use agentrun_cow::device::DeviceRecord;
use snafu::{ResultExt, ensure};

use crate::error::{DeviceSnafu, FormatSnafu, IoSnafu, RefusedSnafu, Result};
use crate::root::VmDir;

/// The alias of drive `index`'s served device in a VM's directory.
pub fn device_alias(index: u32) -> String {
    format!("drive-{index}.device")
}

/// The descriptor of drive `index`'s served device in a VM's directory.
pub fn device_descriptor_name(index: u32) -> String {
    format!("drive-{index}.base")
}

/// The incarnation of the read-only block device `device` is open on, as a descriptor binds
/// it: its number, its size and its disk sequence. Refuses a writable device.
///
/// Linux only; elsewhere the block layer's `unsupported`.
pub fn identify_device(device: &impl AsFd) -> Result<ExpectedDevice> {
    let identity = BlockIdentity::read(device).context(DeviceSnafu)?;
    ensure!(
        identity.read_only,
        RefusedSnafu {
            reason: "a served device is read-only",
        }
    );
    Ok(ExpectedDevice {
        device_number: identity.device_number,
        size: identity.size.0,
        disk_sequence: identity.disk_sequence,
    })
}

/// The alias of a served memory device in a VM's directory.
pub const MEMORY_DEVICE_ALIAS: &str = "memory.device";

/// Binds the served device at `node` (its block device node), whose incarnation is `device`
/// and whose content is `content` (the assembly digest of the chain it serves), into `vm` as
/// drive `index`'s base: the alias links the node, and the descriptor names the alias. Answers
/// the descriptor's name, which a writer stands on ([`crate::BaseSource::Device`]).
pub fn bind_device(
    vm: &VmDir,
    index: u32,
    node: &Path,
    device: ExpectedDevice,
    content: [u8; 32],
) -> Result<String> {
    let name = device_descriptor_name(index);
    bind(vm, &device_alias(index), &name, node, device, content)?;
    Ok(name)
}

/// Binds the served memory device at `node`, whose content is `content` (the digest of the
/// chain it serves), into `vm` as the base `descriptor` a memory writer stands on: the alias
/// [`MEMORY_DEVICE_ALIAS`] links the node, and the descriptor names the alias and the device's
/// incarnation as the node finds it. A memory device need not be read-only: the VMM maps it
/// privately, and a writer only reads its base. Answers the device's size.
///
/// Linux only; elsewhere the block layer's `unsupported`.
pub fn bind_memory_device(
    vm: &VmDir,
    descriptor: &str,
    node: &Path,
    content: [u8; 32],
) -> Result<u64> {
    let file = fs::File::open(node).context(IoSnafu {
        op: "open a served memory device",
        path: node,
    })?;
    let identity = BlockIdentity::read(&file).context(DeviceSnafu)?;
    let device = ExpectedDevice {
        device_number: identity.device_number,
        size: identity.size.0,
        disk_sequence: identity.disk_sequence,
    };
    bind(vm, MEMORY_DEVICE_ALIAS, descriptor, node, device, content)?;
    Ok(device.size)
}

/// Names the chain whose digest is `content`, an image of `size` bytes, in `vm` as the base
/// `descriptor` that a memory writer stands on where a pager serves the chain: no device presents
/// it, the alias [`MEMORY_DEVICE_ALIAS`] leads nowhere, and a reader of the chain finds its device
/// gone.
pub fn bind_paged_memory(vm: &VmDir, descriptor: &str, size: u64, content: [u8; 32]) -> Result<()> {
    let nothing = ExpectedDevice {
        device_number: NO_DEVICE.0,
        size,
        disk_sequence: NO_DEVICE.1,
    };
    bind(
        vm,
        MEMORY_DEVICE_ALIAS,
        descriptor,
        Path::new("no-device"),
        nothing,
        content,
    )
}

/// The number and the disk sequence that [`bind_paged_memory`] names: no device has them, as the
/// kernel counts its disks from one up.
const NO_DEVICE: (u64, u64) = (0, u64::MAX);

/// The size of the chain that the descriptor `name` in `vm` names where a pager serves it
/// ([`bind_paged_memory`]); none where `name` is no descriptor, or a device's.
pub fn paged_memory(vm: &VmDir, name: &str) -> Option<u64> {
    let mut head = Vec::new();
    // A base file is the guest's whole memory: no more of it is read than a descriptor has.
    let file = fs::File::open(vm.file(name)).ok()?;
    std::io::Read::read_to_end(&mut std::io::Read::take(file, 4096), &mut head).ok()?;
    let descriptor = DeviceDescriptor::decode(&head).ok()?;
    ((descriptor.device_number, descriptor.disk_sequence) == NO_DEVICE).then_some(descriptor.size)
}

/// Whether the device that the descriptor `name` in `vm` binds is there, so that a chain over it can
/// be read. Its presenter takes it away when the VMM's run is released, and the device that has its
/// number then is another.
///
/// Linux only; elsewhere the block layer's `unsupported` where a file has the alias.
pub fn device_stands(vm: &VmDir, name: &str) -> Result<bool> {
    let path = vm.file(name);
    let bytes = fs::read(&path).context(IoSnafu {
        op: "read a device descriptor",
        path: &path,
    })?;
    let descriptor = DeviceDescriptor::decode(&bytes).context(FormatSnafu)?;
    let alias = vm.file(&descriptor.name);
    let Some(device) = open_present(&alias)? else {
        return Ok(false);
    };
    let identity = BlockIdentity::read(&device).context(DeviceSnafu)?;
    Ok(identity
        .verify(&ExpectedDevice {
            device_number: descriptor.device_number,
            size: descriptor.size,
            disk_sequence: descriptor.disk_sequence,
        })
        .is_ok())
}

/// Refuses `base`, open as what the descriptor `name` in `dir` stands for, where it is another
/// device than the one bound: a number is given to a new device once its last one is gone, and a
/// reader of the chain would read another disk. A file in the device's place (the decoded copy of
/// what it serves) is held to its size, and to nothing where the chain is a hold's: a hold keeps
/// no descriptor, because it is no lease of a device. Nor does a pin that retains the copy: it
/// names the file itself by the descriptor's name.
pub(crate) fn check_bound(dir: &Path, name: &str, base: &fs::File) -> Result<()> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt};
    let path = dir.join(name);
    let held = base.metadata().context(IoSnafu {
        op: "read what a chain stands on",
        path: &path,
    })?;
    let is_device = held.file_type().is_block_device();
    let is_held = |named: fs::Metadata| (named.dev(), named.ino()) == (held.dev(), held.ino());
    if !is_device && fs::metadata(&path).is_ok_and(is_held) {
        return Ok(());
    }
    let bytes = match fs::read(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && !is_device => return Ok(()),
        read => read.context(IoSnafu {
            op: "read a device descriptor",
            path: &path,
        })?,
    };
    if !is_device && DeviceRecord::decode(&bytes).is_ok() {
        return Ok(());
    }
    let descriptor = DeviceDescriptor::decode(&bytes).context(FormatSnafu)?;
    if !is_device {
        ensure!(
            held.len() == descriptor.size,
            RefusedSnafu {
                reason: "a base of another size than the device it stands for",
            }
        );
        return Ok(());
    }
    BlockIdentity::read(base)
        .and_then(|identity| {
            identity.verify(&ExpectedDevice {
                device_number: descriptor.device_number,
                size: descriptor.size,
                disk_sequence: descriptor.disk_sequence,
            })
        })
        .context(DeviceSnafu)
}

/// Opens the device that `alias` leads to; none where it is gone: a link to a node that went with
/// it, or a node of a number that no device has.
pub fn open_present(alias: &Path) -> Result<Option<fs::File>> {
    match fs::File::open(alias) {
        Ok(device) => Ok(Some(device)),
        Err(error) if is_gone(&error) => Ok(None),
        Err(error) => Err(error).context(IoSnafu {
            op: "open a served device",
            path: alias,
        }),
    }
}

fn is_gone(error: &std::io::Error) -> bool {
    use rustix::io::Errno;
    error.kind() == std::io::ErrorKind::NotFound
        || [Errno::NXIO, Errno::NODEV]
            .iter()
            .any(|gone| error.raw_os_error() == Some(gone.raw_os_error()))
}

/// Links `alias` to `node` in `vm` and writes the descriptor `name` binding it; refuses an
/// alias that is there already.
fn bind(
    vm: &VmDir,
    alias: &str,
    name: &str,
    node: &Path,
    device: ExpectedDevice,
    content: [u8; 32],
) -> Result<()> {
    let alias_path = vm.file(alias);
    std::os::unix::fs::symlink(node, &alias_path).context(IoSnafu {
        op: "link a served device",
        path: &alias_path,
    })?;
    describe(vm, alias, name, device, content).inspect_err(|_| {
        let _ = fs::remove_file(&alias_path);
    })
}

/// Writes the descriptor `name` of the device that `alias` leads to.
fn describe(
    vm: &VmDir,
    alias: &str,
    name: &str,
    device: ExpectedDevice,
    content: [u8; 32],
) -> Result<()> {
    let descriptor = DeviceDescriptor {
        size: device.size,
        device_number: device.device_number,
        disk_sequence: device.disk_sequence,
        content,
        name: alias.to_owned(),
        metadata_len: 0,
    };
    let bytes = descriptor.encode().context(FormatSnafu)?;
    let path = vm.file(name);
    let staged = vm.file(&format!(".{name}.tmp"));
    let written = fs::write(&staged, &bytes).and_then(|()| fs::rename(&staged, &path));
    if let Err(error) = written {
        let _ = fs::remove_file(&staged);
        return Err(error).context(IoSnafu {
            op: "write a device descriptor",
            path: &path,
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "device.test.rs"]
mod tests;
