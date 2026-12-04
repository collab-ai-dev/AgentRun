//! A guest's memory regions and where each lies in its memory file. Firecracker's state file is
//! opaque, so the driver derives them itself.
//!
//! On x86_64 memory runs from 0 to the 32-bit MMIO hole `[3 GiB, 4 GiB)`, resumes at 4 GiB, and
//! splits again at the 64-bit MMIO range `[256 GiB, 512 GiB)`; the regions are concatenated in
//! that order in the memory file. The hot-plug region is placed at 512 GiB where the boot memory
//! ends at or below 256 GiB; otherwise no layout is derived. The image is the memory ceiling: the
//! boot memory and the growth region. On aarch64 one region, at the start of DRAM, only up to
//! 3 GiB. A layout exists only where the regions' lengths sum to the memory size and the page size
//! divides it.

use agentrun_vmm_ir::{GuestArch, VmDescription};

const GIB: u64 = 1 << 30;
const MIB: u64 = 1 << 20;
/// Where the 32-bit MMIO hole starts on x86_64.
pub const X86_MMIO32_START: u64 = 3 * GIB;
/// Where memory resumes after it.
pub const X86_MMIO32_END: u64 = 4 * GIB;
/// Where the 64-bit MMIO range starts on x86_64.
pub const X86_MMIO64_START: u64 = 256 * GIB;
/// Where it ends, and where the hot-plug region goes.
pub const X86_MMIO64_END: u64 = 512 * GIB;
/// Where DRAM starts on aarch64.
pub const AARCH64_DRAM_START: u64 = 2 * GIB;
/// The most memory an aarch64 layout covers.
pub const AARCH64_MAX: u64 = 3 * GIB;

/// One region of guest memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MemoryRegion {
    /// The region's first guest physical address.
    pub guest_address: u64,
    /// Its size in bytes.
    pub size: u64,
    /// Where it starts in the memory file.
    pub file_offset: u64,
}

impl MemoryRegion {
    /// Whether the region holds a guest address.
    pub fn holds(&self, guest_address: u64) -> bool {
        guest_address >= self.guest_address && guest_address - self.guest_address < self.size
    }
}

/// A guest's regions, in file order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemoryLayout {
    pub regions: Vec<MemoryRegion>,
    /// The memory file's size: every region's.
    pub image_bytes: u64,
}

impl MemoryLayout {
    /// The layout of a guest of `boot_mib` boot memory and `hotplug_mib` of growth region, with
    /// pages of `page_size` bytes; none where no layout is derived.
    pub fn derive(
        arch: GuestArch,
        boot_mib: u64,
        hotplug_mib: u64,
        page_size: u64,
    ) -> Option<Self> {
        let boot = boot_mib.checked_mul(MIB)?;
        let hotplug = hotplug_mib.checked_mul(MIB)?;
        if boot == 0 || !page_size.is_power_of_two() {
            return None;
        }
        let mut spans: Vec<(u64, u64)> = Vec::new();
        match arch {
            GuestArch::X86_64 => {
                let low = boot.min(X86_MMIO32_START);
                spans.push((0, low));
                let mut rest = boot - low;
                if rest > 0 {
                    let mid = rest.min(X86_MMIO64_START - X86_MMIO32_END);
                    spans.push((X86_MMIO32_END, mid));
                    rest -= mid;
                }
                if rest > 0 {
                    spans.push((X86_MMIO64_END, rest));
                }
                if hotplug > 0 {
                    // The growth region goes at 512 GiB only where boot memory ends below the
                    // 64-bit MMIO range.
                    if spans.iter().any(|(start, _)| *start >= X86_MMIO64_END) {
                        return None;
                    }
                    spans.push((X86_MMIO64_END, hotplug));
                }
            }
            GuestArch::Aarch64 => {
                if hotplug > 0 || boot > AARCH64_MAX {
                    return None;
                }
                spans.push((AARCH64_DRAM_START, boot));
            }
        }
        let mut regions = Vec::with_capacity(spans.len());
        let mut offset = 0u64;
        for (guest_address, size) in spans {
            if size % page_size != 0 {
                return None;
            }
            regions.push(MemoryRegion {
                guest_address,
                size,
                file_offset: offset,
            });
            offset = offset.checked_add(size)?;
        }
        if offset != boot.checked_add(hotplug)? {
            return None;
        }
        Some(MemoryLayout {
            regions,
            image_bytes: offset,
        })
    }

    /// The layout of a VM description at 4 KiB pages.
    pub fn of(description: &VmDescription) -> Option<Self> {
        let spec = description.spec();
        let boot = spec.boot.boot_mem_mib();
        let hotplug = spec
            .boot
            .mem_max_mib()
            .map_or(0, |max| max.saturating_sub(boot));
        MemoryLayout::derive(spec.runtime.architecture, boot, hotplug, 4096)
    }

    /// The file offset of a guest address.
    pub fn file_offset(&self, guest_address: u64) -> Option<u64> {
        self.regions
            .iter()
            .find(|region| region.holds(guest_address))
            .map(|region| region.file_offset + (guest_address - region.guest_address))
    }

    /// The guest address of a file offset.
    pub fn guest_address(&self, file_offset: u64) -> Option<u64> {
        self.regions
            .iter()
            .find(|region| {
                file_offset >= region.file_offset && file_offset - region.file_offset < region.size
            })
            .map(|region| region.guest_address + (file_offset - region.file_offset))
    }
}

#[cfg(test)]
#[path = "memory_layout.test.rs"]
mod tests;
