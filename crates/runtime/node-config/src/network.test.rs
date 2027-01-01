use super::*;

fn keys(f: impl FnOnce(&mut Check)) -> Vec<String> {
    let mut check = Check::default();
    f(&mut check);
    check.keys()
}

fn native() -> NativeSettings {
    NativeSettings {
        enabled: true,
        net_uid: Some(990),
        control_uid: Some(0),
        marks: Some("0x10000-0x1ffff".into()),
        claim_directory: Some("/run/agentrun-host".into()),
        ..NativeSettings::default()
    }
}

#[test]
fn the_defaults_are_the_documented_ones_and_valid() {
    let n = NetworkSettings::default();
    assert!(!n.native.enabled);
    assert_eq!(n.native.guest_profile, GuestProfile::DualStack);
    assert_eq!(n.native.ipv4_cidr, "10.240.0.0/16");
    assert_eq!(n.native.ipv6_cidr, "fd42:7362:6e61::/48");
    assert_eq!(n.native.guest_ipv4_cidr, "169.254.0.20/30");
    assert_eq!(n.native.guest_ipv6_cidr, "fd42:7362:6e62:ffff::/126");
    assert_eq!(n.native.dns_resolver.to_string(), "1.1.1.1:53");
    assert_eq!(n.native.mtu, 1_500);
    assert_eq!(
        (n.native.hub.flows_per_second, n.native.hub.flow_burst),
        (500, 2_000)
    );
    let w = &n.native.workers;
    assert_eq!(w.binary, None);
    assert_eq!(
        (
            w.max_executions,
            w.max_processes,
            w.max_flows,
            w.max_flows_per_sandbox,
            w.memory_max_mib
        ),
        (50, 256, 12_800, 1_024, 2_560)
    );
    assert_eq!(n.serving_threads, 16);
    assert_eq!(n.metrics_listen.to_string(), "127.0.0.1:2676");
    let i = &n.ingress;
    assert_eq!(i.listen.to_string(), "127.0.0.1:8443");
    assert_eq!(i.transport, Transport::LoopbackCleartext);
    assert_eq!(
        (i.max_node_connections, i.max_sandbox_connections),
        (65_536, 959)
    );
    assert_eq!(
        (i.handshake_timeout_ms, i.response_header_timeout_ms),
        (5_000, 30_000)
    );
    assert_eq!(i.stream_idle_timeout_secs, 610);
    assert_eq!(i.port_stream_idle_max_secs, 86_400);
    assert_eq!(i.agent_silence_secs, 45);
    assert_eq!(
        i.forwarded_metadata_key_file,
        PathBuf::from("/etc/agentrun/ingress-forwarding.key")
    );
    assert_eq!(i.forwarded_metadata_max_age_secs, 30);
    assert_eq!(
        (
            n.audit.file.as_ref(),
            n.audit.rotate_mib,
            n.audit.queue_records,
            n.audit.keep_mib,
            n.audit.keep_days
        ),
        (None, 64, 8_192, 4_096, 7)
    );
    assert!(keys(|c| n.check(c)).is_empty());
    let p = PoolSettings::default();
    assert_eq!(p.refill_concurrency, 16);
    assert_eq!(p.ublk.high_watermark, 4_096);
    assert_eq!(
        (
            p.ublk.disk.low_watermark,
            p.ublk.disk.started_high_watermark,
            p.ublk.disk.started_idle_secs
        ),
        (128, 1_024, 600)
    );
    assert_eq!(p.ublk.memory.low_watermark, 128);
    assert_eq!(
        (
            p.slot.low_watermark,
            p.slot.high_watermark,
            p.slot.refill_workers,
            p.slot.inline_builds
        ),
        (1_024, 2_048, 8, 8)
    );
    assert_eq!(
        (
            p.process.low_watermark,
            p.process.high_watermark,
            p.process.ready_leaves,
            p.process.resizable_percent
        ),
        (1_024, 2_048, 1_024, 10)
    );
    assert!(keys(|c| p.check(c)).is_empty());
}

