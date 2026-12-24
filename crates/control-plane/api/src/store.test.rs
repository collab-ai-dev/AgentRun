use std::sync::Arc;

use agentrun_error::{OperationKind, PublicCode};
use serde_json::json;

use super::*;
use crate::testkit::{Scripted, error_body, policy, snapshot};

const STORE: &str = "http://store";

fn client() -> (StoreClient, Arc<Scripted>) {
    let scripted = Arc::new(Scripted::default());
    (
        StoreClient::new(scripted.clone(), STORE, Arc::from("store-token-0123456789")),
        scripted,
    )
}

#[tokio::test]
async fn a_tenant_registers_and_its_policy_is_upserted() {
    let (store, scripted) = client();
    scripted.answer(
        STORE,
        "POST",
        "/internal/v1/tenants",
        201,
        json!({"tenant_id": "tenant01", "name": "acme", "created_at": 1}),
    );
    let record = store.register_tenant("acme").await.unwrap();
    assert_eq!(record.tenant_id, "tenant01");
    assert_eq!(
        scripted
            .last_body(STORE, "POST", "/internal/v1/tenants")
            .unwrap(),
        json!({"name": "acme"})
    );
    scripted.answer(
        STORE,
        "POST",
        "/internal/v1/tenants/policies",
        200,
        serde_json::to_value(policy("tenant01", 1, false)).unwrap(),
    );
    store
        .put_policy(&policy("tenant01", 1, false))
        .await
        .unwrap();
}

#[tokio::test]
async fn an_unmodified_snapshot_answers_none() {
    let (store, scripted) = client();
    let path = "/internal/v1/tenants/policies/snapshot";
    scripted.answer(
        STORE,
        "GET",
        path,
        200,
        serde_json::to_value(snapshot(4, vec![])).unwrap(),
    );
    assert_eq!(
        store.policy_snapshot(None).await.unwrap().unwrap().revision,
        4
    );
    scripted.answer(STORE, "GET", path, 304, json!(null));
    let held = agentrun_internal_api::feed::FeedMark::new("e", 4);
    assert!(store.policy_snapshot(Some(&held)).await.unwrap().is_none());
}

#[tokio::test]
async fn refusals_keep_their_code_and_wait() {
    let (store, scripted) = client();
    let path = "/internal/v1/anchors/ar1-tenant01-0000000000000000000000001-node0001";
    scripted.answer(STORE, "GET", path, 404, error_body("not_found"));
    let id = agentrun_identity::SandboxId::parse("ar1-tenant01-0000000000000000000000001-node0001")
        .unwrap();
    assert!(store.anchor(&id).await.unwrap().is_none());
    scripted.answer_with(
        STORE,
        "GET",
        path,
        503,
        json!({"code": "internal", "message": "busy", "retryable": true, "request_id": agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1))}),
        &[("retry-after", "7")],
    );
    let refused = store.anchor(&id).await.unwrap_err();
    assert!(refused.public_answer(OperationKind::Other).retryable);
    assert_eq!(
        agentrun_error::ErrorExt::retry_after(&refused),
        Some(std::time::Duration::from_secs(7))
    );
    scripted.answer(STORE, "GET", path, 500, json!("not an error body"));
    assert!(store.anchor(&id).await.unwrap_err().is_unreachable());
    // Another's 404, as of a proxy in front of the store, is no word of the sandbox: one that lives
    // must not be called absent.
    scripted.answer(STORE, "GET", path, 404, json!("404 page not found"));
    assert!(store.anchor(&id).await.unwrap_err().is_unreachable());
    scripted.answer(STORE, "GET", path, 200, json!({"state": "nonsense"}));
    assert!(store.anchor(&id).await.unwrap_err().is_unreachable());
}

#[tokio::test]
async fn a_created_operation_is_told_from_a_replay() {
    let (store, scripted) = client();
    let refusal = scripted.clone();
    refusal.refuse(
        STORE,
        "POST",
        "/internal/v1/operations",
        409,
        "idempotency_conflict",
        false,
    );
    let request = agentrun_internal_api::models::OperationCreateRequest {
        operation_id: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(3)),
        tenant_id: "tenant01".into(),
        idempotency_key: "k".into(),
        request_digest: format!("sha256:{}", "c".repeat(64)),
        sandbox_id: None,
        kind: agentrun_internal_api::models::OperationKind::Pause,
        requested_completion: agentrun_internal_api::models::RequestedCompletion::ArchiveCommitted,
        coordinator_plan: None,
        artifact_stage: None,
        children: Vec::new(),
        deadline: 1_800_000_000_000,
    };
    let refused = store.create_operation(&request).await.unwrap_err();
    assert_eq!(
        refused.public_code(OperationKind::Other),
        PublicCode::IdempotencyConflict
    );
}
