use super::*;
use crate::error::LaunchError;

const GIB: u64 = 1_024;

fn settings() -> SellableSettings {
    SellableSettings {
        max_sandboxes: 4_096,
        max_network_slots: 4_096,
        cpu_overcommit: Overcommit::from_factor(20.0, Overcommit::CPU_MAX).unwrap(),
        cpu_reserved_millicores: 1_000,
        memory_overcommit: Overcommit::from_factor(8.0, Overcommit::MEMORY_MAX).unwrap(),
        memory_reserved_mib: 2_048,
        disk_overcommit: Overcommit::from_factor(2.0, Overcommit::DISK_MAX).unwrap(),
        disk_refuse_above_ppm: 950_000,
        disk_node_reserve_mib: 0,
        components: ComponentRequests::default(),
    }
}

fn host(memory_mib: u64, cpus: u32, volumes: Vec<GuestVolume>) -> HostFacts {
    HostFacts {
        physical_memory_mib: memory_mib,
        logical_cpus: cpus,
        guest_volumes: volumes,
        native_networking: true,
        free_page_reporting: true,
    }
}

#[test]
fn a_large_host_sells_its_cpus_and_memory_times_the_factors() {
    // 503 GiB, 240 CPUs.
    let facts = host(
        503 * GIB,
        240,
        vec![GuestVolume {
            size_mib: 10_000 * GIB,
            role: VolumeRole::Sellable,
        }],
    );
    let sellable = Sellable::derive(&facts, &settings()).unwrap();
    let ceiling = sellable.ceiling();
    // (240 - 1 - 4) * 1000 * 20.
    assert_eq!(ceiling.vcpu_millicores(), 4_700_000);
    // (503 GiB - 2 GiB - 4.5 GiB) * 8.
    let schedulable = 503 * GIB - 2_048 - (256 + 4_096 + 256);
    assert_eq!(sellable.schedulable_memory_mib(), schedulable);
    assert_eq!(ceiling.memory_mib(), schedulable * 8);
    assert!((3_900..=4_000).contains(&(ceiling.memory_mib() / GIB)));
    assert_eq!(ceiling.sandboxes(), 4_096);
    assert_eq!(ceiling.network_slots(), 4_096);
}

#[test]
fn sellable_disk_keeps_the_refuse_margin_the_mixed_reserve_and_the_node_reserve() {
    let size = 1_000 * GIB;
    let facts = host(64 * GIB, 32, vec![GuestVolume::default_mixed(size)]);
    let sellable = Sellable::derive(&facts, &settings()).unwrap();
    // 0.95 of the volume, less a tenth for the host, less a twentieth (capped at 16 GiB).
    let node_reserve = (size / 20).min(NODE_RESERVE_MAX_MIB);
    assert_eq!(sellable.node_reserve_mib(), node_reserve);
    let expected = (size * 95 / 100 - size / 10 - node_reserve) * 2;
    assert_eq!(sellable.ceiling().disk_mib(), expected);
    assert_eq!(sellable.guest_volume_mib(), size);
}

#[test]
fn a_small_volume_keeps_a_twentieth_and_a_set_reserve_is_taken_as_is() {
    let size = 100 * GIB;
    let facts = host(
        64 * GIB,
        32,
        vec![GuestVolume {
            size_mib: size,
            role: VolumeRole::Sellable,
        }],
    );
    let sellable = Sellable::derive(&facts, &settings()).unwrap();
    assert_eq!(sellable.node_reserve_mib(), size / 20);
    assert_eq!(
        sellable.ceiling().disk_mib(),
        (size * 95 / 100 - size / 20) * 2
    );

    let mut set = settings();
    set.disk_node_reserve_mib = 7 * GIB;
    let sellable = Sellable::derive(&facts, &set).unwrap();
    assert_eq!(sellable.node_reserve_mib(), 7 * GIB);
}

