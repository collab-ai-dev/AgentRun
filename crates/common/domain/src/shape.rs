//! Boot shape and size: what a VM is built with, and what it runs at within it.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::error::{Result, invalid, unsupported};

/// The most vCPUs a resizable VM is built with.
pub const RESIZABLE_VCPUS_MAX: u32 = 32;

/// The step of a memory resize: plugged memory moves in whole steps of 128 MiB.
pub const MEMORY_STEP_MIB: u64 = 128;

/// What a VM runs at: its vCPUs and its memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "RawSize", into = "RawSize")]
pub struct Size {
    vcpus: u32,
    mem_mib: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSize {
    vcpus: u32,
    mem_mib: u64,
}

impl Size {
    /// A size of at least one vCPU and one MiB.
    pub fn new(vcpus: u32, mem_mib: u64) -> Result<Self> {
        if vcpus == 0 {
            return invalid("vcpus", "at least 1");
        }
        if mem_mib == 0 {
            return invalid("mem_mib", "at least 1");
        }
        Ok(Size { vcpus, mem_mib })
    }

    /// The vCPUs.
    pub const fn vcpus(&self) -> u32 {
        self.vcpus
    }

    /// The memory in MiB.
    pub const fn mem_mib(&self) -> u64 {
        self.mem_mib
    }
}

impl fmt::Display for Size {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}x{}", self.vcpus, self.mem_mib)
    }
}

impl TryFrom<RawSize> for Size {
    type Error = crate::error::DomainError;

    fn try_from(raw: RawSize) -> Result<Self> {
        Size::new(raw.vcpus, raw.mem_mib)
    }
}

impl From<Size> for RawSize {
    fn from(size: Size) -> Self {
        RawSize {
            vcpus: size.vcpus,
            mem_mib: size.mem_mib,
        }
    }
}

/// A create's `vcpus_resize`: the VM is built with `max_vcpus` and runs 1 to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "RawVcpusResize", into = "RawVcpusResize")]
pub struct VcpusResize {
    max_vcpus: u32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawVcpusResize {
    max_vcpus: u32,
}

impl VcpusResize {
    /// A maximum of 1 to 32 vCPUs.
    pub fn new(max_vcpus: u32) -> Result<Self> {
        if !(1..=RESIZABLE_VCPUS_MAX).contains(&max_vcpus) {
            return invalid("vcpus_resize.max_vcpus", "1 to 32");
        }
        Ok(VcpusResize { max_vcpus })
    }

    /// The most vCPUs.
    pub const fn max_vcpus(&self) -> u32 {
        self.max_vcpus
    }
}

impl TryFrom<RawVcpusResize> for VcpusResize {
    type Error = crate::error::DomainError;

    fn try_from(raw: RawVcpusResize) -> Result<Self> {
        VcpusResize::new(raw.max_vcpus)
    }
}

impl From<VcpusResize> for RawVcpusResize {
    fn from(resize: VcpusResize) -> Self {
        RawVcpusResize {
            max_vcpus: resize.max_vcpus,
        }
    }
}

/// How a VM's memory resizes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemResizeMode {
    /// Grows while running; shrinks only by a filesystem-only pause and a resume that names a
    /// size.
    Grow,
    /// Also shrinks while running, to the size it was created with: its plugged memory is
    /// movable.
    GrowAndShrink,
}

impl MemResizeMode {
    /// The mode's text on the wire.
    pub const fn as_str(self) -> &'static str {
        match self {
            MemResizeMode::Grow => "grow",
            MemResizeMode::GrowAndShrink => "grow_and_shrink",
        }
    }
}

impl fmt::Display for MemResizeMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A create's `mem_resize`: the most memory the VM grows to, and whether it shrinks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "RawMemResize", into = "RawMemResize")]
pub struct MemResize {
    mode: MemResizeMode,
    max_mib: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMemResize {
    mode: MemResizeMode,
    max_mib: u64,
}

impl MemResize {
    /// A maximum of at least one MiB; its fit with the boot memory is the boot shape's check.
    pub fn new(mode: MemResizeMode, max_mib: u64) -> Result<Self> {
        if max_mib == 0 {
            return invalid("mem_resize.max_mib", "at least 1");
        }
        Ok(MemResize { mode, max_mib })
    }

    /// The mode.
    pub const fn mode(&self) -> MemResizeMode {
        self.mode
    }

    /// The most memory, in MiB.
    pub const fn max_mib(&self) -> u64 {
        self.max_mib
    }
}

impl TryFrom<RawMemResize> for MemResize {
    type Error = crate::error::DomainError;

