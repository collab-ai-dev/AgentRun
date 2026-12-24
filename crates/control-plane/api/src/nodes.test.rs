use std::sync::Arc;

use super::*;
use crate::testkit::{Scripted, node_record, record};

fn admissions() -> NodeAdmissions {
    let mut admissions = NodeAdmissions::new();
    admissions.admit(
        NodeId::parse("nodea").unwrap(),
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        Arc::from("control-token-a-0123456789"),
    );
    admissions
}

#[test]
fn deadlines_follow_their_class() {
    assert_eq!(
        pause_deadline(None),
        VM_WORK + DEFAULT_HOOK_WAIT + Duration::from_secs(10)
    );
    assert_eq!(
        pause_deadline(Some(1_000)),
        VM_WORK + Duration::from_secs(11)
    );
    assert_eq!(
        RESUME_RESTARTING,
        Duration::from_millis(180_000 + 1_860_000)
    );
    assert_eq!(origin_of("http://x:1/"), "http://x:1");
}

#[tokio::test]
async fn a_verb_reads_the_node_s_replay_and_refusal() {
    let scripted = Arc::new(Scripted::default());
    let client = NodeClient::new(scripted.clone(), Arc::new(admissions()));
    let entry = NodeEntry::of_record(&node_record(
        "nodea",
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        "node0001",
        "http://nodea",
    ))
    .unwrap();
    let id = "ar1-tenant01-0000000000000000000000001-node0001";
    let body = serde_json::to_value(record(
        id,
        "nodea",
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
    ))
    .unwrap();
    let path = InternalPath::new("/internal/v1/sandboxes")
        .segment(id)
        .verb("touch");
    scripted.answer_with(
        "http://nodea",
        "POST",
        path.as_str(),
        200,
        body,
        &[("idempotency-replayed", "true")],
    );
    let answer = client
        .verb::<agentrun_internal_api::models::NodeSandboxRecord>(
            &entry,
            Method::POST,
            &path,
            Some(b"{}".to_vec()),
            FAST,
        )
        .await
        .unwrap();
    assert!(answer.replayed);
    assert_eq!(answer.body.sandbox_id, id);
    scripted.refuse(
        "http://nodea",
        "POST",
        path.as_str(),
        409,
        "idempotency_conflict",
        false,
    );
    let refused = client
        .verb::<agentrun_internal_api::models::NodeSandboxRecord>(
            &entry,
            Method::POST,
            &path,
            None,
            FAST,
        )
        .await
        .unwrap_err();
    assert_eq!(
        refused.peer_code(),
        Some(agentrun_internal_api::models::InternalErrorCode::IdempotencyConflict)
    );
    let unadmitted = NodeEntry {
        instance: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(99)),
        ..entry
    };
    let refused = client
        .verb::<agentrun_internal_api::models::NodeSandboxRecord>(
            &unadmitted,
            Method::GET,
            &InternalPath::new("/"),
            None,
            FAST,
        )
        .await
        .unwrap_err();
    assert!(refused.is_unreachable());
}
