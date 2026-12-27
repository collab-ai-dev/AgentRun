use std::fs;

use agentrun_agent_core::DaemonGroup as _;

use super::SdkGroup;

#[test]
fn a_daemon_is_quiet_alone_in_its_group_and_without_a_watch() {
    let dir = tempfile::tempdir().unwrap();
    let group = SdkGroup {
        cgroup: dir.path().join("sdk"),
        processes: dir.path().join("proc"),
    };
    let fds = dir.path().join("proc/40/fdinfo");
    fs::create_dir_all(&group.cgroup).unwrap();
    fs::create_dir_all(&fds).unwrap();
    let held = |pids: &str| fs::write(group.cgroup.join("cgroup.procs"), pids).unwrap();
    fs::write(fds.join("3"), "pos:\t0\nflags:\t02\nmnt_id:\t9\n").unwrap();
    // An inotify handle without a watch says no more than any other handle.
    fs::write(fds.join("4"), "pos:\t0\nflags:\t00\n").unwrap();
    held("40\n");
    assert!(group.is_quiet(40));
    held("40\n77\n");
    assert!(!group.is_quiet(40), "a command runs beside it");
    held("77\n");
    assert!(!group.is_quiet(40), "what it left behind is not the daemon");
    held("");
    assert!(!group.is_quiet(40));
    held("0\n");
    assert!(!group.is_quiet(0), "a process the guest cannot name");
    held("40\n");
    fs::write(
        fds.join("4"),
        "pos:\t0\nflags:\t00\ninotify wd:1 ino:2 sdev:3 mask:fce ignored_mask:0\n",
    )
    .unwrap();
    assert!(!group.is_quiet(40), "it watches a directory");
    held("41\n");
    assert!(!group.is_quiet(41), "its handles cannot be read");
}

#[test]
fn the_group_is_stopped_and_goes_on_by_its_freezer() {
    let dir = tempfile::tempdir().unwrap();
    let group = SdkGroup {
        cgroup: dir.path().to_path_buf(),
        processes: "/proc".into(),
    };
    let word = || fs::read_to_string(dir.path().join("cgroup.freeze")).unwrap();
    group.stop().unwrap();
    assert_eq!(word(), "1");
    group.go_on().unwrap();
    assert_eq!(word(), "0");
}
