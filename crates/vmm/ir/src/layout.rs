//! The device layout: the one place that fixes the drive order. The drive list, the kernel
//! command line, the readiness check and the agent all read it.
//!
//! | Order | Virtio-blk role | Present when |
//! |---|---|---|
//! | 1 | Tools drive, read-only (`/dev/vda`) | The guest boots a kernel |
//! | 2 | Template disk: an overlay root's writable upper (`/dev/vdb`), or a whole disk | The root is a block device |
//! | 3 on | Overlay images, read-only: the mounted image, then each layer | The overlay transport is `block` |
//! | After them | Data disks, in spec order | The spec lists them |
//!
//! A firmware-booted guest (Windows, macOS) boots its whole disk first and takes the tools drive
//! as its agent disk right after it. Pmem devices are the overlay images in stack order
//! (`pmem0` is the mounted image), then a pmem root.

use crate::path::HostPath;
use crate::spec::{BlockSize, OverlayTransport, Root, VmDescription};

/// What a drive is to the guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DriveRole {
    /// The tools drive (the agent disk of a firmware-booted guest).
    Tools,
    /// The template disk: an overlay root's writable upper, or a whole disk.
    TemplateDisk,
    /// The overlay image at this position of the stack (0 is the mounted image).
    OverlayImage { position: usize },
    /// The data disk at this position of the spec.
    DataDisk { position: usize },
}

/// One virtio-blk drive, in attach order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DriveSlot {
    /// The drive's index in attach order, from 0.
    pub index: usize,
    pub role: DriveRole,
    /// The file the VMM opens.
    pub path: HostPath,
    pub size_bytes: u64,
    pub read_only: bool,
    pub block_size: BlockSize,
}

impl DriveSlot {
    /// The guest's device name: `vda`, `vdb`, ... `vdz`, `vdaa`, ...
    pub fn guest_name(&self) -> String {
        disk_name("vd", self.index)
    }

    /// The guest's device path.
    pub fn guest_path(&self) -> String {
        format!("/dev/{}", self.guest_name())
    }

    /// The VMM's drive ID: `d<index>`.
    pub fn drive_id(&self) -> String {
        format!("d{}", self.index)
    }

    /// Whether the drive takes the sandbox's disk limit: every writable drive does.
    pub fn rate_limited(&self) -> bool {
        !self.read_only
    }
}

/// What a pmem device is to the guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PmemRole {
    /// The overlay image at this position of the stack.
    OverlayImage { position: usize },
    /// A pmem root.
    Root,
}

/// One persistent-memory device, in attach order.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PmemSlot {
    /// The device's index, from 0.
    pub index: usize,
    pub role: PmemRole,
    pub path: HostPath,
    pub size_bytes: u64,
}

impl PmemSlot {
    /// The guest's device path: `/dev/pmem<index>`.
    pub fn guest_path(&self) -> String {
        format!("/dev/pmem{}", self.index)
    }
}

/// The devices of one VM, in the order every reader agrees on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceLayout {
    drives: Vec<DriveSlot>,
    pmem: Vec<PmemSlot>,
    nics: usize,
    filesystems: usize,
    memory_hotplug: bool,
    direct: Vec<String>,
}