#[test]
fn native_networking_needs_its_accounts_marks_and_claims() {
    assert!(keys(|c| native().check(c)).is_empty());
    let bare = NativeSettings {
        enabled: true,
        ..NativeSettings::default()
    };
    assert_eq!(
        keys(|c| bare.check(c)),
        [
            "network.native.net_uid",
            "network.native.control_uid",
            "network.native.marks",
            "network.native.claim_directory"
        ]
    );
    let same = NativeSettings {
        control_uid: Some(990),
        ..native()
    };
    assert_eq!(keys(|c| same.check(c)), ["network.native.net_uid"]);
    let root = NativeSettings {
        net_uid: Some(0),
        control_uid: Some(990),
        ..native()
    };
    assert_eq!(keys(|c| root.check(c)), ["network.native.net_uid"]);
}

#[test]
fn nat64_prefixes_have_a_translators_length_and_overlap_nothing() {
    let refused = |nat64: &[&str]| {
        let settings = NetworkSettings {
            nat64: nat64.iter().map(|text| text.parse().unwrap()).collect(),
            native: native(),
            ..NetworkSettings::default()
        };
        keys(|c| settings.check(c))
    };
    assert!(refused(&["2001:db8:64::/96", "2001:db8:1::/48"]).is_empty());
    assert!(refused(&["64:ff9b::/96"]).is_empty());
    for wrong in [
        &["10.0.0.0/8"][..],
        &["2001:db8::/72"],
        &["2001:db8::/32", "2001:db8:64::/96"],
        &["64:ff9b::/64"],
    ] {
        assert_eq!(refused(wrong), ["network.nat64"], "{wrong:?}");
    }
    let parsed: Result<NetworkSettings, _> = toml::from_str("nat64 = [\"2001:db8::/129\"]");
    assert!(parsed.is_err());
}

#[test]
fn pools_and_links_are_cidrs_of_their_family_and_size() {
    type Set = fn(&mut NativeSettings);
    let cases: [(&str, Set); 6] = [
        ("network.native.ipv4_cidr", |n| {
            n.ipv4_cidr = "fd00::/48".into()
        }),
        ("network.native.ipv6_cidr", |n| {
            n.ipv6_cidr = "10.0.0.0/8".into()
        }),
        ("network.native.ipv4_cidr", |n| {
            n.ipv4_cidr = "10.0.0.0/33".into()
        }),
        ("network.native.guest_ipv4_cidr", |n| {
            n.guest_ipv4_cidr = "169.254.0.20/29".into()
        }),
        ("network.native.guest_ipv6_cidr", |n| {
            n.guest_ipv6_cidr = "fd42::/64".into()
        }),
        // No route of the kind is built: a list that would do nothing stops the start.
        ("network.native.trusted_direct", |n| {
            n.trusted_direct = vec!["10.1.0.0/16".into()]
        }),
    ];
    for (key, set) in cases {
        let mut n = native();
        set(&mut n);
        assert_eq!(keys(|c| n.check(c)), [key], "{key}");
    }
}

#[test]
fn mtu_and_marks_are_bounded() {
    for (mtu, ok) in [(1_279, false), (1_280, true), (9_216, true), (9_217, false)] {
        let n = NativeSettings { mtu, ..native() };
        assert_eq!(keys(|c| n.check(c)).is_empty(), ok, "{mtu}");
    }
    for (marks, ok) in [
        ("100-200", true),
        ("0x100-0x100", true),
        ("200-100", false),
        ("100", false),
        ("x-200", false),
    ] {
        let n = NativeSettings {
            marks: Some(marks.into()),
            ..native()
        };
        assert_eq!(keys(|c| n.check(c)).is_empty(), ok, "{marks}");
    }
}

