use std::time::Duration;

use agentrun_api::models::{CreateSandboxRequest, PatchSandboxRequest};
use agentrun_error::{OperationKind, PublicCode};
use axum::body::{Bytes, to_bytes};
use axum::http::{StatusCode, header};
use axum::response::IntoResponse;

use super::*;

async fn body(response: axum::response::Response) -> serde_json::Value {
    let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[tokio::test]
async fn an_error_answers_the_public_body_with_the_request_id() {
    let id = agentrun_identity::RequestId::new_v7();
    let response = agentrun_telemetry::with_request_id(id, async {
        error_response(
            &ApiError::refused(PublicCode::NotFound, "no such sandbox"),
            OperationKind::Other,
        )
    })
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(response.headers().get(header::RETRY_AFTER).is_none());
    let body = body(response).await;
    assert_eq!(body["code"], "not_found");
    assert_eq!(body["message"], "no such sandbox");
    assert_eq!(body["retryable"], false);
    assert_eq!(body["request_id"], id.to_string());
    assert!(body.get("sandbox_ids").is_none());
}

#[tokio::test]
async fn a_retryable_429_or_503_carries_retry_after() {
    let response = error_response(
        &ApiError::refused(PublicCode::RateLimited, "slow down")
            .with_retry_after(Duration::from_millis(2_500)),
        OperationKind::Other,
    );
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(response.headers()[header::RETRY_AFTER], "3");
    let body = body(response).await;
    assert_eq!(body["retry_after_ms"], 3_000);
    let response = error_response(
        &ApiError::refused(PublicCode::OwnerUnavailable, "later"),
        OperationKind::Other,
    );
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()[header::RETRY_AFTER], "1");
}

#[tokio::test]
async fn the_time_of_the_last_replica_is_in_the_body_where_it_is_known() {
    let silent = || ApiError::refused(PublicCode::OwnerUnavailable, "later");
    let known = silent().with_replicated_at(1_700_000_000_123);
    // Another request that waited for the same question is told the same.
    for error in [known.for_another(), known] {
        let body = body(error_response(&error, OperationKind::Other)).await;
        assert_eq!(body["replicated_at_ms"], 1_700_000_000_123_u64);
    }
    let body = body(error_response(&silent(), OperationKind::Other)).await;
    assert!(body.get("replicated_at_ms").is_none(), "{body}");
}

/// Whatever the code: the header stands where a client is told to come back, and nowhere else, and
/// the body says the same.
#[tokio::test]
async fn every_code_says_when_to_come_back_or_that_it_is_of_no_use() {
    let mut told_to_wait = 0;
    for code in PublicCode::ALL {
        for kind in [OperationKind::Create, OperationKind::Other] {
            let response = error_response(&ApiError::refused(*code, "words"), kind);
            let status = response.status();
            assert!(status.is_client_error() || status.is_server_error());
            let waits = matches!(status.as_u16(), 429 | 503);
            let told = response.headers().contains_key(header::RETRY_AFTER);
            assert_eq!(told, waits, "{code:?}: {status}");
            let body = body(response).await;
            assert_eq!(body["code"], code.as_str());
            assert_eq!(body["retry_after_ms"].is_u64(), told, "{body}");
            assert!(!told || body["retryable"] == true, "{body}");
            told_to_wait += usize::from(told);
        }
    }
    assert!(told_to_wait > 4, "{told_to_wait}");
}

/// A checkpoint that nobody prepared is not there however often it is asked for; one that no node
/// restores now may be restored later.
#[tokio::test]
async fn a_checkpoint_nobody_prepared_is_final_and_one_no_node_restores_is_not() {
    for (code, status, waits) in [
        (PublicCode::SnapshotNotReady, StatusCode::CONFLICT, false),
        (
            PublicCode::SnapshotNotRestorable,
            StatusCode::SERVICE_UNAVAILABLE,
            true,
        ),
    ] {
        let response = error_response(&ApiError::refused(code, "words"), OperationKind::Create);
        assert_eq!(response.status(), status, "{code:?}");
        let told = response.headers().contains_key(header::RETRY_AFTER);
        assert_eq!(told, waits, "{code:?}");
        assert_eq!(body(response).await["retryable"], waits, "{code:?}");
    }
}

