use super::*;

fn keys(f: impl FnOnce(&mut Check)) -> Vec<String> {
    let mut check = Check::default();
    f(&mut check);
    check.keys()
}

#[test]
fn the_defaults_are_the_documented_ones_and_valid() {
    let l = LifecycleSettings::default();
    assert_eq!(l.terminal_retention_secs, 86_400);
    assert_eq!(l.max_create_budget_secs, 3_600);
    assert_eq!(l.create_operation_lifetime_secs, 3_600);
    assert_eq!(l.publication_deadline_secs, 1_800);
    assert_eq!(l.kept_copy_max_age_secs, 300);
    assert_eq!(l.agent_probe_period_secs, 60);
    assert_eq!(l.sweep_interval_secs, 10);
    assert_eq!(l.orphan_age_guard_secs, 600);
    assert_eq!(l.guest_answer_timeout_secs, 30);
    assert_eq!(l.expire_ttl.secs(), 86_400);
    assert_eq!(l.idle_pause_ttl.secs(), 1_800);
    assert!(keys(|c| l.check(c)).is_empty());
    let classes = ClassesSettings::default();
    assert_eq!(classes.latency_sensitive.reclaim_min_age_ms, 30_000);
    assert_eq!(classes.best_effort.reclaim_min_age_ms, 5_000);
    assert_eq!(classes.best_effort.limits.burst_secs, 30);
    assert!(!classes.sets_a_rate());
    let warm = WarmSettings::default();
    assert_eq!(warm.max_fraction, 0.25);
    assert_eq!(warm.probe_period_secs, 30);
    let snapshot = SnapshotSettings::default();
    assert_eq!(snapshot.mode, SnapshotMode::SoftDirty);
    assert_eq!(snapshot.disk_object_compression, Compression::Lz4);
    assert_eq!(snapshot.memory_object_compression, Compression::Zstd(1));
    assert_eq!(snapshot.encode_threads, 4);
    let reclaim = ReclaimSettings::default();
    assert_eq!(reclaim.steps, ["sync"]);
    assert_eq!(
        (reclaim.step_budget_ms, reclaim.trim_budget_ms),
        (500, 1_000)
    );
    let cow = LocalCowSettings::default();
    assert_eq!(
        (
            cow.allocate_ahead_kib,
            cow.settle_wait_ms,
            cow.fold_fanin,
            cow.hold_most
        ),
        (32, 150, 4, 16)
    );
    let publication = PublicationSettings::default();
    assert_eq!(
        (publication.concurrent_jobs, publication.retry_after_secs),
        (4, 15)
    );
    for f in [
        (|c: &mut Check| ClassesSettings::default().check(6_528, c)) as fn(&mut Check),
        |c| WarmSettings::default().check(c),
        |c| SnapshotSettings::default().check(c),
        |c| ReclaimSettings::default().check(c),
        |c| LocalCowSettings::default().check(c),
        |c| PublicationSettings::default().check(c),
        |c| HydrationSettings::default().check(c),
    ] {
        assert!(keys(f).is_empty());
    }
}

#[test]
fn retention_and_the_orphan_guard_are_at_least_the_sweep() {
    let base = LifecycleSettings {
        create_operation_lifetime_secs: 1,
        publication_deadline_secs: 1,
        sweep_interval_secs: 100,
        terminal_retention_secs: 100,
        orphan_age_guard_secs: 100,
        ..LifecycleSettings::default()
    };
    assert!(keys(|c| base.check(c)).is_empty());
    let short = LifecycleSettings {
        terminal_retention_secs: 99,
        orphan_age_guard_secs: 99,
        ..base
    };
    assert_eq!(
        keys(|c| short.check(c)),
        [
            "lifecycle.terminal_retention_secs",
            "lifecycle.orphan_age_guard_secs"
        ]
    );
}

#[test]
fn an_ended_operation_is_kept_for_as_long_as_it_is_asked_for() {
    let of = |retention, create, publication| LifecycleSettings {
        terminal_retention_secs: retention,
        create_operation_lifetime_secs: create,
        publication_deadline_secs: publication,
        ..LifecycleSettings::default()
    };
    assert!(keys(|c| of(60, 60, 60).check(c)).is_empty());
    for short in [of(59, 60, 1), of(59, 1, 60)] {
        assert_eq!(
            keys(|c| short.check(c)),
            ["lifecycle.terminal_retention_secs"]
        );
    }
}