#[test]
fn transit_capacity_counts_generations_of_the_carried_families() {
    let n = native();
    // A /16 holds 32,768 IPv4 /31s; a /48 holds far more IPv6 /126s.
    assert_eq!(n.transit_capacity(), Some(32_768));
    let v6 = NativeSettings {
        guest_profile: GuestProfile::Ipv6Only,
        ipv6_cidr: "fd00::/112".into(),
        ..native()
    };
    assert_eq!(v6.transit_capacity(), Some(1 << 14));
    let v4 = NativeSettings {
        guest_profile: GuestProfile::Ipv4Only,
        ipv4_cidr: "10.0.0.0/31".into(),
        ..native()
    };
    assert_eq!(v4.transit_capacity(), Some(1));
    let none = NativeSettings {
        ipv4_cidr: "10.0.0.1/32".into(),
        ..native()
    };
    assert_eq!(none.transit_capacity(), Some(0));
    let bad = NativeSettings {
        ipv4_cidr: "nope".into(),
        ..native()
    };
    assert_eq!(bad.transit_capacity(), None);
    assert!(GuestProfile::DualStack.ipv4() && GuestProfile::DualStack.ipv6());
    assert!(!GuestProfile::Ipv4Only.ipv6() && !GuestProfile::Ipv6Only.ipv4());
}

#[test]
fn ingress_transport_suits_its_listener() {
    let public = IngressSettings {
        listen: "0.0.0.0:8443".parse().unwrap(),
        ..IngressSettings::default()
    };
    assert_eq!(keys(|c| public.check(c)), ["network.ingress.transport"]);
    let tls = IngressSettings {
        transport: Transport::Tls,
        ..public.clone()
    };
    assert_eq!(keys(|c| tls.check(c)), ["network.ingress.tls"]);
    let with_identity = IngressSettings {
        tls: Some(IngressTls {
            cert_file: "/etc/agentrun/net.crt".into(),
            key_file: "/etc/agentrun/net.key".into(),
            ca_file: "/etc/agentrun/ca.crt".into(),
        }),
        ..tls
    };
    assert!(keys(|c| with_identity.check(c)).is_empty());
    let proxy = IngressSettings {
        transport: Transport::TrustedProxy,
        ..public
    };
    assert!(keys(|c| proxy.check(c)).is_empty());
}

#[test]
fn ingress_bounds_are_checked() {
    let base = IngressSettings::default();
    let silent = IngressSettings {
        agent_silence_secs: 2 * AGENT_KEEPALIVE_SECS - 1,
        ..base.clone()
    };
    assert_eq!(
        keys(|c| silent.check(c)),
        ["network.ingress.agent_silence_secs"]
    );
    let edge = IngressSettings {
        agent_silence_secs: 2 * AGENT_KEEPALIVE_SECS,
        ..base.clone()
    };
    assert!(keys(|c| edge.check(c)).is_empty());
    let connections = IngressSettings {
        max_node_connections: 958,
        ..base.clone()
    };
    assert_eq!(
        keys(|c| connections.check(c)),
        ["network.ingress.max_node_connections"]
    );
    // A VM's device carries no more, and the node needs its own.
    let too_many = IngressSettings {
        max_sandbox_connections: 960,
        ..base.clone()
    };
    assert_eq!(
        keys(|c| too_many.check(c)),
        ["network.ingress.max_sandbox_connections"]
    );
    assert_eq!(
        (VSOCK_SESSIONS, agentrun_vmm_ir::VSOCK_CONNECTIONS),
        (959, 1_023),
        "the refusal names both"
    );
    let zeros = IngressSettings {
        handshake_timeout_ms: 0,
        response_header_timeout_ms: 0,
        stream_idle_timeout_secs: 0,
        forwarded_metadata_max_age_secs: 0,
        forwarded_metadata_key_file: "relative.key".into(),
        advertise: Some("no-port".into()),
        ..base
    };
    assert_eq!(keys(|c| zeros.check(c)).len(), 6);
}

