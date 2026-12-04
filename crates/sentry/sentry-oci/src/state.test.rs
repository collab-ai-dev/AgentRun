use super::*;

fn record() -> ContainerState {
    ContainerState {
        id: "c1".into(),
        bundle: "/b".into(),
        rootfs: "/b/rootfs".into(),
        pid: 42,
        pid_start: 99,
        init: 1,
        started: true,
        created: rfc3339(0, 5),
        cgroup: "/sys/fs/cgroup/c1".into(),
        annotations: BTreeMap::from([("a".to_owned(), "b".to_owned())]),
        keeper: false,
        own_cgroup: true,
    }
}

fn dir() -> (tempfile::TempDir, StateDir) {
    let t = tempfile::Builder::new().prefix("s").tempdir().unwrap();
    let d = StateDir::new(&t.path().join("root"), "c1");
    make_root(&t.path().join("root")).unwrap();
    d.make().unwrap();
    (t, d)
}

#[test]
fn a_record_round_trips() {
    let (_t, d) = dir();
    assert_eq!(d.read().unwrap(), None);
    assert_eq!(
        d.load().unwrap_err().to_string(),
        "container c1 does not exist"
    );
    d.write(&record()).unwrap();
    assert_eq!(d.load().unwrap(), record());
    assert!(!d.path(RECORD_TMP).exists());
    let mode = std::fs::metadata(&d.dir).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    assert_eq!(
        d.make().unwrap_err().to_string(),
        "container with id exists: c1"
    );
}

#[test]
fn an_old_record_reads_its_defaults() {
    let (_t, d) = dir();
    let old = r#"{"id":"c1","bundle":"/b","rootfs":"/r","pid":0,"pid_start":0,"init":0,
        "started":false,"created":"1970-01-01T00:00:00.000000000Z","cgroup":"/c","annotations":{}}"#;
    std::fs::write(d.path(RECORD), old).unwrap();
    let r = d.load().unwrap();
    assert!(!r.keeper);
    assert!(!r.own_cgroup);
    std::fs::write(d.path(RECORD), b"{").unwrap();
    assert!(d.load().unwrap_err().to_string().starts_with("parse "));
}

#[test]
fn the_phase_of_a_create() {
    let mut r = record();
    assert_eq!(r.phase(), Phase::Finished);
    r.init = 0;
    assert_eq!(r.phase(), Phase::Creating);
    r.keeper = true;
    assert_eq!(r.phase(), Phase::Finished);
    r.pid = 0;
    assert_eq!(r.phase(), Phase::Unfinished);
    r.keeper = false;
    assert_eq!(r.phase(), Phase::Unfinished);
}

#[test]
fn a_stopped_container_reports_pid_zero() {
    let r = record();
    assert_eq!(OciState::of(&r, Status::Running).pid, 42);
    let s = OciState::of(&r, Status::Stopped);
    assert_eq!(s.pid, 0);
    assert_eq!(s.status, "stopped");
    assert_eq!(s.oci_version, "1.2.0");
    let v = serde_json::to_value(&s).unwrap();
    assert!(v.get("ociVersion").is_some());
    assert_eq!(v["owner"], "");
}

#[test]
fn rfc3339_dates() {
    assert_eq!(rfc3339(0, 0), "1970-01-01T00:00:00.000000000Z");
    assert_eq!(rfc3339(951_782_400, 1), "2000-02-29T00:00:00.000000001Z");
    assert_eq!(
        rfc3339(1_796_083_199, 999_999_999),
        "2026-11-30T23:59:59.999999999Z"
    );
    assert_eq!(rfc3339(4_102_444_800, 0), "2100-01-01T00:00:00.000000000Z");
    assert_eq!(now_rfc3339().len(), 30);
}

#[test]
fn a_held_lock_is_found_held_without_a_wait_and_taken_once_free() {
    let (_t, d) = dir();
    let mut a = d.open_lock().unwrap();
    let mut b = d.open_lock().unwrap();
    assert!(a.try_take().unwrap());
    assert!(!b.try_take().unwrap());
    let waiter = std::thread::spawn(move || {
        b.take().unwrap();
        b.held()
    });
    std::thread::sleep(std::time::Duration::from_millis(20));
    a.release();
    assert!(waiter.join().unwrap());
    let mode = std::fs::metadata(d.path(LOCK))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
}

#[test]
fn removal_takes_known_files_and_empty_directories_alone() {
    let (_t, d) = dir();
    d.write(&record()).unwrap();
    std::fs::create_dir(d.path(AREA)).unwrap();
    std::fs::create_dir(d.path(SENTRY_ROOT)).unwrap();
    std::fs::write(d.path(SENTRY_LOG), b"x").unwrap();
    d.remove().unwrap();
    assert!(!d.dir.exists());
    d.remove().unwrap();
    // A mount area that still holds something is never removed recursively.
    d.make().unwrap();
    std::fs::create_dir_all(d.path(AREA).join("root/etc")).unwrap();
    assert!(d.remove().is_err());
    assert!(d.path(AREA).join("root/etc").exists());
}
