#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;
/// The count that a node's host setup sets, and the kernel's own.
const SET: u64 = 1_048_576;
const KERNEL: u64 = 65_530;

fn by_size(count: u64) -> PageReporting {
    PageReporting::BySize(Some(count))
}

#[test]
fn the_guest_s_size_picks_the_finest_block_that_fits() {
    let limits = [(8, 2), (16, 3), (32, 4), (64, 5)];
    for (gib, order) in limits {
        assert_eq!(by_size(SET).order(gib * GIB), order, "{gib} GiB");
        assert_eq!(by_size(SET).order(gib * GIB + MIB), order + 1, "{gib} GiB");
    }
    assert_eq!(by_size(SET).order(128 * MIB), 2);
    assert_eq!(by_size(SET).order(200 * GIB), 6);
    // A host that does not say its count.
    assert_eq!(PageReporting::default().order(128 * MIB), 6);
}

#[test]
fn a_host_with_the_kernel_s_default_count_keeps_a_4_gib_guest_at_256_kib() {
    assert_eq!(by_size(KERNEL).order(4 * GIB), 6);
    assert_eq!(by_size(KERNEL).order(2 * GIB), 5);
    assert_eq!(by_size(KERNEL).order(256 * MIB), 2);
}

#[test]
fn an_order_picked_by_size_always_fits_the_count() {
    for count in [KERNEL, 131_072, 262_144, 524_288, SET] {
        let bound = mapping_bound_mib(count, Some(by_size(count)));
        let fits = |mib: u64| {
            let bytes = mib * MIB;
            reserved(bytes) + blocks(bytes, by_size(count).order(bytes)) <= count
        };
        let mut mib = 128;
        while mib < bound {
            assert!(fits(mib), "{mib} MiB at {count}");
            mib += (mib / 16).max(1);
        }
        assert!(fits(bound), "{bound} MiB at {count}");
        assert!(!fits(bound + 1), "{bound} MiB at {count}");
    }
}

#[test]
fn a_set_order_is_every_guest_s() {
    for order in [1, 4, 10] {
        for bytes in [128 * MIB, 4 * GIB, 200 * GIB] {
            assert_eq!(PageReporting::Fixed(order).order(bytes), order);
        }
    }
    // The bound follows it: finer blocks take more mappings.
    let bound = |order| mapping_bound_mib(SET, Some(PageReporting::Fixed(order)));
    assert!(bound(2) < bound(6) && bound(6) < bound(10));
}

#[test]
fn the_mapping_bound_is_the_largest_guest_whose_mappings_fit() {
    assert_eq!(mapping_bound_mib(SET, Some(by_size(SET))) / 1024, 227);
    assert_eq!(mapping_bound_mib(KERNEL, Some(by_size(KERNEL))) / 1024, 13);
    // A VMM that gives memory back with no mapping of its own holds larger ones.
    assert_eq!(
        mapping_bound_mib(KERNEL, None),
        4 * ((KERNEL - VMM_MAPPINGS) / 2) + 3
    );
    // Below what the smallest guest's runs need, none fits.
    assert_eq!(mapping_bound_mib(3 * VMM_MAPPINGS - 1, None), 0);
    for count in [10_000, KERNEL, SET] {
        let bound = mapping_bound_mib(count, Some(by_size(count)));
        let need = |mib: u64| VMM_MAPPINGS + 2 * run_cap(mib << 20) + 4 * mib;
        assert!(need(bound) <= count && need(bound + 1) > count);
    }
}

#[test]
fn the_run_cap_is_a_function_of_the_memory_size() {
    assert_eq!(run_cap(512 * MIB), 1024);
    assert_eq!(run_cap(4 * GIB), 1024);
    assert_eq!(run_cap(8 * GIB), 2048);
    assert_eq!(run_cap(64 * GIB), 16_384);
}