#[test]
fn each_pools_low_watermark_is_at_most_its_high() {
    type Set = fn(&mut PoolSettings, bool);
    let cases: [(&str, Set); 8] = [
        ("pool.ublk.disk.low_watermark", |p, bad| {
            p.ublk.disk.low_watermark = p.ublk.high_watermark + u32::from(bad)
        }),
        ("pool.ublk.memory.low_watermark", |p, bad| {
            p.ublk.memory.low_watermark = p.ublk.high_watermark + u32::from(bad)
        }),
        ("pool.slot.low_watermark", |p, bad| {
            p.slot.low_watermark = p.slot.high_watermark + u32::from(bad)
        }),
        ("pool.process.low_watermark", |p, bad| {
            p.process.low_watermark = p.process.high_watermark + u32::from(bad)
        }),
        ("pool.process.resizable_percent", |p, bad| {
            p.process.resizable_percent = 100 + u32::from(bad)
        }),
        ("pool.slot.refill_workers", |p, bad| {
            p.slot.refill_workers = 64 + u32::from(bad)
        }),
        ("pool.slot.inline_builds", |p, bad| {
            p.slot.inline_builds = 64 + u32::from(bad)
        }),
        ("pool.refill_concurrency", |p, bad| {
            p.refill_concurrency = 256 + u32::from(bad)
        }),
    ];
    for (key, set) in cases {
        let mut good = PoolSettings::default();
        set(&mut good, false);
        assert!(keys(|c| good.check(c)).is_empty(), "{key}");
        let mut bad = PoolSettings::default();
        set(&mut bad, true);
        assert_eq!(keys(|c| bad.check(c)), [key], "{key}");
    }
}

#[test]
fn probe_endpoints_are_of_their_family() {
    let mut n = NetworkSettings::default();
    n.probes.ipv4_endpoint = Some("[::1]:80".parse().unwrap());
    n.probes.ipv6_endpoint = Some("127.0.0.1:80".parse().unwrap());
    assert_eq!(
        keys(|c| n.check(c)),
        [
            "network.probes.ipv4_endpoint",
            "network.probes.ipv6_endpoint"
        ]
    );
}

#[test]
fn the_spare_groups_default_to_one_for_every_group_of_restores() {
    let workers = WorkerSettings::default();
    assert_eq!(workers.spare_groups, 0);
    assert_eq!(
        workers.spares(1_024),
        21,
        "1,024 restores fill 21 groups of 50"
    );
    assert_eq!(workers.spares(50), 1);
    let fixed = WorkerSettings {
        spare_groups: 3,
        ..WorkerSettings::default()
    };
    assert_eq!(fixed.spares(1_024), 3);
}

#[test]
fn a_mark_range_is_the_aligned_block_of_admission_marks_that_holds_it() {
    let mut settings = native();
    settings.marks = None;
    assert_eq!(settings.mark_range(), None);
    for (text, range) in [
        ("0x10000-0x1ffff", (0x8001_0000, 0xffff_0000)),
        ("0x6e000-0x6efff", (0x8006_e000, 0xffff_f000)),
        // A range that is not a block takes the smallest block that holds it.
        ("100-200", (0x8000_0000, 0xffff_ff00)),
        ("7-7", (0x8000_0006, 0xffff_fffe)),
    ] {
        settings.marks = Some(text.to_owned());
        assert_eq!(settings.mark_range(), Some(range), "{text}");
    }
    // Two nodes' disjoint ranges are disjoint blocks.
    settings.marks = Some("0x10000-0x1ffff".to_owned());
    let a = settings.mark_range().unwrap();
    settings.marks = Some("0x20000-0x2ffff".to_owned());
    let b = settings.mark_range().unwrap();
    assert_ne!((a.0 ^ b.0) & (a.1 & b.1), 0);
}