#[test]
fn every_data_volume_is_sold_as_one() {
    let facts = host(
        64 * GIB,
        32,
        vec![
            GuestVolume {
                size_mib: 500 * GIB,
                role: VolumeRole::Sellable,
            },
            GuestVolume {
                size_mib: 500 * GIB,
                role: VolumeRole::Mixed {
                    reserve_mib: 10 * GIB,
                },
            },
        ],
    );
    let sellable = Sellable::derive(&facts, &settings()).unwrap();
    let below = 1_000 * GIB * 95 / 100;
    assert_eq!(
        sellable.ceiling().disk_mib(),
        (below - 10 * GIB - NODE_RESERVE_MAX_MIB) * 2
    );
}

#[test]
fn no_native_networking_sells_no_slot() {
    let mut facts = host(64 * GIB, 32, vec![GuestVolume::default_mixed(100 * GIB)]);
    facts.native_networking = false;
    let sellable = Sellable::derive(&facts, &settings()).unwrap();
    assert_eq!(sellable.ceiling().network_slots(), 0);
}

#[test]
fn memory_overcommit_needs_free_page_reporting() {
    let mut facts = host(64 * GIB, 32, vec![GuestVolume::default_mixed(100 * GIB)]);
    facts.free_page_reporting = false;
    let error = Sellable::derive(&facts, &settings()).unwrap_err();
    assert!(matches!(
        error,
        LaunchError::OvercommitWithoutReporting { .. }
    ));
    let mut one = settings();
    one.memory_overcommit = Overcommit::ONE;
    assert!(Sellable::derive(&facts, &one).is_ok());
}

#[test]
fn a_host_whose_reserves_take_everything_sells_nothing() {
    let reserved = 2_048 + 256 + 4_096 + 256;
    let at_edge = host(reserved, 32, vec![GuestVolume::default_mixed(100 * GIB)]);
    assert!(matches!(
        Sellable::derive(&at_edge, &settings()).unwrap_err(),
        LaunchError::HostTooSmall {
            resource: "memory",
            ..
        }
    ));
    let one_more = host(
        reserved + 1,
        32,
        vec![GuestVolume::default_mixed(100 * GIB)],
    );
    assert_eq!(
        Sellable::derive(&one_more, &settings())
            .unwrap()
            .ceiling()
            .memory_mib(),
        8
    );

    // 5 CPUs less 1 reserved and 4 of components leave nothing.
    let cpus = host(64 * GIB, 5, vec![GuestVolume::default_mixed(100 * GIB)]);
    assert!(matches!(
        Sellable::derive(&cpus, &settings()).unwrap_err(),
        LaunchError::HostTooSmall {
            resource: "vCPU",
            ..
        }
    ));
    let six = host(64 * GIB, 6, vec![GuestVolume::default_mixed(100 * GIB)]);
    assert_eq!(
        Sellable::derive(&six, &settings())
            .unwrap()
            .ceiling()
            .vcpu_millicores(),
        20_000
    );

    let disk = host(
        64 * GIB,
        32,
        vec![GuestVolume {
            size_mib: 100,
            role: VolumeRole::Mixed { reserve_mib: 100 },
        }],
    );
    assert!(matches!(
        Sellable::derive(&disk, &settings()).unwrap_err(),
        LaunchError::HostTooSmall {
            resource: "disk",
            ..
        }
    ));
}

#[test]
fn settings_out_of_range_are_refused() {
    let facts = host(64 * GIB, 32, vec![GuestVolume::default_mixed(100 * GIB)]);
    let mut zero = settings();
    zero.max_sandboxes = 0;
    assert!(Sellable::derive(&facts, &zero).is_err());
    let mut many = settings();
    many.max_sandboxes = MAX_SANDBOXES_LIMIT + 1;
    assert!(Sellable::derive(&facts, &many).is_err());
    let mut refuse = settings();
    refuse.disk_refuse_above_ppm = PPM + 1;
    assert!(Sellable::derive(&facts, &refuse).is_err());
    refuse.disk_refuse_above_ppm = 0;
    assert!(Sellable::derive(&facts, &refuse).is_err());
    let no_volume = host(64 * GIB, 32, Vec::new());
    assert!(Sellable::derive(&no_volume, &settings()).is_err());
}
