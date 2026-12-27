use super::*;

#[test]
fn defaults_round_trip_and_zero_bounds_are_refused() {
    let settings = WorkerSettings::default();
    let json = settings.to_json().unwrap();
    assert_eq!(WorkerSettings::from_json(&json).unwrap(), settings);
    assert_eq!(settings.inspect_timeout(), Duration::from_secs(5));
    let zero = br#"{"max_flows_per_sandbox": 0}"#;
    assert!(WorkerSettings::from_json(zero).is_err());
    assert!(WorkerSettings::from_json(br#"{"unknown": 1}"#).is_err());
    assert!(WorkerSettings::from_json(br#"{"max_flows": 100}"#).is_ok());
    assert!(WorkerSettings::from_json(br#"{"max_flows": 99}"#).is_err());
}

#[test]
fn the_node_file_fills_what_it_names() {
    let mut network = NetworkSettings::default();
    network.native.workers.max_executions = 7;
    network.native.workers.max_flows = 700;
    network.native.workers.max_flows_per_sandbox = 70;
    network.audit.file = Some("/var/log/egress".into());
    let settings = WorkerSettings::from_network(&network);
    assert_eq!(settings.max_executions, 7);
    assert_eq!(settings.audit_file, Some(PathBuf::from("/var/log/egress")));
    assert_eq!(
        (settings.max_flows, settings.max_flows_per_sandbox),
        (700, 70)
    );
}

#[test]
fn the_version_digest_covers_settings_and_each_deny_file() {
    let base = version_digest(b"{}", &[("deny", b"10.0.0.0/8")]);
    assert_eq!(base.len(), 64);
    assert_ne!(base, version_digest(b"{} ", &[("deny", b"10.0.0.0/8")]));
    assert_ne!(base, version_digest(b"{}", &[("deny2", b"10.0.0.0/8")]));
    assert_ne!(base, version_digest(b"{}", &[("deny", b"10.0.0.0/9")]));
    // Lengths separate names from contents.
    assert_ne!(
        version_digest(b"", &[("ab", b"c")]),
        version_digest(b"", &[("a", b"bc")])
    );
}