impl DeviceLayout {
    /// The layout of a VM description.
    pub fn of(description: &VmDescription) -> Self {
        let spec = description.spec();
        let mut drives: Vec<DriveSlot> = Vec::new();
        let mut push = |role: DriveRole, path: &HostPath, size: u64, ro: bool, bs: BlockSize| {
            drives.push(DriveSlot {
                index: drives.len(),
                role,
                path: path.clone(),
                size_bytes: size,
                read_only: ro,
                block_size: bs,
            });
        };
        let tools = &spec.tools.image;
        let template_disk = match &spec.root {
            Root::Block {
                backing,
                block_size,
                ..
            } => Some((backing, *block_size)),
            Root::Pmem { .. } => None,
        };
        if spec.runtime.boots_kernel() {
            push(
                DriveRole::Tools,
                &tools.path,
                tools.size_bytes,
                true,
                BlockSize::B4096,
            );
            if let Some((backing, block_size)) = template_disk {
                push(
                    DriveRole::TemplateDisk,
                    backing.attach_path(),
                    backing.size_bytes(),
                    !backing.writable(),
                    block_size,
                );
            }
        } else {
            if let Some((backing, block_size)) = template_disk {
                push(
                    DriveRole::TemplateDisk,
                    backing.attach_path(),
                    backing.size_bytes(),
                    !backing.writable(),
                    block_size,
                );
            }
            // The agent disk's partition table is of 512-byte sectors, whatever the root's are.
            push(
                DriveRole::Tools,
                &tools.path,
                tools.size_bytes,
                true,
                BlockSize::B512,
            );
        }
        let mut pmem = Vec::new();
        if let Some(overlay) = &spec.overlay {
            for (position, image) in overlay.images.iter().enumerate() {
                let path = overlay.opened(position).unwrap_or(&image.path);
                match overlay.transport {
                    OverlayTransport::Block => push(
                        DriveRole::OverlayImage { position },
                        path,
                        image.size_bytes,
                        true,
                        BlockSize::B4096,
                    ),
                    OverlayTransport::Pmem => pmem.push(PmemSlot {
                        index: pmem.len(),
                        role: PmemRole::OverlayImage { position },
                        path: path.clone(),
                        size_bytes: image.size_bytes,
                    }),
                }
            }
        }
        for (position, disk) in spec.data_disks.iter().enumerate() {
            push(
                DriveRole::DataDisk { position },
                &disk.path,
                disk.size_bytes,
                disk.read_only,
                disk.block_size,
            );
        }
        if let Root::Pmem { image } = &spec.root {
            pmem.push(PmemSlot {
                index: pmem.len(),
                role: PmemRole::Root,
                path: image.path.clone(),
                size_bytes: image.size_bytes,
            });
        }
        DeviceLayout {
            drives,
            pmem,
            nics: spec.nics.len(),
            filesystems: spec.filesystems.len(),
            memory_hotplug: spec.boot.mem_max_mib().is_some(),
            direct: spec
                .overlay
                .as_ref()
                .map(|overlay| overlay.direct.clone())
                .unwrap_or_default(),
        }
    }

    /// The virtio-blk drives in attach order.
    pub fn drives(&self) -> &[DriveSlot] {
        &self.drives
    }

    /// The pmem devices in attach order.
    pub fn pmem(&self) -> &[PmemSlot] {
        &self.pmem
    }

    /// The drive of a role, where the VM has one.
    pub fn drive(&self, role: DriveRole) -> Option<&DriveSlot> {
        self.drives.iter().find(|slot| slot.role == role)
    }

    /// Every virtio device the VMM attaches: the drives, the pmem devices, the NICs, the
    /// filesystem devices, the vsock device, the balloon, and the virtio-mem device of a VM whose
    /// memory grows.
    pub fn virtio_devices(&self) -> usize {
        self.drives.len()
            + self.pmem.len()
            + self.nics
            + self.filesystems
            + 2
            + usize::from(self.memory_hotplug)
    }

    /// The guest device paths of the overlay stack in stack order, and whether they are pmem.
    pub fn lower_devices(&self) -> (Vec<String>, bool) {
        let pmem: Vec<String> = self
            .pmem
            .iter()
            .filter(|slot| matches!(slot.role, PmemRole::OverlayImage { .. }))
            .map(PmemSlot::guest_path)
            .collect();
        if !pmem.is_empty() {
            return (pmem, true);
        }
        let block = self
            .drives
            .iter()
            .filter(|slot| matches!(slot.role, DriveRole::OverlayImage { .. }))
            .map(DriveSlot::guest_path)
            .collect();
        (block, false)
    }

    /// The overlay arguments of the kernel command line, in their rendering order:
    /// `agentrun_lower`, `agentrun_lower_devices` (two or more images), `agentrun_lower_dax=1`
    /// (pmem images), `agentrun_direct` (direct subtrees). None for a guest with no overlay.
    pub fn lower_args(&self) -> Vec<String> {
        let (devices, dax) = self.lower_devices();
        let Some((first, rest)) = devices.split_first() else {
            return Vec::new();
        };
        let mut args = vec![format!("agentrun_lower={first}")];
        if !rest.is_empty() {
            args.push(format!("agentrun_lower_devices={}", rest.join(",")));
        }
        if dax {
            args.push("agentrun_lower_dax=1".to_string());
        }
        if !self.direct.is_empty() {
            args.push(format!("agentrun_direct={}", self.direct.join(":")));
        }
        args
    }
}

/// A Linux disk name: the prefix, then `a` to `z`, `aa` to `zz`, and so on.
fn disk_name(prefix: &str, index: usize) -> String {
    let mut letters = Vec::new();
    let mut n = index;
    loop {
        // `n % 26` is below 26, so the letter is ASCII.
        letters.push(b'a' + (n % 26) as u8);
        n /= 26;
        if n == 0 {
            break;
        }
        n -= 1;
    }
    letters.reverse();
    let mut name = String::with_capacity(prefix.len() + letters.len());
    name.push_str(prefix);
    name.extend(letters.into_iter().map(char::from));
    name
}

#[cfg(test)]
#[path = "layout.test.rs"]
mod tests;
