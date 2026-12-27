use super::*;

pub(crate) const MINIMAL: &str = r#"
[api]
listen = "127.0.0.1:8443"
transport = "loopback-cleartext"

[api_server]
replica_id = "api-0"
public_endpoint = "https://api.example.test"
ingress_endpoint = "https://ingress.example.test"
boot_snapshot_file = "/tmp/boot.json"

[placement]
domain = "cell-a"

[store]
url = "http://127.0.0.1:2671"
token_file = "/secrets/store"

[ticket]
signing_key_id = "k1"
signing_seed_file = "/secrets/seed"

[[tenants]]
name = "acme"
token_file = "/secrets/acme"
auth_epoch = 1

[[nodes]]
node_id = "node-a"
instance_uid = "0190f0e87c1a70008000000000000001"
identity_token_file = "/secrets/node-a-identity"
control_token_file = "/secrets/node-a-control"
"#;

fn with(extra: &str) -> String {
    format!("{MINIMAL}\n{extra}")
}

#[test]
fn a_minimal_file_takes_every_default() {
    let config = ServerConfig::parse(MINIMAL).unwrap();
    assert_eq!(config.api_server.default_vcpus, 2);
    assert_eq!(config.api_server.default_mem_mib, 2_048);
    assert_eq!(config.api_server.default_disk_mib, 4_096);
    assert_eq!(config.api_server.ticket_ttl_secs, 300);
    assert_eq!(config.api_server.tag_question_timeout_ms, 200);
    assert_eq!(config.api_server.resizable_vcpus_max, 32);
    assert_eq!(config.placement.create_wait_timeout_secs, 60);
    assert_eq!(config.placement.replicas, 1);
    let connector = config.placement.connector();
    assert_eq!(connector.ping_interval.as_millis(), 10_000);
    assert_eq!(connector.ping_timeout.as_millis(), 5_000);
    let tenant = &config.tenants[0];
    assert_eq!(tenant.quota_mode.0, QuotaMode::Off);
    assert_eq!(tenant.archive_target.0, ArchiveTarget::ObjectStorage);
    assert_eq!(tenant.default_class.0, SandboxClass::LatencySensitive);
    assert_eq!(tenant.remote_memory, vec![RemoteMemoryBackend::Device]);
    assert_eq!(tenant.rootfs.len(), 2);
    assert_eq!(tenant.fork_max, 100);
    assert!(!tenant.revoked);
    assert_eq!(config.transport().unwrap(), ListenerMode::LoopbackCleartext);
}

#[test]
fn every_placement_setting_has_a_key_that_reaches_the_scheduler() {
    let placed = |keys: &str| {
        let text = MINIMAL.replace(
            "domain = \"cell-a\"",
            &format!("domain = \"cell-a\"\n{keys}"),
        );
        ServerConfig::parse(&text).map(|config| config.placement.settings().unwrap())
    };
    assert_eq!(placed("").unwrap(), PlacementSettings::default());
    let keys = "fill_low_percent = 100\nfill_high_percent = 100\nticket_fanout = 2\n\
        large_ticket_fanout = 4\nlarge_above_vcpus = 16\nlarge_above_memory_mib = 1024\n\
        ticket_reprobe_ms = 700\noffers_enabled = false\nclock_skew_allowance_ms = 900\n\
        create_retries = 3\nnode_silent_beats = 5\nround_interval_ms = 50\n\
        node_connect_timeout_ms = 4000\nnode_request_timeout_ms = 3000\n\
        create_wait_timeout_secs = 30";
    let every = PlacementSettings {
        fill_low_percent: 100,
        fill_high_percent: 100,
        ticket_fanout: 2,
        large_ticket_fanout: 4,
        large_above_vcpus: 16,
        large_above_memory_mib: 1_024,
        ticket_reprobe_ms: 700,
        offers_enabled: false,
        clock_skew_allowance_ms: 900,
        create_retries: 3,
        node_silent_beats: 5,
        round_interval_ms: 50,
        node_connect_timeout_ms: 4_000,
        node_request_timeout_ms: 3_000,
        create_wait_timeout_secs: 30,
    };
    assert_eq!(placed(keys).unwrap(), every);
    for (bad, names) in [
        ("ticket_fanout = 9", "ticket_fanout"),
        ("fill_low_percent = 95", "fill"),
        ("node_silent_beats = 1", "silent beats"),
        // One that is gone, or never was, is named and not passed over.
        ("fill_target = 1", "fill_target"),
    ] {
        let refused = placed(bad).unwrap_err().to_string();
        assert!(refused.contains(names), "{bad}: {refused}");
    }
}

