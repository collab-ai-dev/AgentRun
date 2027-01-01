use super::*;

fn capacity_keys(capacity: &CapacitySettings) -> Vec<String> {
    let mut check = Check::default();
    capacity.check(&mut check);
    check.keys()
}

fn machine_keys(machine: &MachineSettings) -> Vec<String> {
    let mut check = Check::default();
    machine.check(&mut check);
    check.keys()
}

fn diagnostics_keys(diagnostics: &DiagnosticsSettings, node_reserve_mib: u64) -> Vec<String> {
    let mut check = Check::default();
    diagnostics.check(&mut check, node_reserve_mib);
    check.keys()
}

#[test]
fn the_defaults_are_the_documented_ones_and_valid() {
    let c = CapacitySettings::default();
    assert_eq!(c.cpu.overcommit, 20.0);
    assert_eq!(c.cpu.reserved, 1);
    assert_eq!(c.memory.overcommit, 8.0);
    assert_eq!(c.memory.reserved_mib, 2_048);
    assert_eq!(c.memory.min_available_mib, 1_024);
    assert_eq!(c.memory.start_reserve_mib, 256);
    assert_eq!(c.memory.elevated_used_ratio, 0.85);
    assert_eq!(c.memory.elevated_stall_percent, 10.0);
    assert_eq!(c.memory.high_used_ratio, 0.95);
    assert_eq!(c.memory.vmm_page_cache_mib, 128);
    assert_eq!(c.disk.overcommit, 2.0);
    assert_eq!(
        (
            c.disk.evict_above,
            c.disk.evict_to,
            c.disk.high_above,
            c.disk.refuse_above
        ),
        (0.85, 0.75, 0.90, 0.95)
    );
    assert_eq!(c.disk.node_reserve_mib, 0);
    assert_eq!(c.disk.usage_refresh_secs, 5);
    assert!(c.disk.volumes.is_empty());
    let o = c.overhead;
    assert_eq!(
        (
            o.memory_base_mib,
            o.memory_per_guest_gib_mib,
            o.memory_per_vcpu_mib,
            o.memory_remote_mib,
            o.cpu_millicores
        ),
        (48, 16, 4, 15, 0)
    );
    assert_eq!(
        (
            o.pvm_shadow_limit_per_guest_gib_mib,
            o.pvm_shadow_charge_per_guest_gib_mib
        ),
        (41, 21)
    );
    assert!(capacity_keys(&c).is_empty());
    let m = MachineSettings::default();
    assert_eq!(
        (m.default_vcpus, m.default_mem_mib, m.min_vcpus, m.max_vcpus),
        (2, 2_048, 1, 16)
    );
    assert_eq!((m.min_mem_mib, m.max_mem_mib), (128, 32_768));
    assert!(m.balloon_free_page_reporting && m.page_reporting_order.is_none());
    assert!(!m.given_back_huge_pages);
    assert_eq!(m.trim_free_lists_secs, 10);
    assert!(machine_keys(&m).is_empty());
    let d = DiagnosticsSettings::default();
    assert_eq!(
        (d.retention_hours, d.max_mib, d.keep_samples, d.keep_events),
        (72, 1_024, 60, 8)
    );
    assert_eq!(
        (
            d.drain_period_secs,
            d.drain_threads,
            d.period_secs,
            d.top_n,
            d.watermark_percent
        ),
        (30, 4, 5, 10, 75)
    );
    assert!(diagnostics_keys(&d, 0).is_empty());
}

#[test]
fn overcommit_factors_are_bounded() {
    for (key, set, max) in [
        (
            "capacity.cpu.overcommit",
            (|c: &mut CapacitySettings, v: f64| c.cpu.overcommit = v) as fn(&mut _, _),
            32.0,
        ),
        (
            "capacity.memory.overcommit",
            |c: &mut CapacitySettings, v: f64| c.memory.overcommit = v,
            16.0,
        ),
        (
            "capacity.disk.overcommit",
            |c: &mut CapacitySettings, v: f64| c.disk.overcommit = v,
            16.0,
        ),
    ] {
        for good in [1.0, max] {
            let mut c = CapacitySettings::default();
            set(&mut c, good);
            assert!(capacity_keys(&c).is_empty(), "{key} {good}");
        }
        for bad in [0.999, max + 0.001, f64::NAN, f64::INFINITY] {
            let mut c = CapacitySettings::default();
            set(&mut c, bad);
            assert_eq!(capacity_keys(&c), [key], "{key} {bad}");
        }
    }
}

