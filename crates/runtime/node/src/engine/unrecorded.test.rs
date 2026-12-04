use agentrun_identity::{OperationId, Uuid};

use super::*;
use crate::testing::sandbox;

#[test]
fn a_kill_is_remembered_listed_and_forgotten() {
    let dir = tempfile::tempdir().unwrap();
    let kills_dir = dir.path().join("unrecorded-kills");
    let (kills, found) = UnrecordedKills::open(&kills_dir).unwrap();
    assert!(found.is_empty());
    let kill = UnrecordedKill {
        sandbox_id: sandbox(),
        operation_id: OperationId::from_uuid(Uuid::now_v7()),
        request: "digest".into(),
    };
    kills.remember(&kill).unwrap();
    assert_eq!(kills.list().unwrap(), vec![kill.clone()]);
    let (_, reopened) = UnrecordedKills::open(&kills_dir).unwrap();
    assert_eq!(reopened, vec![kill.clone()]);
    kills.forget(&kill.sandbox_id).unwrap();
    kills.forget(&kill.sandbox_id).unwrap();
    assert!(kills.list().unwrap().is_empty());
}

#[test]
fn the_open_removes_staged_entries_and_keeps_unreadable_ones() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path()).unwrap();
    std::fs::write(dir.path().join("x.staged"), b"half").unwrap();
    std::fs::write(dir.path().join("y.json"), b"not json").unwrap();
    let (_, found) = UnrecordedKills::open(dir.path()).unwrap();
    assert!(found.is_empty());
    assert!(!dir.path().join("x.staged").exists());
    assert!(
        dir.path().join("y.json").exists(),
        "an unreadable entry is kept"
    );
}
