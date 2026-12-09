// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The window a 64-bit capability BAR is allocated from.
//!
//! A guest may move a device's 64-bit capability BAR into its segment's
//! 32-bit window (macOS's PCI configurator moves each one below 4 GiB), and
//! the device tree saves the BAR there. A restore allocates the BAR at its
//! saved address, so a saved range that lies wholly in the 32-bit window is
//! allocated from that window; any other range, and a new device's BAR,
//! from the 64-bit window. The BAR keeps its 64-bit type either way: the
//! type is the guest's to read in the restored configuration space.

use vm_allocator::AddressAllocator;
use vm_memory::GuestAddress;

/// The allocator to take a 64-bit BAR of `size` bytes from: the 32-bit
/// window when the restored address `saved` places the whole BAR there,
/// otherwise the 64-bit window.
pub(super) fn bar_window<'a>(
    saved: Option<GuestAddress>,
    size: u64,
    mmio32: &'a mut AddressAllocator,
    mmio64: &'a mut AddressAllocator,
) -> &'a mut AddressAllocator {
    let in_mmio32 = saved.is_some_and(|base| {
        size.checked_sub(1)
            .and_then(|span| base.0.checked_add(span))
            .is_some_and(|last| mmio32.base() <= base && last <= mmio32.end().0)
    });
    if in_mmio32 { mmio32 } else { mmio64 }
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::{Arc, Mutex};

    use libc::EFD_NONBLOCK;
    use pci::{PciBarRegionType, PciDevice};
    #[cfg(target_arch = "x86_64")]
    use vm_allocator::GsiApic;
    use vm_allocator::SystemAllocator;
    use vm_device::interrupt::{
        InterruptIndex, InterruptManager, InterruptSourceConfig, InterruptSourceGroup,
        MsiIrqGroupConfig,
    };
    use vm_device::{PciBarType, Resource};
    use vm_memory::GuestMemoryAtomic;
    use vmm_sys_util::eventfd::EventFd;

    use super::super::{CAPABILITY_BAR_SIZE, VIRTIO_CONFIG_BAR_INDEX, VirtioPciDevice};
    use super::*;
    use crate::{ActivateResult, ActivationContext, GuestMemory, VirtioDevice};

    const MMIO32_BASE: u64 = 0xc000_0000;
    const MMIO32_SIZE: u64 = 640 << 20;
    const MMIO64_BASE: u64 = 0x10_0000_0000;
    const MMIO64_SIZE: u64 = 0x10_0000_0000;

    fn windows() -> (AddressAllocator, AddressAllocator) {
        (
            AddressAllocator::new(GuestAddress(MMIO32_BASE), MMIO32_SIZE).unwrap(),
            AddressAllocator::new(GuestAddress(MMIO64_BASE), MMIO64_SIZE).unwrap(),
        )
    }

    #[test]
    fn a_saved_range_wholly_in_the_32_bit_window_is_allocated_there() {
        let (mut mmio32, mut mmio64) = windows();
        for (saved, low) in [
            (Some(MMIO32_BASE), true),
            (Some(MMIO32_BASE + MMIO32_SIZE - CAPABILITY_BAR_SIZE), true),
            // Straddling the end of the 32-bit window, below it, above it.
            (
                Some(MMIO32_BASE + MMIO32_SIZE - CAPABILITY_BAR_SIZE / 2),
                false,
            ),
            (Some(0x8000_0000), false),
            (Some(MMIO64_BASE), false),
            (Some(u64::MAX - 1), false),
            // A new device.
            (None, false),
        ] {
            let window = bar_window(
                saved.map(GuestAddress),
                CAPABILITY_BAR_SIZE,
                &mut mmio32,
                &mut mmio64,
            );
            assert_eq!(
                window.base() == GuestAddress(MMIO32_BASE),
                low,
                "{saved:x?}"
            );
        }
    }

    struct Group;

    impl InterruptSourceGroup for Group {
        fn trigger(&self, _index: InterruptIndex) -> io::Result<()> {
            Ok(())
        }
        fn notifier(&self, _index: InterruptIndex) -> Option<EventFd> {
            None
        }
        fn update(
            &self,
            _index: InterruptIndex,
            _config: InterruptSourceConfig,
            _masked: bool,
            _set_gsi: bool,
        ) -> io::Result<()> {
            Ok(())
        }
        fn set_gsi(&self) -> io::Result<()> {
            Ok(())
        }
    }

    struct Interrupts;

    impl InterruptManager for Interrupts {
        type GroupConfig = MsiIrqGroupConfig;

        fn create_group(
            &self,
            _config: MsiIrqGroupConfig,
        ) -> io::Result<Arc<dyn InterruptSourceGroup>> {
            Ok(Arc::new(Group))
        }
    }

    struct Device;

    impl VirtioDevice for Device {
        fn device_type(&self) -> u32 {
            1
        }
        fn queue_max_sizes(&self) -> &[u16] {
            &[256]
        }
        fn activate(&mut self, _context: ActivationContext) -> ActivateResult {
            Ok(())
        }
    }

    fn device() -> VirtioPciDevice {
        let memory =
            GuestMemoryAtomic::new(GuestMemory::from_ranges(&[(GuestAddress(0), 0x1000)]).unwrap());
        VirtioPciDevice::new(
            "restored".to_string(),
            memory,
            Arc::new(Mutex::new(Device)),
            None,
            &Interrupts,
            0.into(),
            EventFd::new(EFD_NONBLOCK).unwrap(),
            true,
            None,
            Arc::new(Mutex::new(Vec::new())),
            None,
        )
        .unwrap()
    }

    fn saved_bar(base: u64) -> Vec<Resource> {
        vec![Resource::PciBar {
            index: VIRTIO_CONFIG_BAR_INDEX,
            base,
            size: CAPABILITY_BAR_SIZE,
            type_: PciBarType::Mmio64,
            prefetchable: false,
        }]
    }

    fn system() -> SystemAllocator {
        SystemAllocator::new(
            GuestAddress(0),
            0x1000,
            GuestAddress(0x1000_0000),
            0x1000,
            #[cfg(target_arch = "x86_64")]
            &[GsiApic::new(5, 19)],
            #[cfg(any(target_arch = "aarch64", target_arch = "riscv64"))]
            32,
        )
        .unwrap()
    }

    fn is_free(allocator: &mut AddressAllocator, base: u64) -> bool {
        let taken = allocator.allocate(Some(GuestAddress(base)), CAPABILITY_BAR_SIZE, None);
        if taken.is_some() {
            allocator.free(GuestAddress(base), CAPABILITY_BAR_SIZE);
        }
        taken.is_some()
    }

    #[test]
    fn a_restored_bar_the_guest_moved_below_4_gib_is_allocated_in_the_32_bit_window() {
        let mut system = system();
        let (mut mmio32, mut mmio64) = windows();
        let base = MMIO32_BASE + 0x100_0000 + CAPABILITY_BAR_SIZE;

        let mut dev = device();
        let bars = dev
            .allocate_bars(&mut system, &mut mmio32, &mut mmio64, Some(saved_bar(base)))
            .unwrap();
        assert_eq!(bars[0].addr(), base);
        assert_eq!(bars[0].region_type(), PciBarRegionType::Memory64BitRegion);
        assert!(!is_free(&mut mmio32, base));

        // Removing the device frees the range from the window that holds it.
        dev.free_bars(&mut system, &mut mmio32, &mut mmio64)
            .unwrap();
        assert!(is_free(&mut mmio32, base));
    }

    #[test]
    fn a_restored_bar_in_the_64_bit_window_and_a_new_bar_stay_there() {
        let mut system = system();
        let (mut mmio32, mut mmio64) = windows();

        // A new device's BAR: the 64-bit window, aligned to 8 MiB.
        let mut dev = device();
        let bars = dev
            .allocate_bars(&mut system, &mut mmio32, &mut mmio64, None)
            .unwrap();
        let new = bars[0].addr();
        assert!(
            new >= MMIO64_BASE && new.is_multiple_of(8 << 20),
            "{new:#x}"
        );
        assert_eq!(bars[0].region_type(), PciBarRegionType::Memory64BitRegion);

        // A restored BAR at an address of the 64-bit window, not aligned to
        // 8 MiB: no alignment is asked on restore.
        let base = MMIO64_BASE + CAPABILITY_BAR_SIZE;
        let bars = device()
            .allocate_bars(&mut system, &mut mmio32, &mut mmio64, Some(saved_bar(base)))
            .unwrap();
        assert_eq!(bars[0].addr(), base);
        assert!(!is_free(&mut mmio64, base));
    }
}
