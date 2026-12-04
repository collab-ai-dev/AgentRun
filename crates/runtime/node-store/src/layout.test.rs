use std::path::Path;

use agentrun_identity::{InstanceId, Uuid};

use super::{
    Incarnation, IncarnationRead, LayoutState, check, read_incarnation, remove_incarnation,
    remove_shards, write_incarnation,
};
use crate::config::StoreIdentity;

fn identity(boot: &str) -> StoreIdentity {
    StoreIdentity {
        instance: InstanceId::from_uuid(Uuid::now_v7()),
        boot_id: boot.to_owned(),
    }
}

#[test]
fn an_empty_database_is_made_and_another_layout_is_refused() {
    let path = Path::new("/nowhere/node.sqlite");
    assert_eq!(check(path, 0, false, 1).unwrap(), LayoutState::Empty);
    assert_eq!(check(path, 7, false, 1).unwrap(), LayoutState::Empty);
    assert_eq!(check(path, 1, true, 1).unwrap(), LayoutState::Current);
    let error = check(path, 2, true, 1).unwrap_err();
    let text = error.to_string();
    assert!(text.contains("layout 2"), "{text}");
    assert!(text.contains("empty its system directory"), "{text}");
    // A populated database of number 0 is a database of another program: refused too.
    assert!(check(path, 0, true, 1).is_err());
}

#[test]
fn the_incarnation_file_round_trips_and_names_its_boot() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("incarnation");
    assert_eq!(read_incarnation(&path).unwrap(), IncarnationRead::Missing);

    let me = identity("boot-a");
    let incarnation = Incarnation {
        instance: me.instance,
        boot_id: me.boot_id.clone(),
        shards: 8,
    };
    write_incarnation(&path, &incarnation).unwrap();
    let IncarnationRead::Found(read) = read_incarnation(&path).unwrap() else {
        panic!("the file reads back");
    };
    assert_eq!(read, incarnation);
    assert!(read.belongs_to(&me));
    assert!(!read.belongs_to(&StoreIdentity {
        boot_id: "boot-b".to_owned(),
        ..me.clone()
    }));
    assert!(!read.belongs_to(&identity("boot-a")), "another instance");
    assert!(!dir.path().join("incarnation.tmp").exists());

    std::fs::write(&path, b"{\"instance\": 1}").unwrap();
    assert_eq!(
        read_incarnation(&path).unwrap(),
        IncarnationRead::Unreadable
    );
    remove_incarnation(&path).unwrap();
    assert_eq!(read_incarnation(&path).unwrap(), IncarnationRead::Missing);
    remove_incarnation(&path).unwrap();
}

#[test]
fn removing_shards_leaves_every_other_file() {
    let dir = tempfile::tempdir().unwrap();
    for name in [
        "live-0.sqlite",
        "live-0.sqlite-wal",
        "live-0.sqlite-shm",
        "live-7.sqlite",
        "incarnation",
        "notes.txt",
    ] {
        std::fs::write(dir.path().join(name), b"x").unwrap();
    }
    assert_eq!(remove_shards(dir.path()).unwrap(), 4);
    let mut left: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    assert_eq!(left, vec!["incarnation", "notes.txt"]);
    assert_eq!(remove_shards(&dir.path().join("absent")).unwrap(), 0);
}
