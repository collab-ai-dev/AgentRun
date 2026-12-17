use std::os::unix::fs::PermissionsExt;

use agentrun_identity::BackendKind;

use super::*;

fn id() -> BackendId {
    BackendId::new(BackendKind::Firecracker, 0x1f, 3).unwrap()
}

#[test]
fn a_vmm_known_before_its_vm_gets_its_own_directory_in_every_delta_root() {
    let roots = [
        PathBuf::from("/data0/deltas"),
        PathBuf::from("/data1/deltas"),
    ];
    assert_eq!(
        own_delta_dirs(&roots, id()),
        [
            PathBuf::from("/data0/deltas/vms/fc-000000000000001f-3"),
            PathBuf::from("/data1/deltas/vms/fc-000000000000001f-3"),
        ]
    );
    assert!(own_delta_dirs(&[], id()).is_empty());
}

#[test]
fn each_own_directory_is_made_with_its_capture_directory() {
    let dir = tempfile::tempdir().unwrap();
    let roots = [dir.path().join("a/deltas"), dir.path().join("b/deltas")];
    let own = own_delta_dirs(&roots, id());
    make_own_dirs(&own).unwrap();
    // Made again, as a spawn that finds them left: nothing is refused.
    make_own_dirs(&own).unwrap();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    for dir in &own {
        assert_eq!(mode(dir), 0o755);
        assert_eq!(mode(&dir.join(CAPTURE_DIR)), capture_dir::CAPTURE_DIR_MODE);
    }
    for dir in &own {
        remove_chain_dir(dir);
        assert!(!dir.exists());
    }
}

#[test]
fn a_start_keeps_the_own_directory_its_vm_is_laid_out_in() {
    let dir = tempfile::tempdir().unwrap();
    let roots = [dir.path().join("a/deltas"), dir.path().join("b/deltas")];
    let own = own_delta_dirs(&roots, id());
    make_own_dirs(&own).unwrap();
    // The chain named through another path of the same directory.
    let named = roots[1].join("vms/sandbox.g1");
    std::os::unix::fs::symlink(own[1].file_name().unwrap(), &named).unwrap();
    assert_eq!(kept_own_dir(&own, Some(&named)), Some(1));
    assert_eq!(kept_own_dir(&own, Some(&own[0])), Some(0));
    // A VM with no writer keeps the first; one laid out elsewhere keeps none.
    assert_eq!(kept_own_dir(&own, None), Some(0));
    assert_eq!(kept_own_dir(&own, Some(dir.path())), None);
    assert_eq!(kept_own_dir(&own, Some(&dir.path().join("missing"))), None);
    assert_eq!(kept_own_dir(&[], None), None);
}

// The pidfd, and the reap through it, exist only on Linux.
#[cfg(target_os = "linux")]
#[test]
#[allow(clippy::zombie_processes)]
fn the_exit_watch_reaps_a_killed_child() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .enable_all()
        .build()
        .unwrap();
    let child = std::process::Command::new("sleep")
        .arg("30")
        .spawn()
        .unwrap();
    let pid = child.id();
    let pidfd = rustix::process::pidfd_open(
        rustix::process::Pid::from_raw(i32::try_from(pid).unwrap()).unwrap(),
        rustix::process::PidfdFlags::empty(),
    )
    .unwrap();
    let process = NodeProcess::watch(pid, 0, pidfd, runtime.handle()).unwrap();
    process.kill().unwrap();
    assert_eq!(
        process.exit().wait(Duration::from_secs(10)),
        Some(agentrun_vmm_driver::ExitStatus::KILLED)
    );
    // The reap held no worker: the runtime's one worker runs another task, placed on it from
    // outside the runtime (a bare `tokio::spawn` here would find no runtime).
    assert_eq!(runtime.block_on(runtime.spawn(async { 7 })).unwrap(), 7);
}
