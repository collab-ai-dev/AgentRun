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

/// The store at revision 6, which answers whoever names that revision that nothing changed.
fn at_revision_six(asked: Arc<parking_lot::Mutex<Vec<Option<String>>>>) -> axum::Router {
    axum::Router::new().fallback(move |headers: http::HeaderMap| {
        let tag = headers.get(header::IF_NONE_MATCH);
        let tag = tag.map(|tag| tag.to_str().unwrap().to_owned());
        asked.lock().push(tag.clone());
        let status = match tag.as_deref() {
            Some("\"e.6\"") => StatusCode::NOT_MODIFIED,
            _ => StatusCode::OK,
        };
        let body = serde_json::to_vec(&snapshot(6, vec![])).unwrap();
        let body = if status == StatusCode::OK {
            body
        } else {
            Vec::new()
        };
        std::future::ready((status, [(TEMPLATE_GENERATION, "e.9")], body))
    })
}

/// A poll names what it holds, so an answer that nothing changed is about that, and it says all
/// the same how far the templates are.
#[tokio::test]
async fn a_poll_names_the_revision_it_holds() {
    use agentrun_internal_api::feed::FeedMark;

    let peers = crate::transport::RouterTransport::new();
    let asked = Arc::default();
    peers.serve(STORE, at_revision_six(Arc::clone(&asked)));
    let token = Arc::from("store-token-0123456789");
    let store = StoreClient::new(Arc::new(peers.clone()), STORE, token);
    let held = |revision| FeedMark::new("e", revision);

    assert!(
        store
            .policy_snapshot(Some(&held(6)))
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(*store.template_generation().borrow(), held(9));
    for older in [Some(held(5)), None] {
        let whole = store.policy_snapshot(older.as_ref()).await.unwrap();
        assert_eq!(whole.unwrap().revision, 6, "{older:?}");
    }
    let named = [Some("\"e.6\"".to_owned()), Some("\"e.5\"".to_owned()), None];
    assert_eq!(*asked.lock(), named);

    // That nothing changed is no word to a reader that holds nothing, nor is silence to any.
    let nothing = || std::future::ready(StatusCode::NOT_MODIFIED);
    peers.serve(STORE, axum::Router::new().fallback(nothing));
    store.policy_snapshot(None).await.unwrap_err();
    peers.remove(STORE);
    let away = store.policy_snapshot(Some(&held(6))).await.unwrap_err();
    assert!(away.is_unreachable());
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

/// What stands between the two may answer in the peer's place: only the contract's own error body
/// is the peer's word, whatever the status says.
#[test]
fn only_a_whole_error_body_is_a_peer_s_refusal() {
    let answer = |status: u16, body: &[u8]| {
        let reply = PeerReply {
            status: http::StatusCode::from_u16(status).unwrap(),
            headers: http::HeaderMap::new(),
            body: body.to_vec().into(),
        };
        refusal_of(Peer::Store, &reply)
    };
    let id = "0190f1e2d3c47a5b8c6d00000001b13f";
    let whole = json!({
        "code": "attempt_cancelled", "message": "deleted", "retryable": false, "request_id": id
    });
    let refused = answer(409, whole.to_string().as_bytes());
    assert!(!refused.is_unreachable());
    assert_eq!(
        refused.peer_code(),
        Some(agentrun_internal_api::models::InternalErrorCode::AttemptCancelled)
    );

    let without = |field: &str| {
        let mut body = whole.clone();
        body.as_object_mut().unwrap().remove(field);
        body.to_string()
    };
    let with = |field: &str, value: serde_json::Value| {
        let mut body = whole.clone();
        body[field] = value;
        body.to_string()
    };
    for body in [
        String::new(),
        "<html><body><h1>502 Bad Gateway</h1></body></html>".to_owned(),
        "not found".to_owned(),
        "{}".to_owned(),
        "null".to_owned(),
        "[]".to_owned(),
        without("code"),
        without("message"),
        without("retryable"),
        without("request_id"),
        with("code", json!("no_such_code")),
        // A public error, as a gateway of the tenants' side answers it.
        with("sandbox_ids", json!([])),
        format!("{whole} and more"),
    ] {
        for status in [404, 409, 502] {
            let read = answer(status, body.as_bytes());
            assert!(read.is_unreachable(), "{status} {body}: {read}");
        }
    }
    let mut broken = whole.to_string().into_bytes();
    let at = broken.windows(7).position(|w| w == b"deleted").unwrap();
    broken[at] = 0xff;
    assert!(answer(404, &broken).is_unreachable());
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
