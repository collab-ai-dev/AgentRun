#![allow(clippy::unwrap_used, clippy::expect_used)]

use super::*;

fn host() -> KernelHost {
    KernelHost {
        binary: PathBuf::from("/nonexistent/agentrun-sentry"),
        tree: PathBuf::from("/"),
        children: Arc::new(parking_lot::Mutex::new(std::collections::HashSet::new())),
        reaped: Arc::new(tokio::sync::Notify::new()),
    }
}

/// A group of two processes ends: its leader is reaped here, its other member by its parent
/// once the leader died, and the wait ends only when the group has no member left.
#[test]
fn an_ended_sentrys_group_is_killed_reaped_and_waited_for() {
    let host = host();
    let mut command = Command::new("/bin/sh");
    command
        .args(["-c", "sleep 30 & exec sleep 30"])
        .stdin(Stdio::null())
        .process_group(0);
    let mut child = command.spawn().unwrap();
    let pid = i32::try_from(child.id()).unwrap();
    host.children.lock().insert(child.id());
    host.stop(pid);
    let group = Pid::from_raw(pid).unwrap();
    assert!(rustix::process::test_kill_process_group(group).is_err());
    assert!(host.children.lock().is_empty());
    // The stop reaped the sentry: a wait finds no child.
    assert!(child.wait().is_err());
}

#[test]
fn a_cleared_directory_loses_what_is_empty_and_keeps_what_is_not() {
    let host = host();
    let dir = tempfile::tempdir().unwrap();
    let empty = dir.path().join("1");
    for sub in ["stage", "root", "mounts"] {
        std::fs::create_dir_all(empty.join(sub)).unwrap();
    }
    std::fs::write(empty.join("control.sock"), "").unwrap();
    host.clear(&empty);
    assert!(!empty.exists());
    let kept = dir.path().join("2");
    std::fs::create_dir_all(kept.join("root/left")).unwrap();
    host.clear(&kept);
    // A directory is never emptied.
    assert!(kept.join("root/left").is_dir());
}