#[test]
fn every_lifecycle_bound_is_checked_at_its_edges() {
    type Set = fn(&mut LifecycleSettings, u64);
    let cases: [(&str, Set, u64, u64, u64); 6] = [
        (
            "lifecycle.sweep_interval_secs",
            |l, v| l.sweep_interval_secs = v,
            1,
            600,
            3_601,
        ),
        (
            "lifecycle.agent_probe_period_secs",
            |l, v| l.agent_probe_period_secs = v,
            1,
            86_400,
            86_401,
        ),
        (
            "lifecycle.max_create_budget_secs",
            |l, v| l.max_create_budget_secs = v,
            1,
            86_400,
            86_401,
        ),
        (
            "lifecycle.create_operation_lifetime_secs",
            |l, v| l.create_operation_lifetime_secs = v,
            1,
            86_400,
            86_401,
        ),
        (
            "lifecycle.publication_deadline_secs",
            |l, v| l.publication_deadline_secs = v,
            1,
            86_400,
            86_401,
        ),
        (
            "lifecycle.kept_copy_max_age_secs",
            |l, v| l.kept_copy_max_age_secs = v,
            1,
            u64::MAX,
            0,
        ),
    ];
    for (key, set, low, high, bad) in cases {
        for good in [low, high] {
            let mut l = LifecycleSettings::default();
            set(&mut l, good);
            assert!(keys(|c| l.check(c)).is_empty(), "{key} {good}");
        }
        let mut l = LifecycleSettings::default();
        set(&mut l, bad);
        assert!(
            keys(|c| l.check(c)).contains(&key.to_string()),
            "{key} {bad}"
        );
        if key != "lifecycle.kept_copy_max_age_secs" {
            let mut zero = LifecycleSettings::default();
            set(&mut zero, 0);
            assert!(
                keys(|c| zero.check(c)).contains(&key.to_string()),
                "{key} 0"
            );
        }
    }
    // The sweep is at most an hour; with a longer sweep the guards follow it.
    let long = LifecycleSettings {
        sweep_interval_secs: 3_601,
        terminal_retention_secs: 3_601,
        orphan_age_guard_secs: 3_601,
        ..LifecycleSettings::default()
    };
    assert_eq!(keys(|c| long.check(c)), ["lifecycle.sweep_interval_secs"]);
    let zero_ttl = LifecycleSettings {
        expire_ttl: TextDuration::from_secs(0),
        idle_pause_ttl: TextDuration::from_secs(0),
        ..LifecycleSettings::default()
    };
    assert_eq!(
        keys(|c| zero_ttl.check(c)),
        ["lifecycle.expire_ttl", "lifecycle.idle_pause_ttl"]
    );
}

#[test]
fn class_limits_take_rates_of_at_least_one_and_a_bounded_burst() {
    let mut classes = ClassesSettings::default();
    classes.best_effort.limits.disk_iops = Some(1);
    classes.best_effort.limits.burst_secs = 3_600;
    assert!(keys(|c| classes.check(6_528, c)).is_empty());
    assert!(classes.sets_a_rate());
    classes.latency_sensitive.limits.egress_mbit_per_sec = Some(0);
    classes.best_effort.limits.burst_secs = 3_601;
    assert_eq!(
        keys(|c| classes.check(6_528, c)),
        [
            "classes.latency_sensitive.limits.egress_mbit_per_sec",
            "classes.best_effort.limits.burst_secs"
        ]
    );
    classes.latency_sensitive.limits.burst_secs = 0;
    assert!(
        keys(|c| classes.check(6_528, c))
            .contains(&"classes.latency_sensitive.limits.burst_secs".into())
    );
}

#[test]
fn the_warm_fraction_is_in_zero_to_one() {
    for (fraction, ok) in [
        (0.0, false),
        (0.000_1, true),
        (1.0, true),
        (1.000_1, false),
        (f64::NAN, false),
    ] {
        let warm = WarmSettings {
            max_fraction: fraction,
            ..WarmSettings::default()
        };
        assert_eq!(keys(|c| warm.check(c)).is_empty(), ok, "{fraction}");
    }
    let warm = WarmSettings {
        probe_period_secs: 0,
        ..WarmSettings::default()
    };
    assert_eq!(keys(|c| warm.check(c)), ["warm.probe_period_secs"]);
}

