#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::{BackendId, BackendKind};

use super::*;

/// A backend ID as long as they come.
fn backend() -> BackendId {
    BackendId::new(BackendKind::CloudHypervisor, u64::MAX, u64::MAX).unwrap()
}

#[test]
fn the_nudge_is_one_datagram_of_one_place_there_and_back() {
    // Short, as the path of a socket is: the temporary directory of a macOS user is not.
    let dir = tempfile::tempdir_in("/tmp").unwrap();
    let run_dir = RunDir::new(dir.path(), backend());
    // A guest with no mouse is a warning, and no failure.
    redraw(&run_dir);
    std::fs::create_dir_all(run_dir.path()).unwrap();
    let mouse = UnixDatagram::bind(run_dir.path().join(MOUSE_SOCKET)).unwrap();
    redraw(&run_dir);
    let mut datagram = [0xaa; 64];
    assert_eq!(mouse.recv(&mut datagram).unwrap(), 32);
    assert_eq!(
        datagram[..32],
        [
            2, 0, 0, 0, 1, 0, 0, 0, //
            0, 0, 0, 0, 0, 0, 0, 0, //
            2, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, //
            0, 0, 0, 0, 0, 0, 0, 0,
        ]
    );
}

#[test]
fn a_vmm_s_display_directory_is_its_own_and_goes_with_it_whether_or_not_it_ran_a_vm() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("display");
    std::fs::create_dir_all(&root).unwrap();
    let system = dir.path().join("system");
    let of = |sequence| BackendId::new(BackendKind::CloudHypervisor, 7, sequence).unwrap();
    let [first, second] = [of(1), of(2)].map(|id| {
        let run_dir = RunDir::new(&system, id);
        run_dir.create(None).unwrap();
        make_display_dir(&root, &run_dir).unwrap();
        let mode = std::fs::metadata(own_display_dir(&root, id))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o7777, 0o711);
        // The run directory names a screen that is not there yet.
        assert!(!run_dir.framebuffer().exists());
        run_dir
    });
    std::fs::write(framebuffer(&root, first.backend_id()), b"pixels").unwrap();
    assert!(first.framebuffer().exists());
    // One ends with its VM, the other from the stock.
    first.remove().unwrap();
    assert!(!own_display_dir(&root, first.backend_id()).exists());
    assert!(own_display_dir(&root, second.backend_id()).exists());
    second.remove().unwrap();
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
}

#[test]
fn each_pointer_has_its_own_id_and_socket() {
    let desktop = DesktopDevices {
        framebuffer: "/d/a.fb".into(),
        framebuffer_bytes: 8 << 20,
        vmm_dir: "/r/vmm".into(),
    };
    let inputs = desktop.inputs();
    assert_eq!(
        serde_json::to_value(&inputs).unwrap(),
        serde_json::json!([
            {"id": "pointer0", "kind": "Tablet", "socket": "/r/vmm/tablet.sock"},
            {"id": "pointer1", "kind": "Mouse", "socket": "/r/vmm/mouse.sock"},
        ])
    );
    // A Unix socket's path has at most 107 bytes, the longest run directory's included.
    let longest = RunDir::new(Path::new("/var/lib/agentrun/run"), backend());
    for pointer in POINTERS {
        let path = longest.vmm_dir().join(pointer.socket);
        assert!(path.as_os_str().len() <= 107, "{}", path.display());
    }
}
