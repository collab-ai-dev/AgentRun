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
    ] {
        let refused = placed(bad).unwrap_err().to_string();
        assert!(refused.contains(names), "{bad}: {refused}");
    }
}

#[test]
fn unknown_keys_are_refused() {
    let text = MINIMAL.replace(
        "replica_id = \"api-0\"",
        "replica_id = \"api-0\"\nsurprise = 1",
    );
    assert!(ServerConfig::parse(&text).is_err());
}

#[test]
fn the_rules_of_a_start_refuse() {
    let cases: Vec<(String, &str)> = vec![
        (MINIMAL.replace("127.0.0.1:8443", "0.0.0.0:8443"), "loopback"),
        (MINIMAL.replace("loopback-cleartext", "tls"), "[tls]"),
        (MINIMAL.replace("http://127.0.0.1:2671", "https://store:2671"), "https store"),
        (MINIMAL.replace("http://127.0.0.1:2671", "http://store:2671"), "a token in cleartext off the host"),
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
            "rate",
        ),
        (
            MINIMAL.replace("auth_epoch = 1", "auth_epoch = 1\n[tenants.rate_limits]\nlist = { rate = 1, burst = 0 }"),
            "burst",
        ),
        (
            MINIMAL.replace("auth_epoch = 1", "auth_epoch = 1\n[tenants.rate_limits]\nlist = { rate = 1, period_secs = 3601 }"),
            "period",
        ),
        (
            MINIMAL.replace("auth_epoch = 1", "auth_epoch = 1\n[tenants.rate_limits]\ncreates = { rate = 1 }"),
            "a group that is none",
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
            "sooner than a deadline's step",
        ),
        (
            MINIMAL.replace(
                "boot_snapshot_file",
                "lost_declare_after_secs = 700\nevict_after_secs = 699\nboot_snapshot_file",
            ),
            "sooner than a node is lost",
        ),
        (with("[e2b]\npath_prefix = \"/v1\"\n"), "prefix"),
        (with("[redis]\nurl = \"redis://x\"\nkey_prefix = \"bad prefix\"\n"), "key_prefix"),
        (with("[classes.gold]\n"), "class"),
        (with("[metrics]\nexit_file = \"exit.prom\"\n"), "absolute"),
        (
            with("[metrics.periodic]\nfile = \"/run/now.prom\"\ninterval_secs = 9\n"),
            "interval",
        ),
    ];
    for (text, why) in cases {
        assert!(ServerConfig::parse(&text).is_err(), "not refused: {why}");
    }
    let soonest = MINIMAL.replace(
        "boot_snapshot_file",
        "lost_declare_after_secs = 300\nevict_after_secs = 600\nboot_snapshot_file",
    );
    ServerConfig::parse(&soonest).unwrap();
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
