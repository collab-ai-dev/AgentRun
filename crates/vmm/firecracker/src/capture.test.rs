use agentrun_vmm_ir::test_support::{linux_spec, resizable_spec};

use super::*;

#[test]
fn the_image_is_the_memory_ceiling() {
    let fixed = VmDescription::new(linux_spec("/d").unwrap()).unwrap();
    assert_eq!(image_bytes(&fixed), 2 << 30);
    let resizable = VmDescription::new(resizable_spec("/d").unwrap()).unwrap();
    assert_eq!(image_bytes(&resizable), 4 << 30);
}

#[test]
fn a_file_that_does_not_read_as_a_drive_is_no_raw_disk() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("drive");
    is_delta(&path).unwrap_err();
    std::fs::write(&path, vec![0; 8192]).unwrap();
    assert!(!is_delta(&path).unwrap());
    let mut damaged = b"ARCOW001".to_vec();
    damaged.resize(8192, 0);
    std::fs::write(&path, damaged).unwrap();
    let error = is_delta(&path).unwrap_err();
    assert!(error.to_string().contains("drive"), "{error}");
}

#[test]
fn an_empty_file_is_made_at_its_size() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("m");
    let file = create_empty(&path, 1 << 20).unwrap();
    assert_eq!(file.metadata().unwrap().len(), 1 << 20);
    assert!(create_empty(&path, 0).is_err());
}

#[test]
fn a_files_extents_are_image_offsets() {
    use std::os::unix::fs::FileExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("m");
    let file = create_empty(&path, 1 << 20).unwrap();
    file.write_all_at(&[1u8; 4096], 8192 + 4096).unwrap();
    let extents = file_extents(&path, 8192, (1 << 20) - 8192).unwrap();
    assert!(
        extents.iter().any(|r| r.start <= 4096 && r.end >= 8192),
        "{extents:?}"
    );
}

#[test]
fn a_layouts_slots_are_numbered_in_file_order() {
    let layout = MemoryLayout::derive(agentrun_vmm_ir::GuestArch::X86_64, 8192, 0, 4096).unwrap();
    let slots = layout_slots(&layout);
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[1].slot, 1);
    assert_eq!(slots[1].guest_address, 4 << 30);
}

#[test]
fn a_capture_lends_its_outputs_in_the_delta_directory_of_its_checkpoint_s_filesystem() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let delta = dir.path().join("deltas/vms/vm1");
    let checkpoint = dir.path().join("snapshots/c1");
    fs::create_dir_all(&delta).unwrap();
    fs::create_dir_all(&checkpoint).unwrap();
    let staging = staging_dir(Some(&delta), &checkpoint, "snapshot").unwrap();
    assert_eq!(staging, delta.join(CAPTURE_DIR));
    assert_eq!(
        fs::metadata(&staging).unwrap().permissions().mode() & 0o777,
        capture_dir::CAPTURE_DIR_MODE
    );
    // Found again at the next capture.
    assert_eq!(
        staging_dir(Some(&delta), &checkpoint, "snapshot").unwrap(),
        staging
    );
}

#[test]
fn a_checkpoint_on_another_filesystem_or_a_vm_with_no_delta_directory_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let delta = dir.path().join("deltas/vms/vm1");
    fs::create_dir_all(&delta).unwrap();
    // `/dev` is a filesystem of its own on Linux and macOS alike; it is only read.
    let error = staging_dir(Some(&delta), Path::new("/dev"), "snapshot").unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert!(
        error.to_string().contains("not on the filesystem"),
        "{error}"
    );
    let error = staging_dir(None, dir.path(), "snapshot").unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    let error = staging_dir(Some(&delta), &dir.path().join("missing"), "snapshot").unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
}