#[test]
fn the_default_policy_is_an_inline_table_kept_as_written() {
    let none: NetworkSettings = toml::from_str("").unwrap();
    assert_eq!(none.default_policy, None);
    let written: NetworkSettings = toml::from_str(
        r#"
        [default_policy]
        deny = []
        [default_policy.allow]
        mode = "rules"
        [[default_policy.allow.rules]]
        cidrs = ["203.0.113.0/24"]
        transport = "tcp"
        "#,
    )
    .unwrap();
    let policy = written.default_policy.unwrap();
    assert_eq!(policy["allow"]["mode"].as_str(), Some("rules"));
    assert_eq!(
        policy["allow"]["rules"].as_array().unwrap()[0]["cidrs"]
            .as_array()
            .unwrap()[0]
            .as_str(),
        Some("203.0.113.0/24")
    );
}

#[test]
fn a_default_policy_that_audits_needs_a_file() {
    let refused = |text: &str| {
        let settings: NetworkSettings = toml::from_str(text).unwrap();
        keys(|c| settings.check(c))
    };
    let key = ["network.default_policy.audit"];
    assert_eq!(refused("[default_policy]\naudit = \"metadata\""), key);
    assert!(refused("[default_policy]\naudit = \"none\"").is_empty());
    let with_a_file = "[audit]\nfile = \"/a\"\n[default_policy]\naudit = \"full\"";
    assert!(refused(with_a_file).is_empty());
}

#[test]
fn a_guests_rate_of_new_flows_fits_the_listener_that_takes_them() {
    let refused = |flows_per_second, flow_burst| {
        let mut native = native();
        native.hub = HubSettings {
            flows_per_second,
            flow_burst,
        };
        keys(|c| native.check(c))
    };
    assert!(refused(500, 2_000).is_empty());
    assert!(refused(512, 2_048).is_empty(), "4,096 exactly");
    assert_eq!(refused(512, 2_049), ["network.native.hub.flow_burst"]);
    assert_eq!(refused(0, 1), ["network.native.hub.flows_per_second"]);
    assert_eq!(refused(1, 0), ["network.native.hub.flow_burst"]);
    assert_eq!(refused(u64::MAX, 1), ["network.native.hub.flow_burst"]);
}

#[test]
fn a_workers_flows_fit_its_memory_and_leave_every_execution_a_part() {
    let refused = |max_flows, max_flows_per_sandbox, memory_max_mib| {
        let mut native = native();
        native.workers.max_flows = max_flows;
        native.workers.max_flows_per_sandbox = max_flows_per_sandbox;
        native.workers.memory_max_mib = memory_max_mib;
        keys(|c| native.check(c))
    };
    assert!(refused(12_800, 1_024, 2_530).is_empty());
    let memory = "network.native.workers.memory_max_mib";
    assert_eq!(refused(12_800, 1_024, 2_529), [memory]);
    assert_eq!(refused(8_192, 1_024, 256), [memory]);
    assert!(refused(384, 96, 320).is_empty());
    assert!(
        refused(100, 100, 320).is_empty(),
        "two flows for each of 50"
    );
    assert_eq!(refused(99, 99, 320), ["network.native.workers.max_flows"]);
    // One execution reaches its part of 128 and the common half.
    assert_eq!(native().workers.flows_in_reach(), 128 + 6_400);
    let sandbox = "network.native.workers.max_flows_per_sandbox";
    assert_eq!(refused(384, 385, 320), [sandbox]);
    assert_eq!(refused(384, 0, 320), [sandbox]);
}

#[test]
fn a_stock_holds_no_more_processes_than_the_node_has_guests() {
    let shipped = ProcessPoolSettings::default();
    let of = |guests| {
        let stock = shipped.at_most(guests);
        (
            stock.low_watermark,
            stock.high_watermark,
            stock.ready_leaves,
        )
    };
    assert_eq!(of(64), (64, 64, 64));
    assert_eq!(of(1_500), (1_024, 1_500, 1_024));
    assert_eq!(shipped.at_most(4_096), shipped);
    assert_eq!(of(0), (1, 1, 1), "a node of no guest keeps one");
    // What the node file sets lower stands.
    let small = ProcessPoolSettings {
        low_watermark: 8,
        high_watermark: 16,
        ready_leaves: 4,
        ..shipped
    };
    assert_eq!(small.at_most(64), small);
}