#[test]
fn memory_thresholds_are_ordered() {
    let set = |elevated: f64, high: f64| {
        let mut c = CapacitySettings::default();
        c.memory.elevated_used_ratio = elevated;
        c.memory.high_used_ratio = high;
        capacity_keys(&c)
    };
    assert!(set(0.5, 1.0).is_empty());
    for (elevated, high) in [(0.0, 0.9), (0.9, 0.9), (0.95, 0.9), (0.5, 1.01)] {
        assert_eq!(
            set(elevated, high),
            ["capacity.memory"],
            "{elevated} {high}"
        );
    }
    let stall = |percent: f64| {
        let mut c = CapacitySettings::default();
        c.memory.elevated_stall_percent = percent;
        capacity_keys(&c)
    };
    assert!(stall(100.0).is_empty());
    assert!(stall(0.01).is_empty());
    assert_eq!(stall(0.0), ["capacity.memory.elevated_stall_percent"]);
    assert_eq!(stall(100.1), ["capacity.memory.elevated_stall_percent"]);
    let mut floors = CapacitySettings::default();
    floors.memory.min_available_mib = 0;
    floors.memory.start_reserve_mib = 0;
    assert_eq!(
        capacity_keys(&floors),
        [
            "capacity.memory.min_available_mib",
            "capacity.memory.start_reserve_mib"
        ]
    );
}

#[test]
fn disk_watermarks_are_ordered() {
    let set = |to: f64, evict: f64, high: f64, refuse: f64| {
        let mut c = CapacitySettings::default();
        c.disk.evict_to = to;
        c.disk.evict_above = evict;
        c.disk.high_above = high;
        c.disk.refuse_above = refuse;
        capacity_keys(&c)
    };
    assert!(set(0.1, 0.5, 0.5, 0.5).is_empty());
    assert!(set(0.1, 0.5, 0.9, 1.0).is_empty());
    for (to, evict, high, refuse) in [
        (0.0, 0.5, 0.6, 0.7),
        (0.5, 0.5, 0.6, 0.7),
        (0.4, 0.61, 0.6, 0.7),
        (0.4, 0.5, 0.71, 0.7),
        (0.4, 0.5, 0.6, 1.01),
    ] {
        assert_eq!(
            set(to, evict, high, refuse),
            ["capacity.disk"],
            "{to} {evict} {high} {refuse}"
        );
    }
    for (refresh, ok) in [(0, false), (1, true), (3_600, true), (3_601, false)] {
        let mut c = CapacitySettings::default();
        c.disk.usage_refresh_secs = refresh;
        assert_eq!(capacity_keys(&c).is_empty(), ok, "{refresh}");
    }
}

#[test]
fn a_volume_states_a_reserve_only_when_mixed() {
    let volume = |mount: &str, role, reserve| VolumeSettings {
        mount: mount.into(),
        role,
        reserve_mib: reserve,
    };
    let mut c = CapacitySettings::default();
    c.disk.volumes = vec![
        volume("/", VolumeRole::Internal, None),
        volume("/data", VolumeRole::Sellable, None),
        volume("/scratch", VolumeRole::Mixed, Some(1_024)),
    ];
    assert!(capacity_keys(&c).is_empty());
    for bad in [
        volume("/a", VolumeRole::Mixed, None),
        volume("/a", VolumeRole::Sellable, Some(1)),
        volume("/a", VolumeRole::Internal, Some(1)),
        volume("relative", VolumeRole::Internal, None),
    ] {
        let mut c = CapacitySettings::default();
        c.disk.volumes = vec![bad];
        assert_eq!(capacity_keys(&c).len(), 1);
    }
    c.disk
        .volumes
        .push(volume("/data", VolumeRole::Sellable, None));
    assert_eq!(capacity_keys(&c), ["capacity.disk.volumes"]);
    assert!(VolumeRole::Mixed.holds_guests());
    assert!(VolumeRole::Sellable.holds_guests());
    assert!(!VolumeRole::Internal.holds_guests());
}

#[test]
fn an_order_of_free_blocks_is_one_the_guest_s_kernel_hands_out() {
    for (order, refused) in [(0, true), (1, false), (10, false), (11, true)] {
        let machine = MachineSettings {
            page_reporting_order: Some(order),
            ..MachineSettings::default()
        };
        let keys = machine_keys(&machine);
        assert_eq!(keys == ["machine.page_reporting_order"], refused, "{order}");
        assert_eq!(keys.is_empty(), !refused, "{order}");
    }
}

#[test]
fn the_free_lists_are_looked_at_at_least_once_an_hour_or_never() {
    for (secs, refused) in [(0, false), (1, false), (3_600, false), (3_601, true)] {
        let machine = MachineSettings {
            trim_free_lists_secs: secs,
            ..MachineSettings::default()
        };
        let expected: &[&str] = if refused {
            &["machine.trim_free_lists_secs"]
        } else {
            &[]
        };
        assert_eq!(machine_keys(&machine), expected, "{secs}");
    }
}

