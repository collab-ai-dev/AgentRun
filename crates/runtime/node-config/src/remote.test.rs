use super::*;

fn keys(f: impl FnOnce(&mut Check)) -> Vec<String> {
    let mut check = Check::default();
    f(&mut check);
    check.keys()
}

#[test]
fn the_defaults_are_the_documented_ones_and_valid() {
    let r = RemoteSettings::default();
    assert_eq!((r.startup_floor, r.publish_floor), (0, 0));
    assert_eq!((r.memory_fill_floor, r.disk_fill_floor), (0, 0));
    assert!(r.startup_floor_follows);
    assert_eq!(
        (
            r.floor_window_ms,
            r.floor_hold_ms,
            r.floor_raise_percent,
            r.floor_queue_percent,
            r.floor_cut_percent
        ),
        (5_000, 2_000, 125, 300, 50)
    );
    assert_eq!((r.demand_ceiling, r.background_budget), (1_024, 128));
    assert_eq!((r.window_budget_mib, r.decoded_cache_mib), (512, 128));
    assert_eq!(r.chain_index_mib, 1_024);
    assert_eq!(
        (
            r.device_ring_threads,
            r.device_io_threads,
            r.device_read_threads,
            r.memory_read_ahead_kib,
            r.image_read_ahead_kib
        ),
        (64, 64, 64, 128, 4096)
    );
    assert!(keys(|c| r.check(c)).is_empty());

    let b = RemoteBlockSettings::default();
    assert_eq!(
        b.realizations,
        [Realization::Served, Realization::Assembled]
    );
    assert_eq!(b.playback, Switch::On);
    assert_eq!(b.playback_budget_mib, 0);
    assert!(!b.serve_overlay_startup_builds && !b.serve_held_images);
    assert_eq!(b.lower_dax, Choice::Auto);
    assert_eq!((b.max_pending_cuts, b.max_pending_cut_bytes), (4, 8 << 30));
    assert_eq!(b.lower_device.max_devices, 256);
    assert_eq!(
        (
            b.device.queues,
            b.device.queue_depth,
            b.device.max_io_bytes,
            b.device.worker_stall_secs
        ),
        (4, 64, 256 * 1_024, 120)
    );
    assert_eq!(b.device.worker_recovery, Choice::Auto);
    let p = b.range_provider.clone();
    assert!(p.enabled);
    assert_eq!(p.bind_addr.to_string(), "0.0.0.0:0");
    assert_eq!((p.concurrency_limit, p.max_read_bytes), (8, 4 << 20));
    assert_eq!(
        (p.limits.max_requests, p.limits.background_percent),
        (32, 50)
    );
    assert!(keys(|c| b.check(c)).is_empty());

    let m = RemoteMemorySettings::default();
    assert_eq!(m.device_queues, 4);
    assert_eq!(m.playback, Playback::RecordedOrNewest);
    assert_eq!(m.playback_install, None);
    assert_eq!((m.playback_budget_mib, m.prefetch_pages), (0, 0));
    assert!(m.pager_recovery);
    assert_eq!(m.userfaultfd, Choice::Off);
    assert!(keys(|c| m.check(c)).is_empty());

    let read = RemoteReadSettings::default();
    assert!(read.hedge.enabled);
    assert_eq!(read.hedge.quantile, 0.95);
    assert!(!read.background_peer_first);
    assert_eq!(read.stream.max_window_bytes, 4 << 20);
    assert!(read.stream.readahead);
    assert_eq!(read.stream.readahead_percent, 0);
    assert_eq!(
        (read.body_stall_percent, read.guest_read_deadline_secs),
        (50, 30)
    );
    assert!(keys(|c| read.check(c)).is_empty());
}

