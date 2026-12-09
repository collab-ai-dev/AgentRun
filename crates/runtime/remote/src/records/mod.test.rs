use serde::{Deserialize, Serialize};

use super::{
    FileStamp, Loaded, RecordDir, RecordVersion, RecordWaker, load, remove, remove_dir, store,
};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Sample {
    #[serde(default)]
    version: RecordVersion,
    value: u32,
}

#[test]
fn a_record_round_trips_and_names_its_version() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.json");
    store(
        &path,
        &Sample {
            version: RecordVersion::CURRENT,
            value: 7,
        },
    )
    .unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        text.contains("\"version\":{\"major\":1,\"minor\":1}"),
        "{text}"
    );
    match load::<Sample>(&path) {
        Loaded::Record(sample) => assert_eq!(sample.value, 7),
        other => panic!("{other:?}"),
    }
    assert_eq!(
        std::fs::read_dir(dir.path()).unwrap().count(),
        1,
        "no temporary file is left"
    );
}

#[test]
fn a_later_minor_is_read_and_its_unknown_fields_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.json");
    std::fs::write(
        &path,
        br#"{"version":{"major":1,"minor":9},"value":3,"later":"ignored"}"#,
    )
    .unwrap();
    assert!(matches!(
        load::<Sample>(&path),
        Loaded::Record(Sample { value: 3, .. })
    ));
}

#[test]
fn another_major_is_kept_and_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.json");
    std::fs::write(&path, br#"{"version":{"major":2,"minor":0},"other":true}"#).unwrap();
    match load::<Sample>(&path) {
        Loaded::OtherMajor(version) => assert_eq!(version.major, 2),
        other => panic!("{other:?}"),
    }
    assert!(path.exists());
}

#[test]
fn an_unreadable_record_says_why_and_stays() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.json");
    std::fs::write(&path, b"{ not json").unwrap();
    assert!(matches!(load::<Sample>(&path), Loaded::Unreadable(_)));
    std::fs::write(&path, br#"{"value":3}"#).unwrap();
    assert!(matches!(load::<Sample>(&path), Loaded::Unreadable(_)));
    std::fs::write(&path, br#"{"version":{"major":1,"minor":0}}"#).unwrap();
    assert!(matches!(load::<Sample>(&path), Loaded::Unreadable(_)));
    assert!(path.exists());
    assert!(matches!(
        load::<Sample>(&dir.path().join("absent.json")),
        Loaded::Absent
    ));
}

#[test]
fn removes_are_idempotent() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sample.json");
    remove(&path).unwrap();
    std::fs::write(&path, b"{}").unwrap();
    remove(&path).unwrap();
    assert!(!path.exists());
    let sub = dir.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    std::fs::write(sub.join("a"), b"a").unwrap();
    remove_dir(&sub).unwrap();
    remove_dir(&sub).unwrap();
    assert!(!sub.exists());
}

#[tokio::test]
async fn each_publish_wakes_its_waiter_once() {
    let dir = tempfile::tempdir().unwrap();
    let (waker, mut wakes) = RecordWaker::new();
    let records = RecordDir::new(dir.path().to_path_buf(), waker.clone());
    records
        .publish(
            "a.json",
            &Sample {
                version: RecordVersion::CURRENT,
                value: 1,
            },
        )
        .unwrap();
    records
        .publish(
            "b.json",
            &Sample {
                version: RecordVersion::CURRENT,
                value: 2,
            },
        )
        .unwrap();
    records
        .write(
            "c.json",
            &Sample {
                version: RecordVersion::CURRENT,
                value: 3,
            },
        )
        .unwrap();
    assert_eq!(wakes.next().await, Some(2));
    let mut later = waker.subscribe();
    waker.wake();
    assert_eq!(later.next().await, Some(1));
    assert_eq!(wakes.next().await, Some(1));
    drop(records);
    drop(waker);
    drop(later);
    assert_eq!(wakes.next().await, None);
}

#[test]
fn a_rename_changes_a_file_stamp() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hints.json");
    assert_eq!(FileStamp::of(&path), FileStamp::default());
    store(&path, &serde_json::json!({"a": 1})).unwrap();
    let first = FileStamp::of(&path);
    assert_ne!(first, FileStamp::default());
    store(&path, &serde_json::json!({"a": 1})).unwrap();
    assert_ne!(FileStamp::of(&path), first, "a rename brings a new inode");
}
