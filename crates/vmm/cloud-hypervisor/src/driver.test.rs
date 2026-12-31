use agentrun_vmm_ir::VmDescription;
use agentrun_vmm_ir::test_support::linux_spec;

use super::*;

#[test]
fn the_delta_directory_is_the_root_writers() {
    let description = VmDescription::new(linux_spec("/d/vms/x").unwrap()).unwrap();
    assert_eq!(delta_dir_of(&description), Some(PathBuf::from("/d/vms/x")));
}

#[test]
fn the_stock_has_one_shape() {
    assert_eq!(STOCK_SHAPE.as_str(), "isolated");
    assert_eq!(OWNER_MANIFEST_VERSION, 9);
}

#[test]
fn a_chain_s_writers_go_to_the_vmm_and_its_sealed_deltas_to_every_vmm_s_group() {
    let dir = tempfile::tempdir().unwrap();
    // The files are named by their canonical paths (the temporary directory is a link on macOS).
    let chain = std::fs::canonicalize(dir.path()).unwrap().join("vms/x");
    std::fs::create_dir_all(&chain).unwrap();
    std::fs::write(chain.join("drive-0.cow"), b"writer").unwrap();
    std::fs::write(chain.join("cp-1.d0.cow"), b"sealed").unwrap();
    std::os::unix::fs::symlink("/nowhere", chain.join("drive-0.base")).unwrap();
    let description =
        VmDescription::new(linux_spec(&chain.display().to_string()).unwrap()).unwrap();
    let (writers, sealed) = chain_files(&description);
    assert_eq!(writers, vec![chain.join("drive-0.cow")]);
    assert_eq!(sealed, vec![chain.join("cp-1.d0.cow")]);
}

#[test]
fn an_ended_start_names_its_cause_s_own_reason() {
    // A host call's error leaves its reason to its source: the message keeps it.
    let cause = DriverError::io(
        "the staged checkpoint",
        Disposition::NotApplied,
        io::Error::new(
            io::ErrorKind::PermissionDenied,
            "state.json: Permission denied",
        ),
    );
    assert_eq!(
        with_causes(&cause),
        "the staged checkpoint failed (not_applied): state.json: Permission denied"
    );
    // An error with no source is its own message.
    let alone = DriverError::failed("restore", Disposition::NotApplied, "no memory");
    assert_eq!(with_causes(&alone), alone.to_string());
}

/// Linux alone: the file is made with the calls a jailed VMM's display needs, and a macOS guest's
/// VMM runs nowhere else.
#[cfg(target_os = "linux")]
#[test]
fn a_macos_guest_s_framebuffer_is_made_at_its_size_and_removed_at_its_exit() {
    use std::os::unix::fs::MetadataExt as _;
    let dir = tempfile::tempdir().unwrap();
    let display = dir.path().join("display");
    std::fs::create_dir_all(&display).unwrap();
    let id = BackendId::new(BackendKind::CloudHypervisor, 0x1f, 3).unwrap();
    let run_dir = RunDir::new(&dir.path().join("sys"), id);
    run_dir.create(None).unwrap();
    make_display_dir(&display, &run_dir).unwrap();
    let path = framebuffer(&display, id);
    // A file an earlier attempt of the same VMM left, of another size, is made again.
    std::fs::write(&path, b"stale").unwrap();
    for _ in 0..2 {
        make_framebuffer(&path, 1 << 20, None).unwrap();
        let meta = std::fs::metadata(&path).unwrap();
        assert!(meta.is_file());
        assert_eq!(meta.len(), 1 << 20);
        assert_eq!(meta.mode() & 0o777, 0o660);
        // The run directory names it, where the node finds the screen.
        assert_eq!(
            std::fs::metadata(run_dir.framebuffer()).unwrap().ino(),
            meta.ino()
        );
    }
    // The VMM's exit releases its run directory, and the framebuffer with it.
    run_dir.remove().unwrap();
    assert!(!path.parent().unwrap().exists());
    assert!(display.exists());
    assert!(!run_dir.path().exists());
}

#[cfg(not(target_os = "linux"))]
#[test]
fn a_desktop_guest_s_framebuffer_is_refused_off_linux() {
    let error = make_framebuffer(Path::new("/nowhere/x.fb"), 1 << 20, None).unwrap_err();
    assert!(matches!(error, DriverError::Unsupported { .. }), "{error}");
}
