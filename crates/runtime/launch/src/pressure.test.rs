use super::*;

/// Divisible by a thousand and by sixty-four, so every reading below is exact.
const TOTAL: u64 = 64_000 * MIB;

fn pressure() -> HostPressure {
    HostPressure::new(PressureThresholds::default()).unwrap()
}

/// A reading of `used_permille` thousandths of the host used.
fn used(used_permille: u64, stall_centipercent: u32) -> MemoryReading {
    MemoryReading {
        total_bytes: TOTAL,
        available_bytes: TOTAL - TOTAL / 1_000 * used_permille,
        stall_centipercent,
    }
}

#[test]
fn memory_rises_at_each_threshold() {
    let mut p = pressure();
    assert_eq!(p.observe_memory(&used(849, 0)).after, PressureLevel::Normal);
    let change = p.observe_memory(&used(850, 0));
    assert_eq!(change.after, PressureLevel::Elevated);
    assert_eq!(change.entered(), Some(PressureLevel::Elevated));
    assert_eq!(
        p.observe_memory(&used(949, 0)).after,
        PressureLevel::Elevated
    );
    assert_eq!(p.observe_memory(&used(950, 0)).after, PressureLevel::High);
    assert_eq!(p.level(), PressureLevel::High);
}

#[test]
fn a_stall_alone_raises_memory_to_elevated() {
    let mut p = pressure();
    assert_eq!(
        p.observe_memory(&used(100, 999)).after,
        PressureLevel::Normal
    );
    assert_eq!(
        p.observe_memory(&used(100, 1_000)).after,
        PressureLevel::Elevated
    );
    // It falls only below half its threshold.
    assert_eq!(
        p.observe_memory(&used(100, 500)).after,
        PressureLevel::Elevated
    );
    assert_eq!(
        p.observe_memory(&used(100, 499)).after,
        PressureLevel::Normal
    );
}

#[test]
fn memory_falls_only_0_02_below_the_threshold_it_leaves() {
    let mut p = pressure();
    p.observe_memory(&used(960, 0));
    assert_eq!(p.memory_level(), PressureLevel::High);
    // 0.931 is above 0.95 - 0.02.
    assert_eq!(p.observe_memory(&used(931, 0)).after, PressureLevel::High);
    // At 0.93 exactly it falls, to elevated (above 0.85).
    let change = p.observe_memory(&used(930, 0));
    assert_eq!(change.after, PressureLevel::Elevated);
    assert_eq!(change.entered(), None);
    assert_eq!(
        p.observe_memory(&used(831, 0)).after,
        PressureLevel::Elevated
    );
    assert_eq!(p.observe_memory(&used(830, 0)).after, PressureLevel::Normal);
}

#[test]
fn memory_falls_straight_from_high_to_normal_on_a_low_reading() {
    let mut p = pressure();
    p.observe_memory(&used(990, 0));
    assert_eq!(p.observe_memory(&used(100, 0)).after, PressureLevel::Normal);
}

#[test]
fn memory_below_its_floor_is_critical_until_0_02_of_the_host_above_it() {
    let mut p = pressure();
    let floor = 1_024 * MIB;
    let below = MemoryReading {
        total_bytes: TOTAL,
        available_bytes: floor - 1,
        stall_centipercent: 0,
    };
    assert_eq!(p.observe_memory(&below).after, PressureLevel::Critical);
    let margin = TOTAL / 50;
    let just_short = MemoryReading {
        available_bytes: floor + margin - 1,
        ..below
    };
    assert_eq!(p.observe_memory(&just_short).after, PressureLevel::Critical);
    let clear = MemoryReading {
        available_bytes: floor + margin,
        ..below
    };
    // Used is above 0.95 still: high.
    assert_eq!(p.observe_memory(&clear).after, PressureLevel::High);
    let at_floor = MemoryReading {
        available_bytes: floor,
        ..below
    };
    let mut fresh = pressure();
    assert_eq!(fresh.observe_memory(&at_floor).after, PressureLevel::High);
}

#[test]
fn disk_rises_above_each_watermark_and_falls_0_02_below() {
    let mut p = pressure();
    assert_eq!(p.observe_disk(850_000).after, PressureLevel::Normal);
    assert_eq!(p.observe_disk(850_001).after, PressureLevel::Elevated);
    assert_eq!(p.observe_disk(900_000).after, PressureLevel::Elevated);
    let high = p.observe_disk(900_001);
    assert_eq!(high.entered(), Some(PressureLevel::High));
    // Holding high is not entering it: no second freeing of paused bytes.
    let held = p.observe_disk(920_000);
    assert_eq!(held.after, PressureLevel::High);
    assert_eq!(held.entered(), None);
    assert_eq!(p.observe_disk(950_001).after, PressureLevel::Critical);
    assert_eq!(p.observe_disk(930_001).after, PressureLevel::Critical);
    assert_eq!(p.observe_disk(930_000).after, PressureLevel::High);
    assert_eq!(p.observe_disk(880_001).after, PressureLevel::High);
    assert_eq!(p.observe_disk(880_000).after, PressureLevel::Elevated);
    assert_eq!(p.observe_disk(830_001).after, PressureLevel::Elevated);
    assert_eq!(p.observe_disk(830_000).after, PressureLevel::Normal);
}

