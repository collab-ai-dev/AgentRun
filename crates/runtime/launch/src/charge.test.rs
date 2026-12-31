use super::*;
use crate::error::LaunchError;

fn default_policy() -> ChargePolicy {
    ChargePolicy::new(
        Overhead::default(),
        Overcommit::from_factor(20.0, Overcommit::CPU_MAX).unwrap(),
        Overcommit::from_factor(8.0, Overcommit::MEMORY_MAX).unwrap(),
    )
}

fn demand(vcpus: u32, memory_mib: u64) -> SandboxDemand {
    SandboxDemand {
        vcpus,
        memory_mib,
        disk_mib: 4_096,
        scratch_mib: 0,
        native_network: true,
    }
}

#[test]
fn the_worked_example_charges_2872_mib() {
    let policy = default_policy();
    assert_eq!(policy.overhead().memory_mib(2, 2_048).unwrap(), 103);
    assert_eq!(policy.overhead().vmm_resident_mib(2, 2_048).unwrap(), 88);
    let charge = policy.running(&demand(2, 2_048)).unwrap();
    assert_eq!(charge.memory_mib(), 2_872);
    assert_eq!(charge.vcpu_millicores(), 2_000);
    assert_eq!(charge.sandboxes(), 1);
    assert_eq!(charge.disk_mib(), 4_096);
    assert_eq!(charge.network_slots(), 1);
}

#[test]
fn the_guest_share_of_the_overhead_rounds_up_to_a_whole_mib() {
    let overhead = Overhead::default();
    // 16 MiB per GiB of 1,500 MiB is 23.4375 MiB: 24.
    assert_eq!(overhead.vmm_resident_mib(1, 1_500).unwrap(), 48 + 24 + 4);
    // A whole GiB is exact.
    assert_eq!(overhead.vmm_resident_mib(1, 1_024).unwrap(), 48 + 16 + 4);
    // One MiB still costs a whole MiB of overhead.
    assert_eq!(overhead.vmm_resident_mib(0, 1).unwrap(), 48 + 1);
}

#[test]
fn the_overhead_times_a_fractional_factor_rounds_up() {
    let policy = ChargePolicy::new(
        Overhead::default(),
        Overcommit::ONE,
        Overcommit::from_factor(1.5, Overcommit::MEMORY_MAX).unwrap(),
    );
    // 103 * 1.5 = 154.5: 155.
    assert_eq!(
        policy.running(&demand(2, 2_048)).unwrap().memory_mib(),
        2_048 + 155
    );
}

#[test]
fn a_guest_of_a_pvm_host_is_charged_for_its_shadow_pages() {
    let shape = demand(4, 8_192);
    let charged = |policy: ChargePolicy| policy.running(&shape).unwrap().memory_mib();
    let factor = default_policy().memory_overcommit.charge(8 * 21).unwrap();
    assert_eq!(
        charged(default_policy().with_shadow_pages(21)),
        charged(default_policy()) + factor
    );
    assert_eq!(default_policy().with_shadow_pages(0), default_policy());
}

#[test]
fn a_cpu_overhead_is_charged_times_the_cpu_factor() {
    let overhead = Overhead {
        cpu_millicores: 50,
        ..Overhead::default()
    };
    let policy = ChargePolicy::new(
        overhead,
        Overcommit::from_factor(2.0, Overcommit::CPU_MAX).unwrap(),
        Overcommit::ONE,
    );
    assert_eq!(
        policy.running(&demand(3, 512)).unwrap().vcpu_millicores(),
        3_000 + 100
    );
}

#[test]
fn a_row_is_charged_by_its_state() {
    let policy = default_policy();
    let mut d = demand(2, 2_048);
    d.scratch_mib = 1_024;
    assert_eq!(
        policy.charge(&d, ChargedState::Ended).unwrap(),
        Charge::ZERO
    );
    assert_eq!(
        policy
            .charge(
                &d,
                ChargedState::Paused {
                    keeps_scratch: false
                }
            )
            .unwrap(),
        Charge::new(0, 0, 0, 4_096, 0)
    );
    assert_eq!(
        policy
            .charge(
                &d,
                ChargedState::Paused {
                    keeps_scratch: true
                }
            )
            .unwrap(),
        Charge::new(0, 0, 0, 5_120, 0)
    );
    let running = policy.charge(&d, ChargedState::Running).unwrap();
    assert_eq!(running, Charge::new(1, 2_000, 2_872, 5_120, 1));
    d.native_network = false;
    assert_eq!(policy.running(&d).unwrap().network_slots(), 0);
}

#[test]
fn a_request_may_state_more_disk_never_less() {
    assert_eq!(SandboxDemand::root_disk_mib(4_096, None).unwrap(), 4_096);
    assert_eq!(
        SandboxDemand::root_disk_mib(4_096, Some(4_096)).unwrap(),
        4_096
    );
    assert_eq!(
        SandboxDemand::root_disk_mib(4_096, Some(8_192)).unwrap(),
        8_192
    );
    let error = SandboxDemand::root_disk_mib(4_096, Some(4_095)).unwrap_err();
    assert!(matches!(error, LaunchError::DiskBelowTemplate { .. }));
}