#[test]
fn a_read_ahead_is_at_most_16384_kib() {
    for (kib, refused) in [(0, 0), (16_384, 0), (16_385, 2)] {
        let r = RemoteSettings {
            memory_read_ahead_kib: kib,
            image_read_ahead_kib: kib,
            ..RemoteSettings::default()
        };
        assert_eq!(keys(|c| r.check(c)).len(), refused, "{kib}");
    }
    let r = RemoteSettings {
        demand_ceiling: 0,
        floor_cut_percent: 101,
        floor_raise_percent: 99,
        floor_queue_percent: 99,
        ..RemoteSettings::default()
    };
    assert_eq!(keys(|c| r.check(c)).len(), 4);
    assert!(
        keys(|c| r.check(c))
            .iter()
            .any(|key| key == "remote.floor_queue_percent")
    );
}

#[test]
fn realizations_are_never_empty_nor_repeated() {
    let mut b = RemoteBlockSettings {
        realizations: Vec::new(),
        ..RemoteBlockSettings::default()
    };
    assert_eq!(keys(|c| b.check(c)), ["remote_block.realizations"]);
    b.realizations = vec![Realization::Served, Realization::Served];
    assert_eq!(keys(|c| b.check(c)), ["remote_block.realizations"]);
    b.realizations = vec![Realization::Assembled];
    assert!(keys(|c| b.check(c)).is_empty());
}

#[test]
fn a_backings_stall_bound_is_60_to_3600_seconds() {
    for (secs, ok) in [(59, false), (60, true), (3_600, true), (3_601, false)] {
        let mut b = RemoteBlockSettings::default();
        b.device.worker_stall_secs = secs;
        assert_eq!(keys(|c| b.check(c)).is_empty(), ok, "{secs}");
    }
    let mut b = RemoteBlockSettings::default();
    b.range_provider.limits.background_percent = 101;
    b.sparse_cache_dir = Some("relative".into());
    assert_eq!(
        keys(|c| b.check(c)),
        [
            "remote_block.sparse_cache_dir",
            "remote_block.range_provider.limits.background_percent"
        ]
    );
}

#[test]
fn a_stream_window_is_a_chunk_multiple_from_256_kib_to_4_mib() {
    for (bytes, ok) in [
        (CHUNK_BYTES, true),
        (4 * CHUNK_BYTES, true),
        (16 * CHUNK_BYTES, true),
        (CHUNK_BYTES - 1, false),
        (CHUNK_BYTES + 1, false),
        (17 * CHUNK_BYTES, false),
    ] {
        let mut read = RemoteReadSettings::default();
        read.stream.max_window_bytes = bytes;
        assert_eq!(keys(|c| read.check(c)).is_empty(), ok, "{bytes}");
    }
}

#[test]
fn a_guests_read_deadline_of_zero_is_refused() {
    let read = RemoteReadSettings {
        guest_read_deadline_secs: 0,
        ..RemoteReadSettings::default()
    };
    assert_eq!(
        keys(|c| read.check(c)),
        ["remote_read.guest_read_deadline_secs"]
    );
    let mut hedge = RemoteReadSettings::default();
    hedge.hedge.quantile = 1.0;
    hedge.body_stall_percent = 0;
    hedge.stream.readahead_percent = 101;
    assert_eq!(keys(|c| hedge.check(c)).len(), 3);
    for (quantile, is_refused) in [(0.3, true), (0.5, false), (0.996, false), (f64::NAN, true)] {
        let mut hedge = RemoteReadSettings::default();
        hedge.hedge.quantile = quantile;
        assert_eq!(
            !keys(|c| hedge.check(c)).is_empty(),
            is_refused,
            "{quantile}"
        );
    }
}

#[test]
fn playback_values_parse() {
    #[derive(serde::Deserialize)]
    struct Row {
        playback: Playback,
    }
    for (text, value) in [
        ("off", Playback::Off),
        ("newest_generation", Playback::NewestGeneration),
        ("recorded", Playback::Recorded),
        ("recorded_or_newest", Playback::RecordedOrNewest),
    ] {
        let row: Row = toml::from_str(&format!("playback = \"{text}\"")).unwrap();
        assert_eq!(row.playback, value);
    }
    assert!(toml::from_str::<Row>("playback = \"all\"").is_err());
}

