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

#[cfg(target_os = "linux")]
fn descriptors_of(path: &std::path::Path) -> usize {
    // Only Linux lists a process's descriptors with what each names.
    (std::fs::read_dir("/proc/self/fd").unwrap())
        .filter_map(|fd| std::fs::read_link(fd.ok()?.path()).ok())
        .filter(|named| named == path)
        .count()
}

#[test]
fn readers_of_one_directory_share_an_open_file_until_the_last_goes() {
    let dir = tempfile::tempdir().unwrap();
    let o = object(3);
    let path = dir.path().join(o.name.to_string());
    std::fs::write(&path, b"abc").unwrap();
    let first = CompleteDirectory::new(dir.path(), Naming::Name);
    let others: Vec<_> = (0..20).map(|_| first.beside()).collect();
    let mut buf = [0u8; 3];
    for reader in others.iter().chain([&first]) {
        assert!(reader.read(&o, 0, &mut buf).unwrap());
    }
    #[cfg(target_os = "linux")]
    assert_eq!(descriptors_of(&path), 1);
    // A file put in its place is another one: who has the first open goes on with it.
    std::fs::remove_file(&path).unwrap();
    std::fs::write(&path, b"xyz").unwrap();
    assert!(others[0].read(&o, 0, &mut buf).unwrap());
    assert_eq!(&buf, b"abc");
    // Its read failed for one reader: that one passes it over, and a later one opens it anew.
    others[0].retire(&o);
    assert!(!others[0].read(&o, 0, &mut buf).unwrap());
    let later = first.beside();
    assert!(later.read(&o, 0, &mut buf).unwrap());
    assert_eq!(&buf, b"xyz");
    assert!(others[1].read(&o, 0, &mut buf).unwrap());
    assert_eq!(&buf, b"abc");
    // The last reader's end closes the file: nothing of the table holds it.
    drop((first, others, later));
    #[cfg(target_os = "linux")]
    assert_eq!(descriptors_of(&path), 0);
}

#[test]
fn readers_of_one_directory_share_what_was_found_absent_and_for_no_longer() {
    let dir = tempfile::tempdir().unwrap();
    let o = object(3);
    let first = CompleteDirectory::new(dir.path(), Naming::Name);
    assert!(!first.holds(&o));
    std::fs::write(dir.path().join(o.name.to_string()), b"abc").unwrap();
    std::thread::sleep(ABSENT_MEMORY / 2);
    let second = first.beside();
    assert!(!second.holds(&o), "the first looked a moment ago");
    std::thread::sleep(ABSENT_MEMORY / 2);
    assert!(second.holds(&o), "counted from the first's look");
}

#[test]
fn a_table_of_looks_drops_those_that_say_nothing_any_more() {
    let dir = tempfile::tempdir().unwrap();
    let store = CompleteDirectory::new(dir.path(), Naming::Name);
    let named = |n: u32| {
        let mut digest = [0u8; 32];
        digest[..4].copy_from_slice(&n.to_le_bytes());
        ObjectRef::new(ObjectName::Content(ObjectDigest::from_bytes(digest)), 1)
    };
    for n in 0..LOOKS_KEPT as u32 - 1 {
        assert!(!store.holds(&named(n)));
    }
    std::thread::sleep(ABSENT_MEMORY);
    assert!(!store.holds(&named(u32::MAX)));
    assert_eq!(store.shared.looks.lock().looks.len(), 1);
}

#[test]
fn an_open_object_is_locked_against_its_eviction_until_its_reader_lets_go() {
    use rustix::fs::{FlockOperation, flock};
    let dir = tempfile::tempdir().unwrap();
    let o = object(3);
    let path = dir.path().join(o.name.to_string());
    std::fs::write(&path, b"abc").unwrap();
    let store = CompleteDirectory::new(dir.path(), Naming::Name);
    let evictor = File::open(&path).unwrap();
    let evicts = || flock(&evictor, FlockOperation::NonBlockingLockExclusive).is_ok();
    assert!(store.holds(&o));
    assert!(!evicts(), "a reader has it open");
    assert_eq!(store.known_files(), 1);
    store.close_all();
    assert_eq!(store.known_files(), 0);
    assert!(evicts());
    // One under eviction is read while it stands, and is absent once it is gone.
    assert!(store.beside().holds(&o));
    std::fs::remove_file(&path).unwrap();
    assert!(!store.beside().holds(&o));
}

#[test]
fn a_readers_first_use_stamps_an_old_object() {
    use std::fs::FileTimes;
    use std::time::SystemTime;
    let dir = tempfile::tempdir().unwrap();
    let o = object(3);
    let path = dir.path().join(o.name.to_string());
    std::fs::write(&path, b"abc").unwrap();
    let old = SystemTime::now() - Duration::from_secs(100_000);
    let times = FileTimes::new().set_accessed(old).set_modified(old);
    let file = File::options().write(true).open(&path).unwrap();
    file.set_times(times).unwrap();
    drop(file);
    assert!(CompleteDirectory::new(dir.path(), Naming::Name).holds(&o));
    let meta = std::fs::metadata(&path).unwrap();
    assert!(meta.accessed().unwrap() > old + Duration::from_secs(90_000));
    assert_eq!(meta.modified().unwrap(), old, "nothing was written");
}