    fn try_from(raw: RawMemResize) -> Result<Self> {
        MemResize::new(raw.mode, raw.max_mib)
    }
}

impl From<MemResize> for RawMemResize {
    fn from(resize: MemResize) -> Self {
        RawMemResize {
            mode: resize.mode,
            max_mib: resize.max_mib,
        }
    }
}

/// What a VM is built with. It never changes for the VM or for any checkpoint of it; a restore
/// takes the shape its checkpoint records.
///
/// - A fixed boot (`resizable` false) runs exactly `vcpus_max` vCPUs.
/// - A resizable boot starts `vcpus_max` (at most 32) vCPUs in the VMM and runs 1 to it.
/// - With `mem_max_mib`, memory is the boot memory plus whole steps of 128 MiB up to
///   `mem_max_mib`, which is the boot memory plus whole steps; without, memory is the boot
///   memory.
/// - `mem_movable` (only with `mem_max_mib`) lets the guest give plugged memory back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "RawBootShape", into = "RawBootShape")]
pub struct BootShape {
    vcpus_max: u32,
    boot_mem_mib: u64,
    resizable: bool,
    mem_max_mib: Option<u64>,
    mem_movable: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawBootShape {
    vcpus_max: u32,
    boot_mem_mib: u64,
    resizable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mem_max_mib: Option<u64>,
    mem_movable: bool,
}

impl BootShape {
    /// A shape of these fields, checked together.
    pub fn new(
        vcpus_max: u32,
        boot_mem_mib: u64,
        resizable: bool,
        mem_max_mib: Option<u64>,
        mem_movable: bool,
    ) -> Result<Self> {
        if vcpus_max == 0 {
            return invalid("vcpus_max", "at least 1");
        }
        if resizable && vcpus_max > RESIZABLE_VCPUS_MAX {
            return invalid("vcpus_max", "a resizable boot has at most 32 vCPUs");
        }
        if boot_mem_mib == 0 {
            return invalid("boot memory", "at least 1 MiB");
        }
        match mem_max_mib {
            Some(max) => check_memory_region(boot_mem_mib, max)?,
            None if mem_movable => {
                return unsupported("mem_movable", "movable memory needs a memory maximum");
            }
            None => {}
        }
        Ok(BootShape {
            vcpus_max,
            boot_mem_mib,
            resizable,
            mem_max_mib,
            mem_movable,
        })
    }

    /// The shape a create asks for: its size and its resize maxima. `vcpus_resize` makes the
    /// boot resizable with `vcpus_max` its maximum, which is at least the size's vCPUs;
    /// `mem_resize` gives `mem_max_mib`, and `mem_movable` exactly for `grow_and_shrink`.
    pub fn at_create(
        size: Size,
        vcpus_resize: Option<VcpusResize>,
        mem_resize: Option<MemResize>,
    ) -> Result<Self> {
        let (vcpus_max, resizable) = match vcpus_resize {
            Some(resize) if resize.max_vcpus < size.vcpus => {
                return invalid("vcpus_resize.max_vcpus", "below the vCPUs it starts with");
            }
            Some(resize) => (resize.max_vcpus, true),
            None => (size.vcpus, false),
        };
        let (mem_max_mib, mem_movable) = match mem_resize {
            Some(resize) => (
                Some(resize.max_mib),
                resize.mode == MemResizeMode::GrowAndShrink,
            ),
            None => (None, false),
        };
        BootShape::new(vcpus_max, size.mem_mib, resizable, mem_max_mib, mem_movable)
    }

    /// The vCPUs the VMM starts.
    pub const fn vcpus_max(&self) -> u32 {
        self.vcpus_max
    }

    /// The memory the VM boots with, in MiB.
    pub const fn boot_mem_mib(&self) -> u64 {
        self.boot_mem_mib
    }

    /// Whether the vCPUs resize.
    pub const fn resizable(&self) -> bool {
        self.resizable
    }

    /// The most memory the VM grows to, where its memory grows.
    pub const fn mem_max_mib(&self) -> Option<u64> {
        self.mem_max_mib
    }

    /// Whether the guest can give plugged memory back.
    pub const fn mem_movable(&self) -> bool {
        self.mem_movable
    }

    /// The create's `vcpus_resize` this shape answers, if resizable.
    pub fn vcpus_resize(&self) -> Option<VcpusResize> {
        self.resizable.then_some(VcpusResize {
            max_vcpus: self.vcpus_max,
        })
    }

