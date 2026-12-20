#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use super::local_files;

#[test]
fn a_memory_of_files_and_links_is_local_files() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("memory.base");
    std::fs::write(&base, b"").unwrap();
    let layer = dir.path().join("layer.m.cow");
    std::fs::write(&layer, b"").unwrap();
    let link = dir.path().join("part.link");
    std::os::unix::fs::symlink(&layer, &link).unwrap();
    assert!(local_files(&base, &[layer, link]));
}

#[test]
fn a_memory_whose_layer_is_gone_is_still_local_files() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("memory.base");
    std::fs::write(&base, b"").unwrap();
    assert!(local_files(&base, &[PathBuf::from("/nonexistent/part")]));
}

/// Linux alone: a block device node is looked for among a Linux host's usual ones. `/dev/null`
/// is a character device, never a block one, so it leaves a memory local files; a block device,
/// where the host has one of those listed, makes it a device's.
#[cfg(target_os = "linux")]
#[test]
fn a_block_device_layer_makes_a_memory_a_device_s() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().join("memory.base");
    std::fs::write(&base, b"").unwrap();
    assert!(local_files(&base, &[PathBuf::from("/dev/null")]));
    let Some(block) = [
        "/dev/loop0",
        "/dev/ram0",
        "/dev/sda",
        "/dev/vda",
        "/dev/nvme0n1",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|path| {
        use std::os::unix::fs::FileTypeExt as _;
        std::fs::metadata(path).is_ok_and(|meta| meta.file_type().is_block_device())
    }) else {
        return;
    };
    assert!(!local_files(&base, &[block]));
}