#[test]
fn a_pause_s_steps_never_name_fstrim_a_compaction_or_the_stop_of_the_reclaim() {
    let mut reclaim = ReclaimSettings {
        steps: vec!["sync".into(), "drop_caches".into()],
        ..ReclaimSettings::default()
    };
    assert!(keys(|c| reclaim.check(c)).is_empty());
    for step in ["fstrim", "stop_reclaim", "compact_memory", ""] {
        reclaim.steps = vec![step.into()];
        assert_eq!(keys(|c| reclaim.check(c)), ["reclaim.steps"], "{step:?}");
    }
    reclaim.steps.clear();
    for (budget, ok) in [(0, false), (1, true), (2_000, true), (2_001, false)] {
        reclaim.trim_budget_ms = budget;
        assert_eq!(keys(|c| reclaim.check(c)).is_empty(), ok, "{budget}");
    }
}

#[test]
fn snapshot_encode_threads_are_1_to_64() {
    for (threads, ok) in [(0, false), (1, true), (64, true), (65, false)] {
        let snapshot = SnapshotSettings {
            encode_threads: threads,
            ..SnapshotSettings::default()
        };
        assert_eq!(keys(|c| snapshot.check(c)).is_empty(), ok, "{threads}");
    }
}

#[test]
fn allocate_ahead_is_a_power_of_two_from_8_to_1024_or_0() {
    for (kib, ok) in [
        (0, true),
        (8, true),
        (16, true),
        (1_024, true),
        (4, false),
        (12, false),
        (2_048, false),
    ] {
        let cow = LocalCowSettings {
            allocate_ahead_kib: kib,
            ..LocalCowSettings::default()
        };
        assert_eq!(keys(|c| cow.check(c)).is_empty(), ok, "{kib}");
    }
    for (fold_fanin, hold_most, settle_wait_ms, refused) in
        [(1, 0, 0, 3), (31, 31, 1, 2), (30, 30, 1, 0), (2, 1, 1, 0)]
    {
        let cow = LocalCowSettings {
            fold_fanin,
            hold_most,
            settle_wait_ms,
            ..LocalCowSettings::default()
        };
        assert_eq!(keys(|c| cow.check(c)).len(), refused, "{cow:?}");
    }
}

#[test]
fn hydration_dirs_are_absolute_and_publication_runs_jobs() {
    let hydration = HydrationSettings {
        dirs: vec!["/data/hydrated".into(), "relative".into()],
        max_fills: 0,
        hot_memory_cap_bytes: 1,
        hot_disk_cap_bytes: 1,
        hot_image_cap_bytes: 1,
        ..HydrationSettings::default()
    };
    assert_eq!(
        keys(|c| hydration.check(c)),
        [
            "hydration.dirs",
            "hydration.max_fills",
            "hydration.hot_memory_cap_bytes",
            "hydration.hot_disk_cap_bytes",
            "hydration.hot_image_cap_bytes"
        ]
    );
    // Each running guest's chains are filled, eight fills at once, unless the node file says.
    let default = HydrationSettings::default();
    assert!(default.automatic);
    assert_eq!((default.max_fills, default.disk_delay_secs), (8, 30));
    assert!(
        !default.verify_digest,
        "a fill checks its chunks, not the whole object"
    );
    let publication = PublicationSettings {
        concurrent_jobs: 0,
        retry_after_secs: 0,
    };
    assert_eq!(
        keys(|c| publication.check(c)),
        [
            "publication.concurrent_jobs",
            "publication.retry_after_secs"
        ]
    );
}

#[test]
fn object_compression_spells_lz4_zstd_and_none() {
    let snapshot: SnapshotSettings =
        toml::from_str("disk_object_compression = \"zstd:3\"\nmemory_object_compression = \"lz4\"")
            .unwrap();
    assert_eq!(snapshot.disk_object_compression, Compression::Zstd(3));
    assert_eq!(snapshot.memory_object_compression, Compression::Lz4);
    let none: SnapshotSettings = toml::from_str("memory_object_compression = \"none\"").unwrap();
    assert_eq!(none.memory_object_compression, Compression::None);
    for bad in ["zstd:0", "zstd:23", "zstd", "gzip"] {
        assert!(
            toml::from_str::<SnapshotSettings>(&format!("disk_object_compression = \"{bad}\""))
                .is_err(),
            "{bad}"
        );
    }
}

#[test]
fn a_guest_s_first_answer_has_five_seconds_to_ten_minutes() {
    for (secs, taken) in [(4, false), (5, true), (600, true), (601, false)] {
        let l = LifecycleSettings {
            guest_answer_timeout_secs: secs,
            ..LifecycleSettings::default()
        };
        let refused = keys(|c| l.check(c));
        assert_eq!(refused.is_empty(), taken, "{secs}: {refused:?}");
    }
}
