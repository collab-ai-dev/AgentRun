use super::*;

#[test]
fn canonical_addresses_are_the_two_halves() {
    assert!(canonical(0));
    assert!(canonical(0x7fff_ffff_ffff));
    assert!(canonical(0xffff_8000_0000_0000));
    assert!(canonical(u64::MAX));
    // The two edges of the hole.
    assert!(!canonical(0x0000_8000_0000_0000));
    assert!(!canonical(0xffff_7fff_ffff_ffff));
}

/// The instructions are x86_64's own.
#[cfg(target_arch = "x86_64")]
#[test]
fn only_a_canonical_gs_base_is_written() {
    let held = gs_base();
    assert!(canonical(held), "{held:#x}");
    // The held base is taken with no write.
    assert!(set_gs_base(held));
    assert_eq!(gs_base(), held);
    for bad in [1u64 << 47, 0x8000_0000_0000_0000, 0x0000_8000_0000_1000] {
        assert!(!set_gs_base(bad), "{bad:#x}");
        assert_eq!(gs_base(), held, "{bad:#x}");
    }
}

/// The instructions are x86_64's own.
#[cfg(target_arch = "x86_64")]
#[test]
fn the_current_cpu_is_one_the_process_may_run_on() {
    if let Some(cpu) = current_cpu() {
        assert!(cpu < 4096);
    }
}
