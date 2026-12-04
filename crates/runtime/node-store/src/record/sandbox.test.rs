use crate::examples::{self, Draw};
use crate::record::{NodeState, SandboxRecord, StartKind};

#[test]
fn a_record_round_trips_through_json() {
    let mut draw = Draw::new(11);
    for _ in 0..128 {
        let row = examples::row(&mut draw);
        let text = serde_json::to_string(&row.record).unwrap();
        let back: SandboxRecord = serde_json::from_str(&text).unwrap();
        assert_eq!(back, row.record);
    }
}

#[test]
fn a_row_draft_becomes_its_entry_and_back() {
    let mut draw = Draw::new(12);
    let sandbox = examples::sandbox(&mut draw);
    let draft = examples::row_of(&mut draw, sandbox, NodeState::Running);
    let entry = draft
        .clone()
        .into_entry(Some(agentrun_identity::RosterSequence(5)));
    assert_eq!(entry.seq, Some(agentrun_identity::RosterSequence(5)));
    assert_eq!(entry.to_draft(), draft);
    assert_eq!(
        entry.record.checkpoint(),
        entry.record.snapshot.as_ref().map(|s| &s.artifact_id)
    );
}

#[test]
fn enums_store_their_text() {
    assert_eq!(
        serde_json::to_string(&StartKind::Restore).unwrap(),
        "\"restore\""
    );
    assert!(serde_json::from_str::<StartKind>("\"Restore\"").is_err());
    assert_eq!(StartKind::parse("boot"), Some(StartKind::Boot));
    assert_eq!(StartKind::ALL.len(), 2);
}
