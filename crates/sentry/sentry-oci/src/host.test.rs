use super::*;

#[test]
fn the_start_time_is_field_22_and_a_zombie_has_none() {
    let stat = "42 (a (b) c) S 1 42 42 0 -1 4194560 100 0 0 0 1 2 0 0 20 0 1 0 123456 1000 10";
    assert_eq!(parse_stat_start(stat), Some(123_456));
    let zombie = stat.replace(") S ", ") Z ");
    assert_eq!(parse_stat_start(&zombie), None);
    assert_eq!(parse_stat_start("garbage"), None);
    assert_eq!(parse_stat_start("1 (x) S 1"), None);
}

#[test]
fn the_runtimes_own_cgroup() {
    assert_eq!(
        parse_own_cgroup("1:name=systemd:/x\n0::/system.slice/containerd.service\n"),
        Some("/system.slice/containerd.service".to_owned())
    );
    assert_eq!(parse_own_cgroup("1:cpu:/x\n"), None);
}

#[test]
fn the_sentry_is_found_beside_the_runtime() {
    let dir = tempfile::Builder::new().prefix("h").tempdir().unwrap();
    let paths = Paths {
        cgroup_root: PathBuf::from("/sys/fs/cgroup"),
        index_dir: PathBuf::from("/run/i"),
        executable: dir.path().join("agentrun-sentry-oci"),
    };
    let err = paths.sentry().unwrap_err().to_string();
    assert_eq!(
        err,
        format!(
            "no agentrun-sentry beside {}",
            dir.path().join("agentrun-sentry-oci").display()
        )
    );
    std::fs::write(dir.path().join("agentrun-sentry"), b"").unwrap();
    assert_eq!(paths.sentry().unwrap(), dir.path().join("agentrun-sentry"));
}
