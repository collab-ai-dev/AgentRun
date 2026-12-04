#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::os::unix::fs::{FileTypeExt, symlink};
use std::path::PathBuf;

use super::{repoint, served_aliases};

/// A block device node of this host, if it has one.
fn some_block_device() -> Option<PathBuf> {
    fs::read_dir("/dev")
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .find(|path| {
            fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_block_device())
        })
}

#[test]
fn only_an_alias_of_a_block_device_is_a_served_device() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("drive-1.writer"), b"").unwrap();
    symlink(
        dir.path().join("drive-1.writer"),
        dir.path().join("drive-1.base"),
    )
    .unwrap();
    symlink("/nowhere", dir.path().join("drive-3.device")).unwrap();
    // A host without a block device node still checks that nothing else is taken.
    let Some(device) = some_block_device() else {
        assert!(served_aliases(dir.path()).is_empty());
        return;
    };
    symlink(&device, dir.path().join("drive-2.device")).unwrap();
    assert_eq!(
        served_aliases(dir.path()),
        vec![dir.path().join("drive-2.device")]
    );
}

#[test]
fn a_repointed_alias_names_the_run_s_node_and_leaves_nothing_staged() {
    let dir = tempfile::tempdir().unwrap();
    let alias = dir.path().join("drive-2.device");
    symlink("/dev/old", &alias).unwrap();
    let node = dir.path().join("run").join("drive-2.device");
    repoint(&alias, &node).unwrap();
    assert_eq!(fs::read_link(&alias).unwrap(), node);
    let names: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    assert_eq!(names, vec![std::ffi::OsString::from("drive-2.device")]);
}