#[tokio::test]
async fn a_failed_create_names_its_attempts() {
    let id = agentrun_identity::SandboxId::parse("ar1-tenant01-0000000000000000000000001-node0001")
        .unwrap();
    let response = error_response(
        &ApiError::refused(PublicCode::CreateOutcomeAmbiguous, "unknown")
            .with_sandbox_ids(vec![id]),
        OperationKind::Create,
    );
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let body = body(response).await;
    assert_eq!(body["code"], "create_outcome_ambiguous");
    assert_eq!(body["sandbox_ids"][0], id.to_string());
}

#[tokio::test]
async fn an_answer_carries_its_headers() {
    let response = Answer::json(StatusCode::CREATED, &serde_json::json!({"a": 1}))
        .unwrap()
        .replayed(true)
        .located("/v1/sandboxes/x")
        .into_response();
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(response.headers()[IDEMPOTENCY_REPLAYED], "true");
    assert_eq!(response.headers()[header::LOCATION], "/v1/sandboxes/x");
    assert_eq!(response.headers()[header::CONTENT_TYPE], "application/json");
}

#[test]
fn a_public_body_is_checked_against_its_schema() {
    let ok: PatchSandboxRequest = decode_public(Received::of(Bytes::from_static(
        b"{\"labels\":{\"a\":\"b\"}}",
    )))
    .unwrap();
    assert_eq!(ok.labels.unwrap()["a"], "b");
    let empty: PatchSandboxRequest = decode_public(Received::of(Bytes::new())).unwrap();
    assert!(empty.labels.is_none());
    let unknown =
        decode_public::<PatchSandboxRequest>(Received::of(Bytes::from_static(b"{\"nope\":1}")))
            .unwrap_err();
    assert_eq!(
        unknown.public_code(OperationKind::Other),
        PublicCode::InvalidRequest
    );
    let not_json =
        decode_public::<PatchSandboxRequest>(Received::of(Bytes::from_static(b"{"))).unwrap_err();
    assert_eq!(
        not_json.public_code(OperationKind::Other),
        PublicCode::InvalidRequest
    );
    let bad = decode_public::<CreateSandboxRequest>(Received::of(Bytes::from_static(
        b"{\"source\":{\"kind\":\"boot\",\"template\":\"\"}}",
    )))
    .unwrap_err();
    assert_eq!(
        bad.public_code(OperationKind::Create),
        PublicCode::InvalidRequest
    );
}

#[test]
fn same_shape_converts_twin_models() {
    let public = agentrun_api::models::PauseKind::FilesystemOnly;
    let internal: agentrun_internal_api::models::PauseKind = same_shape("kind", &public).unwrap();
    assert_eq!(
        internal,
        agentrun_internal_api::models::PauseKind::FilesystemOnly
    );
}

/// What a node says of one sandbox is never given out as another's.
#[test]
fn a_document_that_names_another_sandbox_is_no_answer() {
    let tenant = agentrun_identity::TenantId::parse("tenant01").unwrap();
    let tag = agentrun_identity::NodeTag::parse("node0001").unwrap();
    let [asked, other] = [1, 2].map(|n| SandboxId::new(tenant, n, tag));
    let document = |of: SandboxId| serde_json::json!({"sandbox_id": of, "value": 7});
    let read = |body| {
        let peer = Peer::Node("nodea".to_owned());
        document_of::<_, serde_json::Value>(peer, asked, &body)
    };
    assert_eq!(read(document(asked)).unwrap()["value"], 7);
    let error = read(document(other)).unwrap_err();
    assert_eq!(
        error.public_code(agentrun_error::OperationKind::Other),
        PublicCode::OwnerUnavailable
    );
}