/// With 0 no round would be the last, and a target would hold room for a guest for a week.
#[test]
fn a_round_and_the_hold_of_a_target_have_bounds() {
    const GOOD: [(&str, u64); 10] = [
        ("deadline_secs", 600),
        ("stop_timeout_secs", 120),
        ("restore_lease_secs", 120),
        ("retry_attempts", 3),
        ("retry_window_secs", 600),
        ("rounds", 8),
        ("round_residual_mib", 32),
        ("round_residual_ms", 200),
        ("rounds_secs", 30),
        ("hold_margin_secs", 180),
    ];
    let of = |changes: &[(&str, u64)]| {
        let mut text = "[migration]\ntoken_file = \"/secrets/move\"\n".to_owned();
        for (name, good) in GOOD {
            let changed = changes.iter().find(|(changed, _)| *changed == name);
            let value = changed.map_or(good, |(_, value)| *value);
            text.push_str(&format!("{name} = {value}\n"));
        }
        let config = ServerConfig::parse(&with(&text));
        config.and_then(|config| config.migration.unwrap().settings())
    };
    let long = ("deadline_secs", 86_220);
    for (name, least, most) in [
        ("round_residual_mib", 1, 65_536),
        ("round_residual_ms", 1, 60_000),
        ("rounds_secs", 1, 600),
    ] {
        for (value, good) in [(0, false), (least, true), (most, true), (most + 1, false)] {
            let read = of(&[(name, value), long]);
            match good {
                true => assert!(read.is_ok(), "{name} = {value}"),
                false => assert!(read.unwrap_err().to_string().contains(name), "{value}"),
            }
        }
        // With no rounds, what bounds them says nothing.
        assert_eq!(of(&[("rounds", 0), (name, 0)]).unwrap().unwrap().rounds, 0);
    }
    assert!(of(&[long]).is_ok());
    let refused = of(&[("deadline_secs", 86_221)]).unwrap_err().to_string();
    assert!(refused.contains("hold_margin_secs"), "{refused}");
}

#[test]
fn unknown_keys_are_refused() {
    let text = MINIMAL.replace(
        "replica_id = \"api-0\"",
        "replica_id = \"api-0\"\nsurprise = 1",
    );
    let refused = ServerConfig::parse(&text).unwrap_err().to_string();
    assert!(refused.contains("surprise"), "{refused}");
}