#[test]
fn the_remote_process_s_threads_peer_limits_and_identity_have_their_defaults_and_bounds() {
    let r = RemoteSettings::default();
    assert_eq!((r.serving_threads, r.background_threads), (16, 2));
    for threads in [0, REMOTE_THREADS_MAX + 1] {
        let mut v = r.clone();
        v.serving_threads = threads;
        assert_eq!(keys(|c| v.check(c)), vec!["remote.serving_threads"]);
        let mut v = r.clone();
        v.background_threads = threads;
        assert_eq!(keys(|c| v.check(c)), vec!["remote.background_threads"]);
    }

    let b = RemoteBlockSettings::default();
    assert_eq!(b.range_identity_path, None);
    let limits = b.range_provider.limits;
    assert_eq!(
        (limits.max_buffered_bytes, limits.max_consumers),
        (256 << 20, 4_096)
    );
    assert!(b.range_provider.allowed_endpoints.is_empty());

    let mut v = b.clone();
    v.range_provider.limits.max_buffered_bytes = v.range_provider.max_read_bytes - 1;
    assert_eq!(
        keys(|c| v.check(c)),
        vec!["remote_block.range_provider.limits.max_buffered_bytes"]
    );
    let mut v = b.clone();
    v.range_provider.limits.max_consumers = 0;
    assert_eq!(
        keys(|c| v.check(c)),
        vec!["remote_block.range_provider.limits.max_consumers"]
    );
    let mut v = b.clone();
    v.range_identity_path = Some("range.key".into());
    assert_eq!(
        keys(|c| v.check(c)),
        vec!["remote_block.range_identity_path"]
    );
    v.range_identity_path = Some("/etc/agentrun/range.key".into());
    assert!(keys(|c| v.check(c)).is_empty());

    let id = "ab".repeat(32);
    let mut v = b.clone();
    v.range_provider.allowed_endpoints = vec![id.clone()];
    assert!(keys(|c| v.check(c)).is_empty());
    for bad in [
        vec![id.to_uppercase()],
        vec![id[..62].to_owned()],
        vec![id.clone(), id.clone()],
    ] {
        let mut v = b.clone();
        v.range_provider.allowed_endpoints = bad;
        assert_eq!(
            keys(|c| v.check(c)),
            vec!["remote_block.range_provider.allowed_endpoints"]
        );
    }
}

#[test]
fn a_device_s_shape_is_one_the_driver_takes() {
    type Shape = (u32, u32, u64);
    let refused = |(queues, queue_depth, max_io_bytes): Shape| {
        let block = RemoteBlockSettings {
            device: crate::BlockDeviceSettings {
                queues,
                queue_depth,
                max_io_bytes,
                ..Default::default()
            },
            ..RemoteBlockSettings::default()
        };
        keys(|c| block.check(c))
    };
    assert!(refused((1, 1, 4_096)).is_empty());
    assert!(refused((4_096, 4_096, 1 << 30)).is_empty());
    for (shape, key) in [
        ((0, 64, 4_096), "queues"),
        ((4_097, 64, 4_096), "queues"),
        ((4, 0, 4_096), "queue_depth"),
        ((4, 4_097, 4_096), "queue_depth"),
        ((4, 64, 2_048), "max_io_bytes"),
        ((4, 64, 12_288), "max_io_bytes"),
        ((4, 64, 1 << 31), "max_io_bytes"),
    ] {
        assert_eq!(refused(shape), [format!("remote_block.device.{key}")]);
    }
    for queues in [0, 4_097] {
        let memory = RemoteMemorySettings {
            device_queues: queues,
            ..RemoteMemorySettings::default()
        };
        assert_eq!(
            keys(|c| memory.check(c)),
            ["remote_memory.device_queues"],
            "{queues}"
        );
    }
}

