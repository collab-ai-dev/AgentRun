use std::os::unix::net::UnixListener;

use agentrun_identity::BackendKind;

use super::*;

fn id() -> BackendId {
    BackendId::new(BackendKind::Firecracker, 0x1f, 3).unwrap()
}

#[test]
fn the_layout_names_every_file_under_vms() {
    let run = RunDir::new(Path::new("/var/lib/agentrun"), id());
    assert_eq!(
        run.path(),
        Path::new("/var/lib/agentrun/vms/fc-000000000000001f-3")
    );
    assert_eq!(run.owner_manifest().file_name().unwrap(), "owner.json");
    assert_eq!(run.pool_marker().file_name().unwrap(), "pool.json");
    assert_eq!(run.vmm_log().file_name().unwrap(), "vmm.log");
    assert_eq!(run.vsock_socket().file_name().unwrap(), "vsock.sock");
    assert_eq!(run.api_socket().file_name().unwrap(), "api.sock");
    assert_eq!(run.backend_id(), id());
}

#[test]
fn the_vmm_files_move_into_the_run_directory() {
    let system = tempfile::tempdir().unwrap();
    let run = RunDir::new(system.path(), id());
    run.create(None).unwrap();
    let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(run.path()), 0o711);
    assert_eq!(mode(&run.vmm_dir()), 0o700);
    let _listener = UnixListener::bind(run.vmm_dir().join(API_SOCKET)).unwrap();
    std::fs::write(run.vmm_dir().join(VMM_LOG_FILE), b"started").unwrap();
    run.take_vmm_files(&[API_SOCKET], &[VMM_LOG_FILE]).unwrap();
    assert!(run.api_socket().exists());
    assert!(run.vmm_log().exists());
    assert!(!run.vmm_dir().exists());
    assert!(
        run.create(None).is_err(),
        "a run directory is never made twice"
    );
    run.remove().unwrap();
    assert!(!run.path().exists());
}

#[test]
fn a_link_the_vmm_made_is_refused() {
    let system = tempfile::tempdir().unwrap();
    let run = RunDir::new(system.path(), id());
    run.create(None).unwrap();
    std::os::unix::fs::symlink("/etc/passwd", run.vmm_dir().join(API_SOCKET)).unwrap();
    let refused = run.take_vmm_files(&[API_SOCKET], &[]).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
    // Nobody follows its name later.
    assert!(std::fs::symlink_metadata(run.api_socket()).is_err());
}

#[test]
fn what_the_vmm_put_under_a_name_is_what_the_node_asked_for() {
    let system = tempfile::tempdir().unwrap();
    let run = RunDir::new(system.path(), id());
    run.create(None).unwrap();
    // A file with a second name, which the VMM could go on writing to.
    let log = run.vmm_dir().join(VMM_LOG_FILE);
    std::fs::write(&log, b"started").unwrap();
    std::fs::hard_link(&log, run.vmm_dir().join("mine")).unwrap();
    let refused = run.take_vmm_files(&[], &[VMM_LOG_FILE]).unwrap_err();
    assert!(refused.to_string().contains("2 links"), "{refused}");
    assert!(!run.vmm_log().exists());
    std::fs::remove_file(run.vmm_dir().join("mine")).unwrap();
    // A file in the place of a socket, and a socket in that of a file.
    std::fs::write(run.vmm_dir().join(API_SOCKET), b"").unwrap();
    run.take_vmm_files(&[API_SOCKET], &[]).unwrap_err();
    assert!(!run.api_socket().exists());
    let _listener = UnixListener::bind(run.vmm_dir().join(VMM_LOG_FILE)).unwrap();
    run.take_vmm_files(&[], &[VMM_LOG_FILE]).unwrap_err();
    // Nothing the node did not ask for stays where the VMM could use it.
    std::fs::write(run.vmm_dir().join("more"), b"").unwrap();
    run.take_vmm_files(&[], &[]).unwrap_err();
}

#[test]
fn a_socket_s_lock_file_moves_with_it() {
    let system = tempfile::tempdir().unwrap();
    let run = RunDir::new(system.path(), id());
    run.create(None).unwrap();
    let _listener = UnixListener::bind(run.vmm_dir().join(API_SOCKET)).unwrap();
    // A VMM that locks its API socket's path keeps a lock file beside it.
    let lock = format!("{API_SOCKET}.lock");
    std::fs::write(run.vmm_dir().join(&lock), b"").unwrap();
    run.take_vmm_files(&[API_SOCKET], &[]).unwrap();
    assert!(run.api_socket().exists());
    assert!(run.path().join(&lock).is_file());
    assert!(!run.vmm_dir().exists());
}

#[test]
fn a_removed_run_directory_takes_the_framebuffer_its_link_names() {
    let system = tempfile::tempdir().unwrap();
    let display = system.path().join("display");
    std::fs::create_dir_all(&display).unwrap();
    let run = RunDir::new(system.path(), id());
    run.create(None).unwrap();
    let framebuffer = display.join(format!("{}.fb", id()));
    std::fs::write(&framebuffer, b"pixels").unwrap();
    std::os::unix::fs::symlink(&framebuffer, run.framebuffer()).unwrap();
    assert_eq!(run.framebuffer().file_name().unwrap(), FRAMEBUFFER_LINK);
    // Another file of the display directory stays.
    std::fs::write(display.join("other.fb"), b"").unwrap();
    run.remove().unwrap();
    assert!(!run.path().exists());
    assert!(!framebuffer.exists());
    assert!(display.join("other.fb").exists());
    // A framebuffer already gone is no failure.
    run.create(None).unwrap();
    std::os::unix::fs::symlink(&framebuffer, run.framebuffer()).unwrap();
    run.remove().unwrap();
    assert!(!run.path().exists());
}
