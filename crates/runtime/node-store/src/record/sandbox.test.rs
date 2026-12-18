use crate::examples::{self, Draw};
use crate::record::{NodeState, SandboxRecord, SandboxRole, StartKind};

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

#[test]
fn a_build_row_stores_its_role_and_a_tenant_s_row_stores_none() {
    let mut draw = Draw::new(13);
    let mut record = examples::row(&mut draw).record;
    let text = serde_json::to_string(&record).unwrap();
    assert!(
        !text.contains("\"role\""),
        "a tenant's row leaves the role out"
    );
    record.role = Some(SandboxRole::Build);
    let value = serde_json::to_value(&record).unwrap();
    assert_eq!(value["role"], "build");
    let back: SandboxRecord = serde_json::from_value(value).unwrap();
    assert_eq!(back.role, Some(SandboxRole::Build));
    assert!(serde_json::from_str::<SandboxRole>("\"recorder\"").is_err());
}

#[test]
fn a_row_keeps_its_class_and_limits_and_one_that_names_none_is_latency_sensitive_and_unlimited() {
    use agentrun_domain::{SandboxClass, SandboxLimits, TokenRate};

    let mut draw = Draw::new(14);
    let mut record = examples::row(&mut draw).record;
    let text = serde_json::to_string(&record).unwrap();
    assert!(!text.contains("\"class\"") && !text.contains("\"limits\""));
    assert_eq!(record.class(), SandboxClass::LatencySensitive);
    assert_eq!(record.limits(), SandboxLimits::UNLIMITED);
    let rate = TokenRate::new(Some(1 << 20), None, 2).unwrap();
    record.class = Some(SandboxClass::BestEffort);
    record.limits = Some(SandboxLimits::new(Some(rate), None));
    let value = serde_json::to_value(&record).unwrap();
    assert_eq!(value["class"], "best_effort");
    let back: SandboxRecord = serde_json::from_value(value).unwrap();
    assert_eq!(back.class(), SandboxClass::BestEffort);
    assert_eq!(back.limits(), SandboxLimits::new(Some(rate), None));
}

#[test]
fn a_row_s_debug_never_prints_its_sdk_daemon_s_credential() {
    const CREDENTIAL: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let mut draw = Draw::new(13);
    let mut row = examples::row(&mut draw);
    row.record.envd = crate::record::SecretSection::of(&serde_json::json!({
        "port": 49_983,
        "credential": CREDENTIAL,
        "phase": "ready",
    }))
    .unwrap();
    // Stored and read as any section.
    let text = serde_json::to_string(&row.record).unwrap();
    assert!(text.contains(CREDENTIAL));
    let back: SandboxRecord = serde_json::from_str(&text).unwrap();
    assert_eq!(back, row.record);
    let read: serde_json::Value = back.envd.as_ref().unwrap().decode().unwrap();
    assert_eq!(read["credential"], CREDENTIAL);
    // Never printed: not by the record, its draft or its entry.
    let entry = row.clone().into_entry(None);
    for printed in [
        format!("{:?}", row.record),
        format!("{row:?}"),
        format!("{entry:?}"),
        format!("{:#?}", back.envd),
    ] {
        assert!(!printed.contains(CREDENTIAL), "{printed}");
        assert!(printed.contains("SecretSection(..)"), "{printed}");
    }
}