#[test]
fn machine_bounds_are_checked_at_their_edges() {
    let base = MachineSettings::default();
    let goods = [
        MachineSettings {
            min_vcpus: 1,
            default_vcpus: 1,
            max_vcpus: 1,
            ..base
        },
        MachineSettings {
            max_vcpus: 1_024,
            ..base
        },
        MachineSettings {
            min_mem_mib: 128,
            default_mem_mib: 128,
            max_mem_mib: 128,
            ..base
        },
        MachineSettings {
            max_mem_mib: DISK_FORMAT_MAX_MIB,
            ..base
        },
    ];
    for good in goods {
        assert!(machine_keys(&good).is_empty(), "{good:?}");
    }
    let bads = [
        MachineSettings {
            min_vcpus: 0,
            ..base
        },
        MachineSettings {
            min_vcpus: 3,
            ..base
        },
        MachineSettings {
            default_vcpus: 17,
            ..base
        },
        MachineSettings {
            max_vcpus: 1_025,
            ..base
        },
        MachineSettings {
            min_mem_mib: 127,
            ..base
        },
        MachineSettings {
            min_mem_mib: 4_096,
            ..base
        },
        MachineSettings {
            default_mem_mib: 32_769,
            ..base
        },
        MachineSettings {
            max_mem_mib: DISK_FORMAT_MAX_MIB + 1,
            ..base
        },
    ];
    for bad in bads {
        assert_eq!(machine_keys(&bad), ["machine"], "{bad:?}");
    }
    assert!(base.fits_sellable(16_000, 32_768));
    assert!(!base.fits_sellable(15_999, 32_768));
    assert!(!base.fits_sellable(16_000, 32_767));
}

#[test]
fn diagnostics_bounds_are_checked_at_their_edges() {
    let base = DiagnosticsSettings::default();
    let cases: Vec<(&str, DiagnosticsSettings, DiagnosticsSettings)> = vec![
        (
            "diagnostics.retention_hours",
            DiagnosticsSettings {
                retention_hours: 8_760,
                ..base
            },
            DiagnosticsSettings {
                retention_hours: 8_761,
                ..base
            },
        ),
        (
            "diagnostics.retention_hours",
            DiagnosticsSettings {
                retention_hours: 1,
                ..base
            },
            DiagnosticsSettings {
                retention_hours: 0,
                ..base
            },
        ),
        (
            "diagnostics.max_mib",
            DiagnosticsSettings {
                max_mib: 16,
                ..base
            },
            DiagnosticsSettings {
                max_mib: 15,
                ..base
            },
        ),
        (
            "diagnostics.keep_samples",
            DiagnosticsSettings {
                keep_samples: 10_000,
                ..base
            },
            DiagnosticsSettings {
                keep_samples: 10_001,
                ..base
            },
        ),
        (
            "diagnostics.keep_events",
            DiagnosticsSettings {
                keep_events: 1,
                ..base
            },
            DiagnosticsSettings {
                keep_events: 0,
                ..base
            },
        ),
        (
            "diagnostics.drain_period_secs",
            DiagnosticsSettings {
                drain_period_secs: 60,
                ..base
            },
            DiagnosticsSettings {
                drain_period_secs: 61,
                ..base
            },
        ),
        (
            "diagnostics.drain_threads",
            DiagnosticsSettings {
                drain_threads: 64,
                ..base
            },
            DiagnosticsSettings {
                drain_threads: 65,
                ..base
            },
        ),
        (
            "diagnostics.period_secs",
            DiagnosticsSettings {
                period_secs: 1,
                ..base
            },
            DiagnosticsSettings {
                period_secs: 0,
                ..base
            },
        ),
        (
            "diagnostics.top_n",
            DiagnosticsSettings { top_n: 32, ..base },
            DiagnosticsSettings { top_n: 33, ..base },
        ),
        (
            "diagnostics.watermark_percent",
            DiagnosticsSettings {
                watermark_percent: 100,
                ..base
            },
            DiagnosticsSettings {
                watermark_percent: 101,
                ..base
            },
        ),
    ];
    for (key, good, bad) in cases {
        assert!(diagnostics_keys(&good, 0).is_empty(), "{key}");
        assert_eq!(diagnostics_keys(&bad, 0), [key], "{key}");
    }
    // Held to a quarter of a set node reserve.
    assert!(diagnostics_keys(&base, 4_096).is_empty());
    assert_eq!(diagnostics_keys(&base, 4_095), ["diagnostics.max_mib"]);
}

#[test]
fn components_sum_and_name_each_units_protection() {
    let components = CapacityComponents::default();
    assert_eq!(components.memory_mib(), 256 + 4_096 + 256);
    assert_eq!(components.cpu_millicores(), 1_000 + 2_000 + 1_000);
    assert_eq!(
        components.unit_memory_protection(),
        [
            ("agentrund.service", MemoryProtection::Low(256)),
            ("agentrund-remote.service", MemoryProtection::Min(4_096)),
            ("agentrund-net.service", MemoryProtection::Low(256)),
        ]
    );
}