    /// The create's `mem_resize` this shape answers, if its memory grows.
    pub fn mem_resize(&self) -> Option<MemResize> {
        self.mem_max_mib.map(|max_mib| MemResize {
            mode: if self.mem_movable {
                MemResizeMode::GrowAndShrink
            } else {
                MemResizeMode::Grow
            },
            max_mib,
        })
    }

    /// The memory not plugged at boot, in MiB: the region that whole steps plug.
    pub fn memory_region_mib(&self) -> u64 {
        self.mem_max_mib
            .map_or(0, |max| max.saturating_sub(self.boot_mem_mib))
    }

    /// Whether a running VM of this shape may run at `size`.
    pub fn fits(&self, size: Size) -> bool {
        self.check(size).is_ok()
    }

    /// Checks that a running VM of this shape may run at `size`: vCPUs 1 to `vcpus_max` (exactly
    /// `vcpus_max` for a fixed boot), memory the boot memory plus whole steps up to
    /// `mem_max_mib` (exactly the boot memory where it does not grow). A dimension the shape
    /// cannot change is `unsupported_combination`; a value past a maximum or between steps is
    /// `invalid_request`.
    pub fn check(&self, size: Size) -> Result<()> {
        if size.vcpus != self.vcpus_max {
            if !self.resizable {
                return unsupported("vcpus", "a fixed boot runs exactly its vCPUs");
            }
            if size.vcpus > self.vcpus_max {
                return invalid("vcpus", "above the maximum declared at create");
            }
        }
        if size.mem_mib != self.boot_mem_mib {
            let Some(max) = self.mem_max_mib else {
                return unsupported("mem_mib", "the boot declared no memory resize");
            };
            if size.mem_mib < self.boot_mem_mib {
                return invalid("mem_mib", "below the boot memory");
            }
            if size.mem_mib > max {
                return invalid("mem_mib", "above the maximum declared at create");
            }
            if !(size.mem_mib - self.boot_mem_mib).is_multiple_of(MEMORY_STEP_MIB) {
                return invalid("mem_mib", "not the boot memory plus whole steps of 128 MiB");
            }
        }
        Ok(())
    }

    /// The shape of a cold boot over a checkpoint of the disk alone at `size`: the same maxima,
    /// booting at the new size. Any memory up to `mem_max_mib` is allowed, smaller included,
    /// where `mem_max_mib` less it is whole steps; a vCPU change needs a resizable shape and a
    /// memory change a memory maximum.
    pub fn cold_boot(&self, size: Size) -> Result<Self> {
        if size.vcpus != self.vcpus_max && !self.resizable {
            return unsupported("vcpus", "a fixed boot runs exactly its vCPUs");
        }
        if size.vcpus > self.vcpus_max {
            return invalid("vcpus", "above the maximum declared at create");
        }
        if size.mem_mib != self.boot_mem_mib && self.mem_max_mib.is_none() {
            return unsupported("mem_mib", "the boot declared no memory resize");
        }
        if let Some(max) = self.mem_max_mib {
            if size.mem_mib > max {
                return invalid("mem_mib", "above the maximum declared at create");
            }
            if !(max - size.mem_mib).is_multiple_of(MEMORY_STEP_MIB) {
                return invalid(
                    "mem_mib",
                    "the maximum less the size is not whole steps of 128 MiB",
                );
            }
        }
        BootShape::new(
            self.vcpus_max,
            size.mem_mib,
            self.resizable,
            self.mem_max_mib,
            self.mem_movable,
        )
    }
}

fn check_memory_region(boot_mem_mib: u64, max: u64) -> Result<()> {
    if max < boot_mem_mib {
        return invalid("mem_resize.max_mib", "below the boot memory");
    }
    if !(max - boot_mem_mib).is_multiple_of(MEMORY_STEP_MIB) {
        return invalid(
            "mem_resize.max_mib",
            "the boot memory plus whole steps of 128 MiB",
        );
    }
    Ok(())
}

impl TryFrom<RawBootShape> for BootShape {
    type Error = crate::error::DomainError;

    fn try_from(raw: RawBootShape) -> Result<Self> {
        BootShape::new(
            raw.vcpus_max,
            raw.boot_mem_mib,
            raw.resizable,
            raw.mem_max_mib,
            raw.mem_movable,
        )
    }
}

impl From<BootShape> for RawBootShape {
    fn from(shape: BootShape) -> Self {
        RawBootShape {
            vcpus_max: shape.vcpus_max,
            boot_mem_mib: shape.boot_mem_mib,
            resizable: shape.resizable,
            mem_max_mib: shape.mem_max_mib,
            mem_movable: shape.mem_movable,
        }
    }
}

#[cfg(test)]
#[path = "shape.test.rs"]
mod tests;