#[test]
fn the_ledger_is_critical_at_any_ceiling_and_the_level_is_the_worst_reading() {
    let mut p = pressure();
    p.observe_disk(860_000);
    assert_eq!(p.level(), PressureLevel::Elevated);
    assert_eq!(
        p.observe_ledger(true).entered(),
        Some(PressureLevel::Critical)
    );
    assert_eq!(p.level(), PressureLevel::Critical);
    p.observe_ledger(false);
    assert_eq!(p.ledger_level(), PressureLevel::Normal);
    assert_eq!(p.level(), PressureLevel::Elevated);
    assert_eq!(p.disk_level(), PressureLevel::Elevated);
}

#[test]
fn each_level_refuses_what_it_names() {
    let cases = [
        (PressureLevel::Normal, [true, true, true, true, true]),
        (PressureLevel::Elevated, [true, true, false, false, true]),
        (PressureLevel::High, [true, false, false, false, true]),
        (PressureLevel::Critical, [false, false, false, false, true]),
    ];
    for (level, [ls, be, warm, grow, take]) in cases {
        let mut p = pressure();
        match level {
            PressureLevel::Normal => {}
            PressureLevel::Elevated => {
                p.observe_disk(860_000);
            }
            PressureLevel::High => {
                p.observe_disk(910_000);
            }
            PressureLevel::Critical => {
                p.observe_ledger(true);
            }
        }
        assert_eq!(p.level(), level);
        let ok = |addition| p.admits(addition).is_ok();
        assert_eq!(
            ok(Addition::Start(SandboxClass::LatencySensitive)),
            ls,
            "{level:?}"
        );
        assert_eq!(
            ok(Addition::Start(SandboxClass::BestEffort)),
            be,
            "{level:?}"
        );
        assert_eq!(ok(Addition::WarmBuild), warm, "{level:?}");
        assert_eq!(ok(Addition::Grow), grow, "{level:?}");
        assert_eq!(ok(Addition::TakeRunningStock), take, "{level:?}");
        assert_eq!(p.ends_idle_stock(), level >= PressureLevel::High);
    }
    let mut p = pressure();
    p.observe_disk(910_000);
    let refusal = p.admits(Addition::WarmBuild).unwrap_err();
    assert_eq!(refusal.code(), crate::RefusalCode::CapacityUnavailable);
    assert_eq!(
        refusal.detail(),
        "HOST_PRESSURE: the host is at high pressure"
    );
}

#[test]
fn host_memory_is_reported_in_sixty_fourths_moving_a_whole_step_from_the_middle() {
    let mut p = pressure();
    assert_eq!(p.memory_step(), None);
    // 0.5 of the host: step 32, whose middle is 32.5 / 64.
    p.observe_memory(&used(500, 0));
    assert_eq!(p.memory_step(), Some(32));
    assert_eq!(p.reported_used_mib(64 * 1_024), Some(32 * 1_024));
    // Crossing into step 33 does not move the report: not a whole step from the middle.
    let step = TOTAL / 64;
    let at = |steps_times_two: u64| MemoryReading {
        total_bytes: TOTAL,
        available_bytes: TOTAL - step * steps_times_two / 2,
        stall_centipercent: 0,
    };
    p.observe_memory(&at(67)); // 33.5 / 64: exactly one step from 32.5.
    assert_eq!(p.memory_step(), Some(33));
    p.observe_memory(&at(66)); // 33 / 64: half a step from 33.5.
    assert_eq!(p.memory_step(), Some(33));
    p.observe_memory(&at(65)); // 32.5 / 64: one step from 33.5.
    assert_eq!(p.memory_step(), Some(32));
    // A full host reports every step.
    p.observe_memory(&used(1_000, 0));
    assert_eq!(p.memory_step(), Some(64));
}

#[test]
fn thresholds_out_of_order_are_refused() {
    let base = PressureThresholds::default();
    let bad = [
        PressureThresholds {
            memory_elevated_used_ppm: 0,
            ..base
        },
        PressureThresholds {
            memory_elevated_used_ppm: 950_000,
            ..base
        },
        PressureThresholds {
            memory_high_used_ppm: 1_000_001,
            ..base
        },
        PressureThresholds {
            memory_elevated_stall_centipercent: 0,
            ..base
        },
        PressureThresholds {
            memory_elevated_stall_centipercent: 10_001,
            ..base
        },
        PressureThresholds {
            memory_min_available_mib: 0,
            ..base
        },
        PressureThresholds {
            disk_evict_above_ppm: 0,
            ..base
        },
        PressureThresholds {
            disk_evict_above_ppm: 910_000,
            ..base
        },
        PressureThresholds {
            disk_high_above_ppm: 960_000,
            ..base
        },
        PressureThresholds {
            disk_refuse_above_ppm: 1_000_001,
            ..base
        },
    ];
    for thresholds in bad {
        assert!(HostPressure::new(thresholds).is_err(), "{thresholds:?}");
    }
    let edges = PressureThresholds {
        memory_high_used_ppm: 1_000_000,
        memory_elevated_stall_centipercent: 10_000,
        disk_evict_above_ppm: 900_000,
        disk_high_above_ppm: 900_000,
        disk_refuse_above_ppm: 1_000_000,
        ..base
    };
    assert!(HostPressure::new(edges).is_ok());
    assert_eq!(level_text(PressureLevel::Critical), "critical");
}
