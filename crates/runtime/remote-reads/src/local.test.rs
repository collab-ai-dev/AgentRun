use agentrun_identity::{CopyId, ObjectDigest, Uuid};

use super::*;

fn object(size: u64) -> ObjectRef {
    ObjectRef::new(ObjectName::Content(ObjectDigest::from_bytes([3; 32])), size)
}

#[test]
fn a_complete_object_is_read_by_extent() {
    let dir = tempfile::tempdir().unwrap();
    let o = object(10);
    std::fs::write(dir.path().join(o.name.to_string()), b"0123456789").unwrap();
    let store = CompleteDirectory::new(dir.path(), Naming::Name);
    let mut buf = [0u8; 4];
    assert!(store.read(&o, 3, &mut buf).unwrap());
    assert_eq!(&buf, b"3456");
    assert!(store.read(&o, 8, &mut buf).is_err(), "past the end");
}

#[test]
fn a_file_of_another_size_is_not_the_object() {
    let dir = tempfile::tempdir().unwrap();
    let o = object(11);
    std::fs::write(dir.path().join(o.name.to_string()), b"0123456789").unwrap();
    let store = CompleteDirectory::new(dir.path(), Naming::Name);
    let mut buf = [0u8; 1];
    assert!(!store.read(&o, 0, &mut buf).unwrap());
}

#[test]
fn an_absent_object_is_remembered_for_half_a_second() {
    let dir = tempfile::tempdir().unwrap();
    let o = object(3);
    let store = CompleteDirectory::new(dir.path(), Naming::Name);
    let mut buf = [0u8; 3];
    assert!(!store.read(&o, 0, &mut buf).unwrap());
    std::fs::write(dir.path().join(o.name.to_string()), b"abc").unwrap();
    // Still remembered absent: no open.
    assert!(!store.read(&o, 0, &mut buf).unwrap());
    std::thread::sleep(ABSENT_MEMORY);
    assert!(store.read(&o, 0, &mut buf).unwrap());
    assert_eq!(&buf, b"abc");
}

#[test]
fn a_filesystem_origin_is_read_by_the_copy_a_root_names() {
    let dir = tempfile::tempdir().unwrap();
    let copy = CopyId::from_uuid(Uuid::now_v7());
    let o = object(2).with_copy(copy);
    std::fs::create_dir_all(dir.path().join("objects")).unwrap();
    std::fs::write(
        dir.path()
            .join("objects")
            .join(format!("{}.{copy}", o.name)),
        b"hi",
    )
    .unwrap();
    let store = CompleteDirectory::new(dir.path(), Naming::OriginCopy);
    let mut buf = [0u8; 2];
    assert!(store.read(&o, 0, &mut buf).unwrap());
    assert_eq!(&buf, b"hi");
    // With no known copy it is not here.
    assert!(!store.read(&object(2), 0, &mut buf).unwrap());
    store.close_all();
}

#[test]
fn a_store_knows_now_only_what_it_opened_or_found_absent() {
    let dir = tempfile::tempdir().unwrap();
    let held = object(4);
    let absent = ObjectRef::new(ObjectName::Content(ObjectDigest::from_bytes([4; 32])), 4);
    std::fs::write(dir.path().join(held.name.to_string()), b"abcd").unwrap();
    let store = CompleteDirectory::new(dir.path(), Naming::Name);
    assert_eq!(store.known_now(&held), None, "nothing is opened to tell");
    assert_eq!(store.known_now(&absent), None);
    assert!(store.holds(&held));
    assert!(!store.holds(&absent));
    assert_eq!(store.known_now(&held), Some(true));
    assert_eq!(store.known_now(&absent), Some(false));
    std::thread::sleep(ABSENT_MEMORY);
    assert_eq!(
        store.known_now(&absent),
        None,
        "an absence is remembered 500 ms"
    );
    // A store that cannot name an object knows it does not hold it.
    let origin = CompleteDirectory::new(dir.path(), Naming::OriginCopy);
    assert_eq!(origin.known_now(&held), Some(false));
}