#[test]
fn a_startup_build_over_a_served_disk_is_refused_while_it_is_not_built() {
    let block = |text| toml::from_str::<RemoteBlockSettings>(text).unwrap();
    let builds = block("serve_overlay_startup_builds = true");
    assert_eq!(
        keys(|c| builds.check(c)),
        ["remote_block.serve_overlay_startup_builds"]
    );
    let boots = block("serve_held_images = true");
    assert!(boots.serve_held_images && keys(|c| boots.check(c)).is_empty());
}

#[test]
fn the_device_plane_s_control_workers_and_mark_directory_have_their_defaults() {
    assert_eq!(RemoteSettings::default().device_control_workers, 0);
    let pool = crate::PoolSettings::default();
    assert_eq!(
        pool.ublk.mark_directory,
        std::path::PathBuf::from("/run/agentrun-ublk-marks")
    );
    let mut relative = pool.clone();
    relative.ublk.mark_directory = "marks".into();
    assert_eq!(
        keys(|c| relative.check(c)),
        vec!["pool.ublk.mark_directory"]
    );
}

#[test]
fn the_metrics_listener_is_an_ip_address_and_port() {
    let r: RemoteSettings = toml::from_str("metrics_listen = \"[::1]:9100\"").unwrap();
    assert_eq!(r.metrics_listen.to_string(), "[::1]:9100");
    assert!(toml::from_str::<RemoteSettings>("metrics_listen = \"localhost:9100\"").is_err());
}

#[test]
fn a_metrics_listener_that_other_hosts_reach_has_a_token_or_is_said_to_be_open() {
    let refused = |text: &str| {
        let r: RemoteSettings = toml::from_str(text).unwrap();
        let n: crate::NetworkSettings = toml::from_str(text).unwrap();
        let (remote, network) = (keys(|c| r.check(c)), keys(|c| n.check(c)));
        let sections = [("remote", &remote), ("network", &network)];
        for (section, keys) in sections {
            let key = format!("{section}.metrics_token_file");
            assert!(keys.iter().all(|k| *k == key), "{text}: {keys:?}");
        }
        assert_eq!(remote.len(), network.len(), "{text}");
        remote.len()
    };
    let exposed = "metrics_listen = \"10.0.0.7:9100\"\n";
    let token = "metrics_token_file = \"/etc/agentrun/scraper.token\"\n";
    let open = "metrics_open = true\n";
    for held in ["", token, open] {
        assert_eq!(refused(held), 0, "{held}");
    }
    assert_eq!(refused(exposed), 1);
    assert_eq!(refused(&format!("{exposed}{token}")), 0);
    assert_eq!(refused(&format!("{exposed}{open}")), 0);
    assert_eq!(refused(&format!("{exposed}{token}{open}")), 1);
    assert_eq!(refused("metrics_token_file = \"scraper.token\""), 1);
}

#[test]
fn the_floors_of_the_background_classes_fit_its_budget() {
    let floors = |budget: u32, floors: [u32; 4]| RemoteSettings {
        background_budget: budget,
        startup_floor: floors[0],
        memory_fill_floor: floors[1],
        disk_fill_floor: floors[2],
        publish_floor: floors[3],
        ..RemoteSettings::default()
    };
    let refused = |settings: RemoteSettings| keys(|check| settings.check(check));
    for (settings, memory) in [
        (floors(128, [0; 4]), 64),
        (floors(24, [0; 4]), 14),
        (floors(128, [32, 0, 4, 1]), 64),
        (floors(64, [16, 40, 4, 4]), 40),
    ] {
        assert_eq!(settings.memory_fill_floor_used(), memory);
        assert!(refused(settings).is_empty(), "{memory}");
    }
    for settings in [floors(10, [0; 4]), floors(64, [16, 41, 4, 4])] {
        assert_eq!(refused(settings), ["remote.background_budget"]);
    }
}
