use super::*;

fn node_keys(node: &NodeSettings) -> Vec<String> {
    let mut check = Check::default();
    node.check(&mut check);
    check.keys()
}

fn auth_keys(auth: &AuthSettings) -> Vec<String> {
    let mut check = Check::default();
    auth.check(&mut check);
    check.keys()
}

#[test]
fn the_defaults_are_the_documented_ones_and_valid() {
    let node = NodeSettings::default();
    assert_eq!(node.node_id, "node1");
    assert!(!node.managed);
    assert_eq!(node.system_dir, PathBuf::from("/var/lib/agentrun"));
    assert_eq!(node.data_dirs(), [PathBuf::from("/var/lib/agentrun")]);
    assert_eq!(node.run_dir, PathBuf::from("/run/agentrun"));
    assert_eq!(node.placement_domain, "default");
    assert_eq!(node.max_sandboxes, 4_096);
    assert_eq!(node.max_concurrent_restores, 1_024);
    assert_eq!(node.stop_drain_secs, 10);
    assert_eq!(node.heartbeat_interval_secs, 5);
    assert_eq!(node.progress_stall_secs, 300);
    assert_eq!(node.slow_start_ms, 1_000);
    assert_eq!(node.consumer_replicas, 3);
    assert_eq!(node.landlock, Choice::Off);
    assert_eq!(node.control_request_timeout_secs, 5);
    assert_eq!(node.runtime_threads, 8);
    assert_eq!(node.placement_workers, 0);
    assert_eq!(
        node.lanes,
        LaneSettings {
            starts: 0,
            reads: 16,
            ends: 32,
            mutations: 64,
            captures: 64,
            background: 8,
            versions: 64,
        }
    );
    let p = node.placement;
    assert_eq!((p.worker_queue_capacity, p.event_capacity), (256, 1_024));
    assert_eq!(
        (p.tickets, p.tickets_per_scheduler, p.tickets_per_tenant),
        (256, 128, 64)
    );
    assert_eq!((p.live_offers, p.scheduling_classes), (256, 256));
    assert!(node_keys(&node).is_empty());
    assert_eq!(AdmissionSettings::default().max_network_slots, 4_096);
    let auth = AuthSettings::default();
    assert_eq!(auth.ticket_ttl_secs, 300);
    assert_eq!(auth.ticket_clock_skew_secs, 30);
    assert!(auth_keys(&auth).is_empty());
}

#[test]
fn cpu_sized_counts_follow_the_cpus_from_32_to_256() {
    let node = NodeSettings::default();
    assert_eq!(node.starts_lane(4), 32);
    assert_eq!(node.starts_lane(32), 32);
    assert_eq!(node.starts_lane(240), 240);
    assert_eq!(node.starts_lane(512), 256);
    assert_eq!(node.placement_workers(240), 240);
    let set = NodeSettings {
        lanes: LaneSettings {
            starts: 12,
            ..LaneSettings::default()
        },
        placement_workers: 7,
        ..NodeSettings::default()
    };
    assert_eq!(set.starts_lane(240), 12);
    assert_eq!(set.placement_workers(240), 7);
}

#[test]
fn every_node_bound_is_checked_at_its_edges() {
    type Set = fn(&mut NodeSettings, bool);
    let cases: Vec<(&str, Set)> = vec![
        ("node.max_sandboxes", |n, bad| {
            n.max_sandboxes = if bad { 0 } else { 1 }
        }),
        ("node.max_sandboxes", |n, bad| {
            n.max_sandboxes = if bad { (1 << 20) + 1 } else { 1 << 20 }
        }),
        ("node.max_concurrent_restores", |n, bad| {
            n.max_concurrent_restores = u64::from(!bad)
        }),
        ("node.stop_drain_secs", |n, bad| {
            n.stop_drain_secs = if bad { 0 } else { 1 }
        }),
        ("node.stop_drain_secs", |n, bad| {
            n.stop_drain_secs = if bad { 301 } else { 300 }
        }),
        ("node.progress_stall_secs", |n, bad| {
            n.progress_stall_secs = if bad { 59 } else { 60 }
        }),
        ("node.progress_stall_secs", |n, bad| {
            n.progress_stall_secs = if bad { 3_601 } else { 3_600 }
        }),
        ("node.slow_start_ms", |n, bad| {
            n.slow_start_ms = if bad { 9 } else { 10 }
        }),
        ("node.heartbeat_interval_secs", |n, bad| {
            n.heartbeat_interval_secs = if bad { 0 } else { 1 }
        }),
        ("node.heartbeat_interval_secs", |n, bad| {
            n.heartbeat_interval_secs = if bad { 301 } else { 300 }
        }),
        ("node.consumer_replicas", |n, bad| {
            n.consumer_replicas = if bad { 0 } else { 1 }
        }),
        ("node.consumer_replicas", |n, bad| {
            n.consumer_replicas = if bad { 65 } else { 64 }
        }),
        ("node.control_request_timeout_secs", |n, bad| {
            n.control_request_timeout_secs = if bad { 0 } else { 1 }
        }),
        ("node.control_request_timeout_secs", |n, bad| {
            n.control_request_timeout_secs = if bad { 61 } else { 60 }
        }),
        ("node.runtime_threads", |n, bad| {
            n.runtime_threads = u32::from(!bad)
        }),
        ("node.lanes.reads", |n, bad| n.lanes.reads = u32::from(!bad)),
        ("node.lanes.ends", |n, bad| n.lanes.ends = u32::from(!bad)),
        ("node.lanes.captures", |n, bad| {
            n.lanes.captures = u32::from(!bad)
        }),
        ("node.lanes.mutations", |n, bad| {
            n.lanes.mutations = u32::from(!bad)
        }),
        ("node.lanes.background", |n, bad| {
            n.lanes.background = u32::from(!bad)
        }),
        ("node.lanes.versions", |n, bad| {
            n.lanes.versions = u32::from(!bad)
        }),
        ("node.placement.worker_queue_capacity", |n, bad| {
            n.placement_workers = 100;
            n.placement.worker_queue_capacity = if bad { 99 } else { 100 };
        }),
        ("node.placement.worker_queue_capacity", |n, bad| {
            n.placement.worker_queue_capacity = if bad { 255 } else { 256 };
        }),
        ("node.placement.live_offers", |n, bad| {
            n.placement.live_offers = u64::from(!bad)
        }),
        ("node.placement.tickets", |n, bad| {
            n.placement.tickets = if bad { 127 } else { 128 }
        }),
        ("node.node_id", |n, bad| {
            n.node_id = if bad {
                "Node_1".into()
            } else {
                "node-1".into()
            }
        }),
        ("node.placement_domain", |n, bad| {
            n.placement_domain = if bad { " ".into() } else { "eu".into() }
        }),
        ("node.instance_uid", |n, bad| {
            n.instance_uid = Some(if bad {
                "not-a-uuid".into()
            } else {
                "0192f3a0000070008000000000000001".into()
            })
        }),
        ("node.fact_advertise", |n, bad| {
            n.fact_advertise = Some(if bad {
                "node-a".into()
            } else {
                "node-a:2675".into()
            })
        }),
    ];
    for (key, set) in cases {
        let mut good = NodeSettings::default();
        set(&mut good, false);
        assert!(node_keys(&good).is_empty(), "{key}: {:?}", node_keys(&good));
        let mut bad = NodeSettings::default();
        set(&mut bad, true);
        assert_eq!(node_keys(&bad), [key], "{key}");
    }
}

