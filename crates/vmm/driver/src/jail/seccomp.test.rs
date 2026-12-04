use super::*;

#[test]
fn each_backend_carries_its_changes() {
    let fc = change(Backend::Firecracker, ThreadKind::Vmm).unwrap();
    assert!(fc.added.contains(&"ioctl(PAGEMAP_SCAN)"));
    assert_eq!(fc.removed, ["ioctl(KVM_GET_PIT2)"]);
    let ch = change(Backend::CloudHypervisor, ThreadKind::Vmm).unwrap();
    assert!(ch.removed.contains(&"ioctl(SIOCSIFHWADDR)"));
    assert!(change(Backend::Simulated, ThreadKind::Vmm).is_none());
    assert!(change(Backend::Firecracker, ThreadKind::VirtioInputWorker).is_none());
}

#[test]
fn no_change_allows_a_tap_changing_ioctl() {
    for change in FILTER_CHANGES {
        assert!(tap_changing(change.added).is_empty(), "{change:?}");
    }
    assert_eq!(
        tap_changing(&["flock", "ioctl(SIOCSIFHWADDR)"]),
        ["ioctl(SIOCSIFHWADDR)"]
    );
}
