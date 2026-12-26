use super::*;

#[test]
fn a_snapshot_bound_is_the_larger_of_its_floor_and_the_memory_at_64_mib_per_second() {
    let fc = Timeouts::FIRECRACKER;
    assert_eq!(fc.snapshot(2 << 30), Duration::from_secs(120));
    assert_eq!(fc.snapshot(64 << 30), Duration::from_secs(1024));
    let ch = Timeouts::CLOUD_HYPERVISOR;
    assert_eq!(ch.snapshot(0), Duration::from_secs(10));
    assert_eq!(ch.snapshot(1 << 30), Duration::from_secs(16));
    assert_eq!(ch.snapshot((1 << 30) + 1), Duration::from_secs(17));
}

#[test]
fn each_backend_has_its_bounds() {
    assert_eq!(
        Timeouts::of(Backend::Firecracker).pause_resume,
        Duration::from_secs(35)
    );
    assert_eq!(
        Timeouts::of(Backend::Firecracker).control,
        Duration::from_secs(2)
    );
    for backend in [Backend::Firecracker, Backend::CloudHypervisor] {
        assert_eq!(Timeouts::of(backend).boot, Duration::from_secs(10));
    }
    assert_eq!(
        Timeouts::of(Backend::CloudHypervisor).control,
        Duration::from_secs(10)
    );
    assert_eq!(
        Timeouts::of(Backend::CloudHypervisor).api_ready,
        Duration::from_secs(15)
    );
    assert_eq!(
        Timeouts::of(Backend::Firecracker).api_ready,
        Duration::from_secs(2)
    );
    assert_eq!(Timeouts::of(Backend::Simulated).kill_exit, KILL_EXIT_BOUND);
    let configured = Timeouts::cloud_hypervisor(Duration::from_secs(3));
    assert_eq!(configured.api_ready, Duration::from_secs(3));
    assert_eq!(configured.control, Duration::from_secs(10));
}
