use super::*;

#[test]
fn a_small_x86_guest_is_one_region() {
    let layout = MemoryLayout::derive(GuestArch::X86_64, 2048, 0, 4096).unwrap();
    assert_eq!(
        layout.regions,
        vec![MemoryRegion {
            guest_address: 0,
            size: 2 * GIB,
            file_offset: 0
        }]
    );
    assert_eq!(layout.image_bytes, 2 * GIB);
}

#[test]
fn memory_skips_the_32_bit_hole() {
    let layout = MemoryLayout::derive(GuestArch::X86_64, 8 * 1024, 0, 4096).unwrap();
    assert_eq!(layout.regions.len(), 2);
    assert_eq!(
        layout.regions[1],
        MemoryRegion {
            guest_address: 4 * GIB,
            size: 5 * GIB,
            file_offset: 3 * GIB
        }
    );
    assert_eq!(layout.file_offset(4 * GIB + 10), Some(3 * GIB + 10));
    assert_eq!(layout.file_offset(3 * GIB), None);
    assert_eq!(layout.guest_address(3 * GIB + 10), Some(4 * GIB + 10));
}

#[test]
fn memory_past_256_gib_resumes_at_512() {
    let layout = MemoryLayout::derive(GuestArch::X86_64, 300 * 1024, 0, 4096).unwrap();
    assert_eq!(layout.regions.len(), 3);
    assert_eq!(layout.regions[2].guest_address, X86_MMIO64_END);
    assert_eq!(layout.regions[2].size, 300 * GIB - 3 * GIB - 252 * GIB);
    // No hot-plug region where boot memory reaches the 64-bit range.
    assert_eq!(
        MemoryLayout::derive(GuestArch::X86_64, 300 * 1024, 128, 4096),
        None
    );
}

#[test]
fn the_hotplug_region_goes_at_512_gib() {
    let layout = MemoryLayout::derive(GuestArch::X86_64, 2048, 2048, 4096).unwrap();
    assert_eq!(
        layout.regions[1],
        MemoryRegion {
            guest_address: X86_MMIO64_END,
            size: 2 * GIB,
            file_offset: 2 * GIB
        }
    );
    assert_eq!(layout.image_bytes, 4 * GIB);
}

#[test]
fn aarch64_is_one_region_up_to_3_gib() {
    let layout = MemoryLayout::derive(GuestArch::Aarch64, 1024, 0, 4096).unwrap();
    assert_eq!(layout.regions[0].guest_address, AARCH64_DRAM_START);
    assert_eq!(
        MemoryLayout::derive(GuestArch::Aarch64, 4096, 0, 4096),
        None
    );
    assert_eq!(
        MemoryLayout::derive(GuestArch::Aarch64, 1024, 128, 4096),
        None
    );
}

#[test]
fn a_page_size_that_does_not_divide_refuses() {
    assert_eq!(MemoryLayout::derive(GuestArch::X86_64, 2, 0, 3 << 20), None);
    assert_eq!(MemoryLayout::derive(GuestArch::X86_64, 0, 0, 4096), None);
}
