use std::os::unix::fs::{MetadataExt, PermissionsExt};

use super::*;
use crate::testing::node;

#[test]
fn a_record_name_sorts_as_its_number() {
    assert_eq!(record_name(7), "00000000000000000007.version");
    assert_eq!(sequence_of(&record_name(u64::MAX)), Some(u64::MAX));
    assert!(record_name(9) < record_name(10));
    for name in [
        "7.version",
        "0000000000000000000x.version",
        "given",
        "c0.d0.cow",
    ] {
        assert_eq!(sequence_of(name), None, "{name}");
    }
}

#[test]
fn a_store_is_a_private_directory_of_its_sandbox() {
    let node = node(4);
    let dir = VersionsDir::open(&node.root, "sbx").unwrap();
    assert_eq!(dir.path(), node.root.path().join("versions").join("sbx"));
    let mode = std::fs::metadata(dir.path()).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
    assert!(VersionsDir::open(&node.root, "../other").is_err());
    assert_eq!(VersionsDir::open(&node.root, "sbx").unwrap(), dir);
}

#[test]
fn records_are_listed_by_number_and_a_half_written_one_is_removed() {
    let node = node(4);
    let dir = VersionsDir::open(&node.root, "sbx").unwrap();
    dir.write_record(10, b"ten").unwrap();
    dir.write_record(9, b"nine").unwrap();
    std::fs::write(dir.file(&format!("{}.next", record_name(11))), b"half").unwrap();
    let records = dir.records().unwrap();
    assert_eq!(records, [(9, b"nine".to_vec()), (10, b"ten".to_vec())]);
    assert!(!dir.holds(&format!("{}.next", record_name(11))));
    dir.write_record(9, b"nine again").unwrap();
    dir.remove_record(10).unwrap();
    assert_eq!(dir.records().unwrap(), [(9, b"nine again".to_vec())]);
}

#[test]
fn a_number_is_never_given_twice() {
    let node = node(4);
    let dir = VersionsDir::open(&node.root, "sbx").unwrap();
    assert_eq!(dir.given(&[]).unwrap(), 0);
    dir.write_record(4, b"four").unwrap();
    let records = dir.records().unwrap();
    assert_eq!(dir.given(&records).unwrap(), 5);
    // The newest version is dropped: the number it had is written down first.
    dir.give(5).unwrap();
    dir.remove_record(4).unwrap();
    assert_eq!(dir.given(&dir.records().unwrap()).unwrap(), 5);
    // A lower number written later never lowers what the records say.
    dir.write_record(8, b"eight").unwrap();
    assert_eq!(dir.given(&dir.records().unwrap()).unwrap(), 9);
}

#[test]
fn a_delta_is_linked_once_and_leaves_by_a_rename() {
    let node = node(4);
    let (drive, names, _) = node.cuts("vm", 1);
    let dir = VersionsDir::open(&node.root, "sbx").unwrap();
    dir.link_delta(drive.vm().path(), &names[0]).unwrap();
    dir.link_delta(drive.vm().path(), &names[0]).unwrap();
    let meta = std::fs::metadata(dir.file(&names[0])).unwrap();
    assert_eq!(
        meta.ino(),
        std::fs::metadata(drive.vm().file(&names[0])).unwrap().ino()
    );
    assert_eq!(meta.permissions().mode() & 0o777, 0o440);
    let aside = dir.stage_removal(&node.root, &names[0]).unwrap().unwrap();
    assert!(!dir.holds(&names[0]));
    assert!(aside.starts_with(node.root.merging()));
    assert_eq!(std::fs::metadata(&aside).unwrap().ino(), meta.ino());
    assert_eq!(dir.stage_removal(&node.root, &names[0]).unwrap(), None);
}

#[test]
fn the_small_files_of_a_disk_are_written_whole() {
    let node = node(4);
    let dir = VersionsDir::open(&node.root, "sbx").unwrap();
    assert_eq!(dir.disk_id("data").unwrap(), None);
    dir.put_disk_id("data", b"{}").unwrap();
    assert_eq!(dir.disk_id("data").unwrap(), Some(b"{}".to_vec()));
    assert!(dir.inherited("root").unwrap().is_empty());
    dir.put_inherited("root", &[12, 99]).unwrap();
    assert_eq!(dir.inherited("root").unwrap(), [12, 99]);
    dir.put_inherited("root", &[99]).unwrap();
    assert_eq!(dir.inherited("root").unwrap(), [99]);
    assert_eq!(dir.names().unwrap(), ["data.id", "root.inherited"]);
    for disk in ["", "Data", "a/b", "disk0", "a-name-that-is-too-long"] {
        assert!(dir.put_disk_id(disk, b"{}").is_err(), "{disk}");
    }
}

#[test]
fn the_upload_directory_says_that_a_version_waits() {
    let node = node(4);
    let dir = VersionsDir::open(&node.root, "sbx").unwrap();
    assert!(!dir.uploading());
    let upload = dir.open_upload().unwrap();
    assert!(dir.uploading());
    std::fs::remove_dir(upload).unwrap();
    assert!(!dir.uploading());
}