#[test]
fn ticket_ttl_and_tenants_are_checked() {
    let mut auth = AuthSettings {
        ticket_ttl_secs: TICKET_TTL_MAX_SECS,
        ..AuthSettings::default()
    };
    assert!(auth_keys(&auth).is_empty());
    auth.ticket_ttl_secs = TICKET_TTL_MAX_SECS + 1;
    assert_eq!(auth_keys(&auth), ["auth.ticket_ttl_secs"]);
    auth.ticket_ttl_secs = 0;
    assert_eq!(auth_keys(&auth), ["auth.ticket_ttl_secs"]);

    let tenant = |name: &str, file: bool, env: bool| TenantEntry {
        name: name.into(),
        token_file: file.then(|| PathBuf::from("/etc/agentrun/t.token")),
        token_env: env.then(|| "T_TOKEN".into()),
    };
    let ok = AuthSettings {
        tenants: vec![
            tenant("acme0001", true, false),
            tenant("acme0002", false, true),
        ],
        ..AuthSettings::default()
    };
    assert!(auth_keys(&ok).is_empty());
    for bad in [
        tenant("acme001", true, false),
        tenant("ACME0001", true, false),
        tenant("acme-001", true, false),
        tenant("acme00001", true, false),
    ] {
        let auth = AuthSettings {
            tenants: vec![bad],
            ..AuthSettings::default()
        };
        assert_eq!(auth_keys(&auth), ["auth.tenants.name"]);
    }
    for sources in [(false, false), (true, true)] {
        let auth = AuthSettings {
            tenants: vec![tenant("acme0001", sources.0, sources.1)],
            ..AuthSettings::default()
        };
        assert_eq!(auth_keys(&auth), ["auth.tenants"]);
    }
    let twice = AuthSettings {
        tenants: vec![
            tenant("acme0001", true, false),
            tenant("acme0001", true, false),
        ],
        ..AuthSettings::default()
    };
    assert_eq!(auth_keys(&twice), ["auth.tenants"]);
}

#[test]
fn ticket_keys_and_token_files_are_checked() {
    let key = |kid: &str, path: &str| TicketKey {
        kid: kid.into(),
        public_key_file: path.into(),
    };
    let auth = AuthSettings {
        ticket_keys: vec![key("a", "/k/a"), key("a", "/k/b"), key("", "k/c")],
        admin_token_file: Some("admin.token".into()),
        ..AuthSettings::default()
    };
    assert_eq!(
        auth_keys(&auth),
        [
            "auth.ticket_keys",
            "auth.ticket_keys.kid",
            "auth.ticket_keys.public_key_file",
            "auth.admin_token_file"
        ]
    );
}

#[test]
fn host_port_text_needs_a_host_and_a_port() {
    for good in ["node-a:1", "10.0.0.1:65535", "[::1]:443"] {
        let mut check = Check::default();
        check_host_port(&mut check, "k", good);
        assert!(check.keys().is_empty(), "{good}");
    }
    for bad in ["node-a", ":443", "node-a:0", "node-a:65536", "node-a:x"] {
        let mut check = Check::default();
        check_host_port(&mut check, "k", bad);
        assert_eq!(check.keys(), ["k"], "{bad}");
    }
}
