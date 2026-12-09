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
        let _ = fs::remove_file(&alias_path);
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