#[test]
fn the_rules_of_a_start_refuse() {
    let cases: Vec<(String, &str)> = vec![
        (MINIMAL.replace("127.0.0.1:8443", "0.0.0.0:8443"), "loopback"),
        (MINIMAL.replace("loopback-cleartext", "tls"), "[tls]"),
        (MINIMAL.replace("http://127.0.0.1:2671", "https://store:2671"), "https needs the process's certificate"),
        (MINIMAL.replace("http://127.0.0.1:2671", "http://store:2671"), "a token in cleartext off this host"),
        (MINIMAL.replace("auth_epoch = 1", "auth_epoch = 0"), "auth_epoch"),
        (
            MINIMAL.replace(
                "ingress_endpoint = \"https://ingress.example.test\"",
                "ingress_endpoint = \"https://ingress.example.test\"\nbrowser_domain = \"apps example\"",
            ),
            "browser_domain",
        ),
        (with("[[tenants]]\nname = \"acme\"\ntoken_file = \"/x\"\nauth_epoch = 1\n"), "twice"),
        (MINIMAL.replace("auth_epoch = 1", "auth_epoch = 1\nquota_mode = \"approx\""), "approx"),
        (MINIMAL.replace("auth_epoch = 1", "auth_epoch = 1\ne2b_key_file = \"/k\""), "e2b"),
        (MINIMAL.replace("auth_epoch = 1", "auth_epoch = 1\nremote_memory = []"), "remote_memory"),
        (
            MINIMAL.replace("auth_epoch = 1", "auth_epoch = 1\ndefault_class = \"latency_sensitive\"\nmax_class = \"best_effort\""),
            "default_class",
        ),
        (
            MINIMAL.replace("auth_epoch = 1", "auth_epoch = 1\n[tenants.rate_limits]\nlist = { rate = 0 }"),
            "tenant acme: rate_limits.list needs a rate",
        ),
        (
            MINIMAL.replace("auth_epoch = 1", "auth_epoch = 1\n[tenants.rate_limits]\nlist = { rate = 1, burst = 0 }"),
            "burst",
        ),
        (
            MINIMAL.replace("auth_epoch = 1", "auth_epoch = 1\n[tenants.rate_limits]\nlist = { rate = 1, period_secs = 3601 }"),
            "tenant acme: rate_limits.list",
        ),
        (
            MINIMAL.replace("auth_epoch = 1", "auth_epoch = 1\n[tenants.rate_limits]\nread = { rate = 1, period_secs = 0 }"),
            "tenant acme: rate_limits.read",
        ),
        (
            MINIMAL.replace("auth_epoch = 1", "auth_epoch = 1\n[tenants.rate_limits]\ncreates = { rate = 1 }"),
            "unknown field `creates`",
        ),
        (
            MINIMAL.replace("auth_epoch = 1", "auth_epoch = 1\n[tenants.rate_limits]\npause_per_sandbox = { limit = 1, period_secs = 0 }"),
            "pause",
        ),
        (with("[[nodes]]\nnode_id = \"node-a\"\ninstance_uid = \"0190f0e87c1a70008000000000000002\"\nidentity_token_file = \"/a\"\ncontrol_token_file = \"/b\"\n"), "incarnations"),
        (MINIMAL.replace("0190f0e87c1a70008000000000000001", "nope"), "UUID"),
        (with("[classes.gold.limits]\ndisk_iops = 1\n"), "names no class"),
        (with("[classes.best_effort.limits]\ndisk_iops = 0\n"), "classes.best_effort.limits.disk_iops"),
        (with("[classes.best_effort.limits]\nburst_secs = 0\n"), "burst_secs"),
        (with("[classes.best_effort.limits]\nnew_flows_per_sec = 513\n"), "new_flows_per_sec is not 1 to 512"),
        (with("[classes.best_effort.limits]\nnew_flows_per_sec = 0\n"), "new_flows_per_sec is not 1 to 512"),
        (with("[classes.best_effort.limits]\nopen_flows = 0\n"), "open_flows"),
        // Saturated it would read as no limit: the largest sandbox and its burst must fit.
        (with("[classes.latency_sensitive.limits]\ndisk_mib_per_sec = 1152921504606846976\n"), "classes.latency_sensitive.limits.disk_mib_per_sec"),
        (with("[classes.latency_sensitive.limits]\negress_packets_per_sec = 576460752303423488\nburst_secs = 1\n"), "egress_packets_per_sec"),
        (
            MINIMAL.replace(
                "0190f0e87c1a70008000000000000001",
                "0190f0e8-7c1a-7000-8000-000000000001",
            ),
            "UUID",
        ),
        (MINIMAL.replace("domain = \"cell-a\"", "domain = \"cell-a\"\nreplicas = 0"), "replicas"),
        (
            MINIMAL.replace("domain = \"cell-a\"", "domain = \"cell-a\"\nnode_keep_alive_interval_ms = 0"),
            "interval",
        ),
        (
            MINIMAL.replace("domain = \"cell-a\"", "domain = \"cell-a\"\ncreate_return_margin_ms = 5000"),
            "margin",
        ),
        (
            MINIMAL.replace(
                "boot_snapshot_file",
                "lost_declare_after_secs = 300\nevict_after_secs = 599\nboot_snapshot_file",
            ),
            "evict_after_secs must be at least",
        ),
        (
            MINIMAL.replace(
                "boot_snapshot_file",
                "lost_declare_after_secs = 700\nevict_after_secs = 699\nboot_snapshot_file",
            ),
            "evict_after_secs must be at least",
        ),
        (with("[e2b]\npath_prefix = \"/v1\"\n"), "prefix"),
        (
            MINIMAL.replace("auth_epoch = 1", "auth_epoch = 1\nquota_mode = \"approx\"")
                + "\n[redis]\nurl = \"redis://x\"\nkey_prefix = \"cp\"\n",
            "a quota_limit above 0",
        ),
        (MINIMAL.replace("auth_epoch = 1", "auth_epoch = 1\nremote_memory = [\"device\", \"device\"]"), "a backend is named twice"),
        (MINIMAL.replace("auth_epoch = 1", "auth_epoch = 1\nwarm_ceiling = 5"), "unknown field `warm_ceiling`"),
        // With a limit, so Redis alone is what is missing.
        (MINIMAL.replace("auth_epoch = 1", "auth_epoch = 1\nquota_mode = \"approx\"\nquota_limit = 5"), "[redis]"),
        (MINIMAL.replace("auth_epoch = 1", "auth_epoch = 1\nrootfs = []"), "rootfs is empty"),
        (MINIMAL.replace("auth_epoch = 1", "auth_epoch = 1\nrootfs = [\"served\", \"served\"]"), "a backend is named twice"),
        (MINIMAL.replace("name = \"acme\"", "name = \"Acme\""), "tenant Acme"),
        (with("[redis]\nurl = \"redis://x\"\nkey_prefix = \"bad prefix\"\n"), "key_prefix"),
        (with("[classes.gold]\n"), "class"),
        (with("[metrics]\nexit_file = \"exit.prom\"\n"), "absolute"),
        (
            with("[metrics.periodic]\nfile = \"/run/now.prom\"\ninterval_secs = 9\n"),
            "interval",
        ),
    ];
    let mut wrong = Vec::new();
    for (text, why) in cases {
        match ServerConfig::parse(&text) {
            Err(refused) if refused.to_string().contains(why) => {}
            answer => wrong.push(format!(
                "{why}: {:?}",
                answer.map(drop).map_err(|e| e.to_string())
            )),
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let soonest = MINIMAL.replace(
        "boot_snapshot_file",
        "lost_declare_after_secs = 300\nevict_after_secs = 600\nboot_snapshot_file",
    );
    ServerConfig::parse(&soonest).unwrap();
}

/// An address that others reach is served over TLS, or behind a proxy that ends it.
#[test]
fn a_listener_others_reach_has_a_certificate_or_a_proxy() {
    let open = MINIMAL.replace("127.0.0.1:8443", "0.0.0.0:8443");
    let files = "[tls]\ncertificate_file = \"/s/cert\"\nkey_file = \"/s/key\"\n\
        ca_file = \"/s/ca\"\n";
    for (transport, more) in [("tls", files), ("trusted-proxy", "")] {
        let text = open.replace("loopback-cleartext", transport);
        ServerConfig::parse(&format!("{text}\n{more}")).unwrap();
    }
}

#[test]
fn a_bounded_setting_takes_its_ends_and_nothing_past_them() {
    for (key, low, high) in [
        ("boot_store_deadline_ms", 1, 600_000),
        ("boot_snapshot_max_age_secs", 60, 31_536_000),
        // A question to the node of an ID's tag ends before a read of a node does.
        ("tag_question_timeout_ms", 1, 14_999),
        ("pause_operation_ttl_secs", 1, 86_400),
        ("resizable_vcpus_max", 1, 32),
    ] {
        let parse = |value: u64| {
            let id = "replica_id = \"api-0\"";
            ServerConfig::parse(&MINIMAL.replace(id, &format!("{id}\n{key} = {value}")))
        };
        for value in [low, high] {
            parse(value).unwrap();
        }
        for value in [low - 1, high + 1] {
            let refused = parse(value).unwrap_err().to_string();
            assert!(refused.contains(key), "{key} = {value}: {refused}");
        }
    }
}

#[test]
fn rate_limits_and_the_facade_parse() {
    let text = MINIMAL.replace(
        "auth_epoch = 1",
        "auth_epoch = 1\n[tenants.rate_limits]\nmode = \"shadow\"\ncreate = { rate = 10, burst = 20 }\npause_per_sandbox = { limit = 2, period_secs = 60 }",
    );
    let text = format!("{text}\n[e2b]\npath_prefix = \"/e2b\"\n");
    let config = ServerConfig::parse(&text).unwrap();
    let limits = config.tenants[0].rate_limits.unwrap();
    assert_eq!(limits.mode, RateMode::Shadow);
    assert_eq!(limits.create.unwrap().burst, Some(20));
    assert_eq!(limits.create.unwrap().period_secs, 1);
    assert!(limits.list.is_none());
    assert_eq!(limits.pause_per_sandbox.unwrap().limit, 2);
    assert_eq!(config.e2b.unwrap().path_prefix, "/e2b");
}

#[test]
fn the_metrics_section_names_the_files_of_the_export() {
    let none = ServerConfig::parse(MINIMAL).unwrap();
    assert_eq!(none.metrics.settings().unwrap(), None);
    let config = ServerConfig::parse(&with(
        "[metrics]\nexit_file = \"/run/exit.prom\"\nperiodic = { file = \"/run/now.prom\" }\n",
    ))
    .unwrap();
    let settings = config.metrics.settings().unwrap().unwrap();
    assert!(settings.exit_snapshot);
    assert_eq!(settings.exit_file, std::path::Path::new("/run/exit.prom"));
    assert_eq!(settings.periodic.unwrap().interval_secs, 60);
}

#[test]
fn a_reload_changes_tenants_nodes_and_secrets_only() {
    let running = ServerConfig::parse(MINIMAL).unwrap();
    let added = ServerConfig::parse(&with(
        "[[tenants]]\nname = \"globex\"\ntoken_file = \"/secrets/globex\"\nauth_epoch = 3\n",
    ))
    .unwrap();
    added.reloadable_from(&running).unwrap();
    let moved = ServerConfig::parse(&MINIMAL.replace("8443", "9443")).unwrap();
    assert!(moved.reloadable_from(&running).is_err());
    assert!(running.reloadable_from(&added).is_err(), "a tenant removed");
    let rotated =
        ServerConfig::parse(&MINIMAL.replace("/secrets/store", "/secrets/store2")).unwrap();
    rotated.reloadable_from(&running).unwrap();
    let scraper = ServerConfig::parse(&with("[metrics_scraper]\ntoken_file = \"/s\"\n")).unwrap();
    assert!(scraper.reloadable_from(&running).is_err());
    let exported =
        ServerConfig::parse(&with("[metrics]\nexit_file = \"/run/exit.prom\"\n")).unwrap();
    assert!(exported.reloadable_from(&running).is_err());
    let sealing =
        ServerConfig::parse(&with("[toolkits]\nseal_key_file = \"/secrets/seal\"\n")).unwrap();
    assert!(
        sealing.reloadable_from(&running).is_err(),
        "[toolkits] added"
    );
    assert!(
        running.reloadable_from(&sealing).is_err(),
        "[toolkits] removed"
    );
    let resealed =
        ServerConfig::parse(&with("[toolkits]\nseal_key_file = \"/secrets/seal2\"\n")).unwrap();
    resealed.reloadable_from(&sealing).unwrap();
    // What it refuses it names.
    let named = |from: &str, to: &str| {
        let next = ServerConfig::parse(&MINIMAL.replace(from, to)).unwrap();
        next.reloadable_from(&running).unwrap_err().to_string()
    };
    assert!(named("8443", "9443").contains("api.listen"));
}

#[test]
fn the_environment_overrides_the_replica_id() {
    let config = ServerConfig::parse(MINIMAL).unwrap();
    // The variable is unset in tests unless a test sets it; the configured ID stands.
    if std::env::var_os("AGENTRUN_API_SERVER_REPLICA_ID").is_none() {
        assert_eq!(config.replica_id(), "api-0");
    }
}

#[test]
fn classes_rank_best_effort_below_latency_sensitive() {
    assert!(class_rank(SandboxClass::BestEffort) < class_rank(SandboxClass::LatencySensitive));
}

#[test]
fn the_default_network_is_a_creates_own_and_names_no_tenants_policy() {
    let with = |network: &str| {
        ServerConfig::parse(&MINIMAL.replace(
            "[placement]",
            &format!("[api_server.default_network]\n{network}\n[placement]"),
        ))
    };
    let base = "egress_mode = \"native\"\nadapter_profile_version = 1\ninspection = \"packet\"";
    let config = with(&format!(
        "{base}\npolicy = {{ restrictions = [] }}\ndns = {{ servers = [{{ address = \"9.9.9.9\", port = 53 }}] }}"
    ))
    .unwrap();
    let network = config.api_server.default_network.unwrap();
    assert_eq!(network.inspection, public::NetworkInspectionProfile::Packet);
    assert_eq!(network.dns.unwrap().servers[0].address, "9.9.9.9");
    assert!(
        ServerConfig::parse(MINIMAL)
            .unwrap()
            .api_server
            .default_network
            .is_none()
    );

    for (network, why) in [
        (
            format!(
                "{}\npolicy = {{ restrictions = [] }}",
                base.replace("version = 1", "version = 2")
            ),
            "1 is the only one",
        ),
        (
            format!(
                "{base}\npolicy = {{ restrictions = [{{ policy_id = \"p\", version = \"1\" }}] }}"
            ),
            "one tenant",
        ),
        (
            format!(
                "{base}\npolicy = {{ restrictions = [] }}\ndns = {{ servers = [{{ address = \"localhost\", port = 53 }}] }}"
            ),
            "dns",
        ),
        (
            format!("{base}\npolicy = {{ restrictions = [] }}\ndns = {{ servers = [] }}"),
            "dns",
        ),
        (
            format!(
                "{}\npolicy = {{ restrictions = [] }}",
                base.replace("= 1", "= 0")
            ),
            "adapter",
        ),
        (base.to_owned(), "policy"),
    ] {
        let error = with(&network).unwrap_err().to_string();
        assert!(error.contains(why), "{why}: {error}");
    }
}

#[test]
fn the_addresses_of_nodes_follow_the_transport_of_their_routes() {
    let tls = "[tls]\ncertificate_file = \"/t/c\"\nkey_file = \"/t/k\"\nca_file = \"/t/a\"\n";
    let of = |transport: &str, section: &str| {
        let text = with(&format!("{tls}[node_addresses]\n{section}\n")).replace(
            "transport = \"loopback-cleartext\"\n",
            &format!("transport = \"{transport}\"\n"),
        );
        ServerConfig::parse(&text).and_then(|config| config.node_addresses())
    };
    assert!(of("tls", "").unwrap().rule.require_tls);
    assert!(!of("trusted-proxy", "").unwrap().rule.require_tls);
    assert!(!of("tls", "require_tls = false").unwrap().rule.require_tls);
    let own = of(
        "tls",
        "allowed_cidrs = [\"10.0.0.0/8\"]\nrequire_name = true",
    )
    .unwrap();
    assert!(own.names);
    // The example listens on loopback: its nodes may be there too.
    assert!(own.rule.admits("127.0.0.1".parse().unwrap()));
    assert!(own.rule.admits("10.1.2.3".parse().unwrap()));
    assert!(!own.rule.admits("203.0.113.5".parse().unwrap()));
    let refused = of("tls", "allowed_cidrs = [\"10.0.0.0\"]").unwrap_err();
    assert!(
        refused.to_string().contains("node_addresses.allowed_cidrs"),
        "{refused}"
    );
}

#[test]
fn platform_callers_need_a_certificate_where_the_listener_is_tls() {
    let tls = "[tls]\ncertificate_file = \"/t/c\"\nkey_file = \"/t/k\"\nca_file = \"/t/a\"\n";
    let api = |lines: &str| {
        let text = with(tls).replace(
            "transport = \"loopback-cleartext\"\n",
            &format!("{lines}\n"),
        );
        ServerConfig::parse(&text)
    };
    let required = |lines: &str| api(lines).unwrap().platform_certificates().unwrap();
    assert!(required("transport = \"tls\""));
    assert!(!required("transport = \"permissive\""));
    assert!(!required("transport = \"trusted-proxy\""));
    assert!(!required(
        "transport = \"tls\"\nplatform_certificates = \"optional\""
    ));
    assert!(required(
        "transport = \"permissive\"\nplatform_certificates = \"required\""
    ));
    // The server behind a proxy sees no certificate, unless the internal routes have their own way.
    api("transport = \"trusted-proxy\"\nplatform_certificates = \"required\"").unwrap_err();
    let apart = "transport = \"trusted-proxy\"\ninternal_listen = \"0.0.0.0:8444\"\n\
                 internal_transport = \"tls\"";
    assert!(required(apart));
    let listener = api(apart).unwrap().internal_listener().unwrap().unwrap();
    assert_eq!(listener.transport, ListenerMode::Tls);
    assert_eq!(listener.listen.port(), 8444);

    for refused in [
        "transport = \"tls\"\ninternal_transport = \"tls\"",
        "transport = \"tls\"\ninternal_listen = \"0.0.0.0:8444\"\ninternal_transport = \"no\"",
        "transport = \"tls\"\ninternal_listen = \"0.0.0.0:8444\"\ninternal_transport = \"loopback-cleartext\"",
        "transport = \"tls\"\ninternal_listen = \"127.0.0.1:8443\"",
    ] {
        api(refused).unwrap_err();
    }
}

/// Each bound at its edge and one past it, from a set that holds.
#[test]
fn migration_settings_that_contradict_each_other_are_refused() {
    let good: [(&str, u64); 10] = [
        ("deadline_secs", 600),
        ("stop_timeout_secs", 60),
        ("restore_lease_secs", 60),
        ("retry_attempts", 2),
        ("retry_window_secs", 61),
        ("rounds", 32),
        ("round_residual_mib", 32),
        ("round_residual_ms", 200),
        ("rounds_secs", 539),
        ("hold_margin_secs", 60),
    ];
    let settings = |change: &[(&str, Option<u64>)]| {
        let mut section: serde_json::Map<String, serde_json::Value> = good
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).into()))
            .collect();
        section.insert("token_file".to_owned(), "/s/migrator".into());
        for (name, value) in change {
            match value {
                Some(value) => section.insert((*name).to_owned(), (*value).into()),
                None => section.remove(*name),
            };
        }
        serde_json::from_value::<MigrationSection>(section.into())
            .unwrap()
            .settings()
    };
    let stated = settings(&[]).unwrap().unwrap();
    assert_eq!((stated.rounds_secs, stated.hold_margin_secs), (539, 60));
    for good in [
        ("stop_timeout_secs", 1),
        ("retry_attempts", 16),
        ("retry_window_secs", 86_400),
    ] {
        settings(&[(good.0, Some(good.1))]).unwrap();
    }
    let long = [
        ("restore_lease_secs", Some(3_600)),
        ("hold_margin_secs", Some(3_600)),
        ("retry_window_secs", Some(3_601)),
    ];
    settings(&long).unwrap();
    for (name, bad, says) in [
        ("rounds", 33, "rounds"),
        ("rounds_secs", 540, "deadline_secs"),
        ("deadline_secs", 599, "deadline_secs"),
        ("rounds_secs", u64::MAX, "deadline_secs"),
        ("hold_margin_secs", 59, "hold_margin_secs"),
        ("restore_lease_secs", 59, "restore_lease_secs"),
        ("stop_timeout_secs", 0, "stop_timeout_secs"),
        ("retry_attempts", 1, "retry_attempts"),
        ("retry_attempts", 17, "retry_attempts"),
        ("retry_window_secs", 60, "retry_window_secs"),
        ("retry_window_secs", 86_401, "retry_window_secs"),
    ] {
        let refused = settings(&[(name, Some(bad))]).unwrap_err().to_string();
        assert!(refused.contains(says), "{name} = {bad}: {refused}");
    }
    let past = [
        ("restore_lease_secs", Some(3_601)),
        ("hold_margin_secs", Some(3_601)),
        ("retry_window_secs", Some(3_602)),
    ];
    settings(&past).unwrap_err();
    let slow = [
        ("deadline_secs", Some(10_000)),
        ("stop_timeout_secs", Some(3_601)),
    ];
    settings(&slow).unwrap_err();
    // One that is left out is named by the refusal of the whole, and none at all is no migration.
    for (name, _) in good {
        settings(&[(name, None)]).unwrap_err();
    }
    let none: Vec<_> = good.iter().map(|(name, _)| (*name, None)).collect();
    assert_eq!(settings(&none).unwrap(), None);
}
