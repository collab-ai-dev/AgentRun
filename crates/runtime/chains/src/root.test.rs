use std::fs;

use super::*;

#[test]
fn a_delta_root_has_its_directories_and_their_modes() {
    let dir = tempfile::tempdir().unwrap();
    let data = DataDirectory::open(&dir.path().join("data")).unwrap();
    let root = data.delta_root().unwrap();
    assert_eq!(root.path(), dir.path().join("data/deltas"));
    for (name, mode) in [
        (".", 0o711),
        ("vms", 0o711),
        ("holds", 0o700),
        ("pins", 0o700),
        ("merging", 0o700),
    ] {
        let meta = fs::metadata(root.path().join(name)).unwrap();
        assert!(meta.is_dir());
        assert_eq!(meta.permissions().mode() & 0o777, mode, "{name}");
    }
    assert!(data.retained_bases().unwrap().is_dir());
    let flat = data.flat_memory().unwrap();
    assert_eq!(flat, dir.path().join("data/flat-memory"));
    assert_eq!(
        fs::metadata(&flat).unwrap().permissions().mode() & 0o777,
        0o755
    );
    assert_eq!(data.flat_memory().unwrap(), flat);
    // Opening again finds what exists, and mends the modes that others could list by.
    for shared in [root.path().to_path_buf(), root.vms()] {
        fs::set_permissions(&shared, fs::Permissions::from_mode(0o755)).unwrap();
        data.delta_root().unwrap();
        let mode = fs::metadata(&shared).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o711, "{}", shared.display());
    }
    let again = data.delta_root().unwrap();
    assert_eq!(again, root);
    let vm = root.vm("vm-1").unwrap();
    assert_eq!(vm.path(), root.vms().join("vm-1"));
    assert!(root.vm("../escape").is_err());
    fs::write(vm.file("drive-0.cow"), b"x").unwrap();
    vm.remove().unwrap();
    assert!(!root.vms().join("vm-1").exists());
}

#[test]
fn a_symlink_is_replaced_whole() {
    let dir = tempfile::tempdir().unwrap();
    let link = dir.path().join("drive");
    point_symlink(&link, Path::new("a")).unwrap();
    assert_eq!(fs::read_link(&link).unwrap(), Path::new("a"));
    point_symlink(&link, Path::new("b")).unwrap();
    assert_eq!(fs::read_link(&link).unwrap(), Path::new("b"));
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn a_link_of_the_same_file_is_made_once() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a");
    fs::write(&a, b"x").unwrap();
    let b = dir.path().join("b");
    link_once(&a, &b).unwrap();
    link_once(&a, &b).unwrap();
    assert_eq!(identity(&a).unwrap(), identity(&b).unwrap());
    let c = dir.path().join("c");
    fs::write(&c, b"y").unwrap();
    assert!(link_once(&a, &c).is_err());
    remove_name(&c).unwrap();
    remove_name(&c).unwrap();
    make_read_only(&a).unwrap();
    assert_eq!(
        fs::metadata(&a).unwrap().permissions().mode() & 0o777,
        0o440
    );
}
