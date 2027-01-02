//! Validation of a VM against the backend's capability matrix and the host's proofs. A refusal
//! is `unsupported`, `not_applied`: nothing started.

use agentrun_vmm_ir::{
    BlockSize, CapabilityMatrix, GuestBlockSizes, HostProofs, OverlayTransport, RestoreMode, Root,
    RootBacking, RootLayout, VmDescription,
};

use crate::driver::MemorySource;
use crate::error::{DriverError, Result};

const OPERATION: &str = "the VM specification";

fn refuse<T>(reason: impl Into<String>) -> Result<T> {
    Err(DriverError::unsupported(OPERATION, reason))
}

/// Checks a VM against what the backend offers on this host.
pub fn check_description(
    description: &VmDescription,
    matrix: &CapabilityMatrix,
    proofs: &HostProofs,
) -> Result<()> {
    let spec = description.spec();
    let os = spec.runtime.os;
    if !matrix.guest_systems.contains(&os) {
        return refuse(format!(
            "{} does not run a {} guest",
            matrix.backend,
            os.as_str()
        ));
    }
    match spec.root.layout() {
        RootLayout::OverlayUpper if !matrix.overlay_root => {
            return refuse(format!("{} boots no overlay root", matrix.backend));
        }
        RootLayout::WholeDisk if !matrix.whole_disk_root => {
            return refuse(format!("{} boots no whole disk", matrix.backend));
        }
        _ => {}
    }
    if let Root::Block { backing, .. } = &spec.root
        && matches!(backing, RootBacking::DeviceUnderWriter { .. })
        && !matrix.local_writer_over_device_base
    {
        return refuse("no local writer over a device base");
    }
    let pmem = matches!(spec.root, Root::Pmem { .. })
        || spec
            .overlay
            .as_ref()
            .is_some_and(|overlay| overlay.transport == OverlayTransport::Pmem);
    if pmem && !matrix.overlay_pmem {
        return refuse(format!("{} attaches no pmem image", matrix.backend));
    }
    if !spec.filesystems.is_empty() && !matrix.vhost_user_fs.available(os, true) {
        return refuse("no filesystem device (vhost-user-fs) for this guest");
    }
    let boot = spec.boot;
    if boot.resizable() && !matrix.vcpu_resize.available(os, proofs.vcpu_cgroup) {
        return refuse("no vCPU resize on this host for this guest");
    }
    if boot.mem_max_mib().is_some() && !matrix.memory_grow.available(os, proofs.memory_grow) {
        return refuse("no memory grow on this host for this guest");
    }
    if boot.mem_movable() && !matrix.memory_shrink.available(os, proofs.memory_shrink) {
        return refuse("no memory shrink on this host for this guest");
    }
    let layout = description.layout();
    if matrix.guest_block_sizes == GuestBlockSizes::Always4096
        && layout
            .drives()
            .iter()
            .any(|drive| drive.block_size != BlockSize::B4096)
    {
        return refuse(format!(
            "{} gives every drive 4096-byte blocks",
            matrix.backend
        ));
    }
    if let Some(max) = matrix.max_virtio_devices
        && layout.virtio_devices() > max
    {
        return refuse(format!(
            "{} virtio devices, above the backend's {max}",
            layout.virtio_devices()
        ));
    }
    Ok(())
}

/// Checks a restore's memory source and mode against the backend.
pub fn check_restore(
    memory: &MemorySource<'_>,
    mode: RestoreMode,
    matrix: &CapabilityMatrix,
    proofs: &HostProofs,
) -> Result<()> {
    if !matrix.restore_modes.contains(&mode) {
        return refuse(format!(
            "{} refuses the restore mode {mode:?}",
            matrix.backend
        ));
    }
    match memory {
        MemorySource::LocalImage { .. } => Ok(()),
        MemorySource::Device { .. } => {
            if matrix.restore_memory_device.available(proofs.memory_device) {
                Ok(())
            } else {
                refuse("no memory device at restore on this host")
            }
        }
        MemorySource::Layers { .. } => {
            if matrix.restore_private_map {
                Ok(())
            } else {
                refuse(format!("{} maps no memory layers", matrix.backend))
            }
        }
        MemorySource::Pager { .. } => {
            if matrix.restore_pager.available(proofs.pager) {
                Ok(())
            } else {
                refuse(format!(
                    "no pager serves a restore of {} on this host",
                    matrix.backend
                ))
            }
        }
    }
}

#[cfg(test)]
#[path = "validate.test.rs"]
mod tests;