#[test]
fn overcommit_factors_are_bounded_from_1_to_their_maximum() {
    assert_eq!(Overcommit::from_factor(1.0, 16).unwrap(), Overcommit::ONE);
    assert_eq!(
        Overcommit::from_factor(16.0, 16).unwrap().thousandths(),
        16_000
    );
    assert!(Overcommit::from_factor(16.001, 16).is_err());
    assert!(Overcommit::from_factor(0.999, 16).is_err());
    assert!(Overcommit::from_factor(0.0, 16).is_err());
    assert!(Overcommit::from_factor(-2.0, 16).is_err());
    assert!(Overcommit::from_factor(f64::NAN, 16).is_err());
    assert!(Overcommit::from_factor(f64::INFINITY, 16).is_err());
    assert_eq!(
        Overcommit::from_factor(32.0, 32).unwrap().thousandths(),
        32_000
    );
    assert!(Overcommit::from_factor(32.5, 32).is_err());
    assert!(Overcommit::from_thousandths(999, 16).is_err());
    assert!(Overcommit::from_thousandths(16_001, 16).is_err());
    assert!(!Overcommit::ONE.overcommits());
    assert!(
        Overcommit::from_thousandths(1_001, 16)
            .unwrap()
            .overcommits()
    );
    assert_eq!(
        Overcommit::from_factor(2.5, 16).unwrap().to_string(),
        "2.500"
    );
}

#[test]
fn selling_rounds_down_and_charging_rounds_up() {
    let factor = Overcommit::from_thousandths(1_500, 16).unwrap();
    assert_eq!(factor.sell(3).unwrap(), 4);
    assert_eq!(factor.charge(3).unwrap(), 5);
    assert_eq!(factor.sell(0).unwrap(), 0);
    assert_eq!(factor.charge(0).unwrap(), 0);
    assert!(
        Overcommit::from_factor(2.0, 16)
            .unwrap()
            .sell(u64::MAX)
            .is_err()
    );
}

#[test]
fn charge_arithmetic_is_checked() {
    let a = Charge::new(1, 2, 3, 4, 5);
    let b = Charge::new(1, 1, 1, 1, 1);
    assert_eq!(a.checked_add(&b), Some(Charge::new(2, 3, 4, 5, 6)));
    assert_eq!(a.checked_sub(&b), Some(Charge::new(0, 1, 2, 3, 4)));
    assert_eq!(b.checked_sub(&a), None);
    assert_eq!(b.saturating_sub(&a), Charge::new(0, 0, 0, 0, 0));
    assert_eq!(Charge::new(u64::MAX, 0, 0, 0, 0).checked_add(&b), None);
    assert_eq!(
        a.max(&Charge::new(0, 9, 0, 9, 0)),
        Charge::new(1, 9, 3, 9, 5)
    );
    assert!(b.fits_within(&a));
    assert!(!a.fits_within(&b));
    assert!(Charge::ZERO.is_zero());
    assert!(!b.is_zero());
    assert_eq!(a.with(Resource::Disk, 40).disk_mib(), 40);
}

#[test]
fn a_shortfall_names_the_first_short_resource() {
    let asked = Charge::new(1, 4_000, 2_048, 10, 1);
    let room = Charge::new(1, 1_000, 1_024, 0, 0);
    let shortfall = asked.shortfall(&room).unwrap();
    assert_eq!(shortfall.resource, Resource::Vcpu);
    assert_eq!(shortfall.asked, 4_000);
    assert_eq!(shortfall.left, 1_000);
    assert_eq!(
        shortfall.to_string(),
        "vCPU short: asked 4000 millicores, left 1000 millicores"
    );
    assert_eq!(asked.shortfall(&asked), None);
    let memory = Charge::new(0, 0, 10, 0, 0)
        .shortfall(&Charge::ZERO)
        .unwrap();
    assert_eq!(memory.to_string(), "memory short: asked 10 MiB, left 0 MiB");
    let slots = Charge::new(0, 0, 0, 0, 1).shortfall(&Charge::ZERO).unwrap();
    assert_eq!(slots.to_string(), "network slots short: asked 1, left 0");
}

#[test]
fn a_charge_converts_to_the_catalog_units_and_back() {
    let charge = Charge::new(1, 2_000, 2_872, 4_096, 1);
    let vector = charge.to_resource_vector().unwrap();
    assert_eq!(vector.get("sandbox"), 1);
    assert_eq!(vector.get("vcpu"), 2_000);
    assert_eq!(vector.get("memory"), 2_872 * MIB);
    assert_eq!(vector.get("disk"), 4_096 * MIB);
    assert_eq!(vector.get("native_network_slots"), 1);
    assert_eq!(vector.len(), 5);
    assert_eq!(Charge::from_resource_vector(&vector).unwrap(), charge);

    let partial = agentrun_scheduling::ResourceVector::of(&[("memory", MIB + 1)]).unwrap();
    assert_eq!(
        Charge::from_resource_vector(&partial).unwrap(),
        Charge::new(0, 0, 2, 0, 0)
    );
    let unknown = agentrun_scheduling::ResourceVector::of(&[("gpu", 1)]).unwrap();
    assert!(Charge::from_resource_vector(&unknown).is_err());
    assert!(
        Charge::new(0, 0, u64::MAX, 0, 0)
            .to_resource_vector()
            .is_err()
    );
}

#[test]
fn resource_names_are_the_catalogs() {
    let names: Vec<_> = Resource::ALL.iter().map(|r| r.name()).collect();
    assert_eq!(
        names,
        ["sandbox", "vcpu", "memory", "disk", "native_network_slots"]
    );
}
