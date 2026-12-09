use std::fs;
use std::os::unix::fs::symlink;
use std::path::PathBuf;

use super::*;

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
fn only_a_link_to_a_block_device_is_a_served_alias() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("drive-1.writer"), b"").unwrap();
    symlink(
        dir.path().join("drive-1.writer"),
        dir.path().join("drive-1.base"),
    )
    .unwrap();
    symlink("/nowhere", dir.path().join("drive-3.device")).unwrap();
    fs::create_dir(dir.path().join("capture")).unwrap();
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
    // A directory that is not there serves nothing.
    assert!(served_aliases(&dir.path().join("none")).is_empty());
}

#[test]
fn a_file_is_no_device_to_make_a_node_of() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("memory-ranges");
    fs::write(&file, b"memory").unwrap();
    let node = dir.path().join("node");
    fs::write(&node, b"kept").unwrap();
    let error = make_device_node(&file, &node, Some(7)).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert!(error.to_string().contains("is no block device"), "{error}");
    // Nothing was replaced.
    assert_eq!(fs::read(&node).unwrap(), b"kept");
    // A device that is not there is none either.
    assert!(make_device_node(&dir.path().join("none"), &node, None).is_err());
    // An alias of a file stays as it is, and nothing is left staged.
    let alias = dir.path().join("drive-2.device");
    symlink(&file, &alias).unwrap();
    assert!(alias_as_node(&alias, |_| Ok(())).is_err());
    assert_eq!(fs::read_link(&alias).unwrap(), file);
    assert!(!dir.path().join(".drive-2.device.tmp").exists());
}

/// Linux alone makes block device nodes, and only user 0 may (`mknod`): elsewhere, or as
/// another user, the test returns once the node is refused.
#[cfg(target_os = "linux")]
#[test]
fn an_alias_becomes_a_shared_node_of_its_device_in_place() {
    let Some(device) = some_block_device() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let probe = dir.path().join("probe");
    match make_device_node(&device, &probe, None) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => return,
        Err(error) => panic!("{error}"),
    }
    let rdev = fs::metadata(&device).unwrap().rdev();
    let alias = dir.path().join("drive-2.device");
    symlink(&device, &alias).unwrap();
    give_served_devices(dir.path(), 7).unwrap();
    let meta = fs::symlink_metadata(&alias).unwrap();
    assert!(meta.file_type().is_block_device());
    assert_eq!(meta.rdev(), rdev);
    assert_eq!(meta.uid(), 0);
    assert_eq!(meta.gid(), 7);
    assert_eq!(meta.permissions().mode() & 0o777, NODE_MODE);
    // Nothing is left staged, and a node is no alias to make again.
    let mut names: Vec<_> = fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name())
        .collect();
    names.sort();
    assert_eq!(
        names,
        vec![
            std::ffi::OsString::from("drive-2.device"),
            std::ffi::OsString::from("probe")
        ]
    );
    assert!(served_aliases(dir.path()).is_empty());
    // A node of its own: read by the one group named, replacing what was there.
    let own = dir.path().join("memory-ranges");
    fs::write(&own, b"a link of the checkpoint's file").unwrap();
    make_device_node(&device, &own, Some(9)).unwrap();
    let meta = fs::symlink_metadata(&own).unwrap();
    assert!(meta.file_type().is_block_device());
    assert_eq!(meta.gid(), 9);
    assert_eq!(meta.permissions().mode() & 0o777, NODE_MODE);
}
