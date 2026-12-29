use std::time::{Duration, SystemTime};

use super::*;
use crate::testing::node;

fn disk_base() -> DiskBase {
    DiskBase {
        base: BaseIdentity::File {
            bytes: 4096,
            modified_s: 1_700_000_000,
            modified_ns: 123_456_789,
        },
        name: "data.base".to_owned(),
        readers: 4001,
    }
}

#[test]
fn an_identity_reads_as_it_was_written() {
    for base in [
        disk_base().base,
        BaseIdentity::Image {
            digest: "sha256:ab".to_owned(),
            bytes: 1 << 30,
        },
        BaseIdentity::Device {
            content: "blake3:cd".to_owned(),
            bytes: 8192,
        },
        BaseIdentity::Holes { bytes: 1 << 20 },
    ] {
        let disk = DiskBase {
            base,
            ..disk_base()
        };
        assert_eq!(DiskBase::decode(&disk.encode().unwrap()).unwrap(), disk);
    }
}

#[test]
fn an_identity_with_a_field_nobody_knows_is_refused() {
    let text = br#"{"base":{"kind":"holes","bytes":4096},"name":"b","readers":1,"later":true}"#;
    let error = DiskBase::decode(text).unwrap_err();
    assert!(matches!(error, crate::ChainError::Record { .. }), "{error}");
    assert!(
        DiskBase::decode(br#"{"base":{"kind":"tape","bytes":1},"name":"b","readers":1}"#).is_err()
    );
    assert!(DiskBase::decode(b"").is_err());
}

#[test]
fn a_disk_on_another_base_is_refused() {
    let disk = disk_base();
    disk.check(&disk.base).unwrap();
    assert!(disk.check(&BaseIdentity::Holes { bytes: 4096 }).is_err());
    let other_time = BaseIdentity::File {
        bytes: 4096,
        modified_s: 1_700_000_000,
        modified_ns: 123_456_790,
    };
    assert!(disk.check(&other_time).is_err());
}

#[test]
fn a_base_built_again_at_its_path_is_another_base() {
    let node = node(4);
    let first = base_identity(&node.base).unwrap();
    assert_eq!(base_identity(&node.base).unwrap(), first);
    let bytes = std::fs::read(&node.base).unwrap();
    std::fs::remove_file(&node.base).unwrap();
    std::fs::write(&node.base, &bytes).unwrap();
    let file = std::fs::File::options()
        .write(true)
        .open(&node.base)
        .unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(3))
        .unwrap();
    assert_ne!(base_identity(&node.base).unwrap(), first);
}

#[test]
fn an_image_of_holes_is_the_same_base_whenever_it_was_made() {
    let dir = tempfile::tempdir().unwrap();
    let holes = |name: &str, bytes: u64| {
        let path = dir.path().join(name);
        std::fs::File::create(&path)
            .unwrap()
            .set_len(bytes)
            .unwrap();
        path
    };
    let first = base_identity(&holes("a", 1 << 20)).unwrap();
    assert_eq!(first, BaseIdentity::Holes { bytes: 1 << 20 });
    let later = holes("b", 1 << 20);
    std::fs::File::options()
        .write(true)
        .open(&later)
        .unwrap()
        .set_modified(SystemTime::now() + Duration::from_secs(3))
        .unwrap();
    assert_eq!(base_identity(&later).unwrap(), first);
    assert_ne!(base_identity(&holes("c", 1 << 21)).unwrap(), first);
}

#[test]
fn a_kept_base_is_a_link_that_outlives_the_cache() {
    let node = node(4);
    let dir = VersionsDir::open(&node.root, "sbx").unwrap();
    let before = base_identity(&node.base).unwrap();
    keep_base(&dir, "sbx", &node.base, "data.base").unwrap();
    keep_base(&dir, "sbx", &node.base, "data.base").unwrap();
    std::fs::remove_file(&node.base).unwrap();
    assert_eq!(base_identity(&dir.file("data.base")).unwrap(), before);
    assert!(keep_base(&dir, "sbx", &node.base, "../x").is_err());
}

#[test]
fn what_a_store_kept_on_another_disk_goes_with_it() {
    let node = node(4);
    let dir = VersionsDir::open(&node.root, "sbx").unwrap();
    // The layout a base on another file system gets: a link beside it, and its name in the store.
    let beside = held_beside(&node.base, "sbx").unwrap();
    assert_eq!(
        beside.file_name().unwrap().to_string_lossy(),
        "store-base.img.held-sbx"
    );
    std::fs::hard_link(&node.base, &beside).unwrap();
    std::os::unix::fs::symlink(&beside, dir.file("data.base")).unwrap();
    assert_eq!(
        base_identity(&dir.file("data.base")).unwrap(),
        base_identity(&node.base).unwrap()
    );
    drop_kept_bases(&dir).unwrap();
    assert!(!beside.exists());
    assert!(!dir.holds("data.base"));
    assert!(node.base.exists());
}

#[test]
fn a_base_named_through_a_link_is_kept_as_the_file_and_a_foreign_name_is_left() {
    let node = node(4);
    let dir = VersionsDir::open(&node.root, "sbx").unwrap();
    // A VM names its base by a symbolic link: the store keeps the file behind it.
    let named = node.base.with_file_name("vm-base");
    std::os::unix::fs::symlink(&node.base, &named).unwrap();
    keep_base(&dir, "sbx", &named, "data.base").unwrap();
    let kept = std::fs::symlink_metadata(dir.file("data.base")).unwrap();
    assert!(kept.file_type().is_file());
    // A symbolic link that no store made beside a base points at somebody else's file.
    std::os::unix::fs::symlink(&node.base, dir.file("root.base")).unwrap();
    drop_kept_bases(&dir).unwrap();
    assert!(
        node.base.exists(),
        "the node's base is no store's to remove"
    );
}
