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
fn the_version_digest_covers_the_executable_the_settings_and_each_list() {
    let (binary, other) = ("ab".repeat(32), "cd".repeat(32));
    let settings: (&str, &[u8]) = ("settings.json", b"{}");
    let base = version_digest(&binary, &[settings, ("deny.0", b"10.0.0.0/8")]);
    assert_eq!(base.len(), 64);
    let different = [
        version_digest(&other, &[settings, ("deny.0", b"10.0.0.0/8")]),
        version_digest(
            &binary,
            &[("settings.json", b"{} "), ("deny.0", b"10.0.0.0/8")],
        ),
        version_digest(&binary, &[settings, ("internal-allow", b"10.0.0.0/8")]),
        version_digest(&binary, &[settings, ("deny.0", b"10.0.0.0/9")]),
        version_digest(&binary, &[settings]),
    ];
    assert!(different.iter().all(|digest| *digest != base));
    // Lengths separate names from contents, and one file from the next.
    assert_ne!(
        version_digest(&binary, &[("ab", b"c")]),
        version_digest(&binary, &[("a", b"bc")])
    );
    assert_ne!(
        version_digest(&binary, &[("a", b"b"), ("c", b"d")]),
        version_digest(&binary, &[("a", b"bcd")])
    );
}

#[test]
fn a_list_beside_the_settings_is_found_in_their_directory() {
    let settings = WorkerSettings {
        deny_files: vec!["deny.0".into(), "/etc/agentrun/deny.txt".into()],
        internal_allow_file: Some("internal-allow".into()),
        ..WorkerSettings::default()
    }
    .in_dir(Path::new("/v/ab"));
    assert_eq!(
        settings.deny_files,
        [
            Path::new("/v/ab/deny.0"),
            Path::new("/etc/agentrun/deny.txt")
        ]
    );
    assert_eq!(
        settings.internal_allow_file.as_deref(),
        Some(Path::new("/v/ab/internal-allow"))
    );
}
