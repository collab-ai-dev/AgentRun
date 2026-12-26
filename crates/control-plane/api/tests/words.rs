//! What a tenant reads of a refusal of the store or of a node: the words written for it, and no
//! others. A peer's message is for the operator: it may name a node, an address or a path.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;

use agentrun_error::PublicCode;
use agentrun_internal_api::validate;
use axum::Router;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::IntoResponse;
use parking_lot::Mutex;
use serde_json::{Value, json};
use support::contract::{filled, operations, sample_body};
use support::*;

/// What a peer writes for its operator.
const MARKER: &str = "nodea at 10.0.0.7 cannot open /var/lib/agentrun/vms";

/// What every peer of the cell answers a call with whose path holds the text, once it is set.
type Refusal = Arc<Mutex<Option<(&'static str, StatusCode, Value)>>>;

fn refusing(router: Router, refusal: &Refusal) -> Router {
    let refusal = Arc::clone(refusal);
    router.layer(axum::middleware::from_fn(
        move |request: Request, next: Next| {
            let refused = refusal.lock().clone();
            let refused = refused.filter(|(at, _, _)| request.uri().path().contains(at));
            async move {
                match refused {
                    Some((_, status, body)) => (status, axum::Json(body)).into_response(),
                    None => next.run(request).await,
                }
            }
        },
    ))
}

async fn refusing_cell() -> (Cell, Refusal) {
    let refusal = Refusal::default();
    let cell = Cell::with(refusing(store_router(), &refusal), "").await;
    for node in &cell.nodes {
        cell.transport
            .serve(node.origin.clone(), refusing(node.router(), &refusal));
    }
    (cell, refusal)
}

fn body_of(code: &str, detail: Option<&str>, retryable: bool) -> Value {
    let mut body = json!({
        "code": code, "message": MARKER, "retryable": retryable,
        "request_id": format!("{:032x}", 1)
    });
    if let Some(detail) = detail {
        body["public_detail"] = json!(detail);
    }
    body
}

#[tokio::test]
async fn no_public_answer_holds_a_peer_s_words() {
    let codes = validate::enumeration("InternalErrorCode").unwrap();
    assert!(codes.len() > 30, "{} codes", codes.len());
    let operations = operations("public");
    let mut from_a_peer = 0;
    for code in codes {
        let (cell, refusal) = refusing_cell().await;
        let sandbox = cell.create().await.to_string();
        let tenant = cell.tenant().to_string();
        *refusal.lock() = Some(("/", StatusCode::CONFLICT, body_of(code, None, false)));
        for operation in &operations {
            let path = filled(operation, &tenant, None);
            // The sandbox the cell runs, so that its node is asked.
            let known = format!("/v1/sandboxes/{sandbox}");
            let path = match path.strip_prefix("/v1/sandboxes/ar1-") {
                Some(rest) => match rest.find(['/', ':']) {
                    Some(at) => format!("{known}{}", &rest[at..]),
                    None => known,
                },
                None => path,
            };
            let answer = cell
                .call_with(
                    operation.method.clone(),
                    &path,
                    Some(TENANT_TOKEN),
                    sample_body(&operation.id, &tenant),
                    &[("idempotency-key", "k-1")],
                )
                .await;
            if answer.status.is_success() {
                continue;
            }
            let text = answer.body.to_string();
            let what = format!("{code}: {} {path}: {} {text}", operation.id, answer.status);
            for word in ["nodea", "10.0.0.7", "/var/"] {
                assert!(!text.contains(word), "{what}");
            }
            assert_ne!(answer.status, StatusCode::UNAUTHORIZED, "{what}");
            assert!(answer.body["message"].is_string(), "{what}");
            from_a_peer += usize::from(answer.status != StatusCode::BAD_REQUEST);
        }
    }
    assert!(from_a_peer > 1_000, "{from_a_peer} refusals of a peer");
}

#[tokio::test]
async fn a_peer_that_refuses_the_server_s_credential_is_no_fault_of_the_tenant() {
    let (cell, refusal) = refusing_cell().await;
    let sandbox = cell.create().await;
    for (status, code) in [
        (StatusCode::UNAUTHORIZED, "unauthenticated"),
        (StatusCode::FORBIDDEN, "forbidden"),
    ] {
        *refusal.lock() = Some(("/", status, body_of(code, None, false)));
        // Of a sandbox it only follows that nobody can say now where it is.
        for (path, status, answered) in [
            (
                format!("/v1/sandboxes/{sandbox}"),
                StatusCode::SERVICE_UNAVAILABLE,
                PublicCode::OwnerUnavailable,
            ),
            (
                "/v1/templates".to_owned(),
                StatusCode::INTERNAL_SERVER_ERROR,
                PublicCode::Internal,
            ),
        ] {
            let answer = cell
                .call(Method::GET, &path, Some(TENANT_TOKEN), None)
                .await;
            let what = format!("{code} {path}: {}", answer.body);
            assert_eq!(answer.status, status, "{what}");
            assert_eq!(answer.body["code"], answered.as_str(), "{what}");
            assert!(!answer.body.to_string().contains("credential"), "{what}");
        }
    }
}

/// What a node asks of the store passes through this server: a refusal of it is the node's.
#[tokio::test]
async fn a_store_that_refuses_a_node_s_own_request_tells_the_node() {
    let (cell, refusal) = refusing_cell().await;
    let node = &cell.nodes[0];
    let detail = Some("the anchor names another owner");
    let body = body_of("forbidden", detail, false);
    *refusal.lock() = Some(("/replicas/releases", StatusCode::FORBIDDEN, body));
    let sandbox = format!("ar1-{}-0000000000000000000000009-node0001", cell.tenant());
    let body = json!({"sandbox_id": sandbox, "tenancy": "0"});
    let path = "/internal/v1/replicas:release";
    let answer = cell
        .call(Method::POST, path, Some(&node.identity_token), Some(body))
        .await;
    assert_eq!(answer.status, StatusCode::FORBIDDEN, "{}", answer.body);
    assert_eq!(answer.body["code"], "forbidden", "{}", answer.body);
}

#[tokio::test]
async fn a_tenant_reads_what_a_peer_wrote_for_it() {
    let (cell, refusal) = refusing_cell().await;
    let sandbox = cell.create().await;
    let pause = format!("/v1/sandboxes/{sandbox}:pause");
    let ask = async |key: &str, detail: &str| {
        let body = body_of("not_capturable", Some(detail), true);
        *refusal.lock() = Some((":pause", StatusCode::CONFLICT, body));
        let answer = cell
            .call_with(
                Method::POST,
                &pause,
                Some(TENANT_TOKEN),
                Some(json!({})),
                &[("idempotency-key", key)],
            )
            .await;
        assert_eq!(answer.status, StatusCode::CONFLICT, "{}", answer.body);
        assert_eq!(answer.body["code"], "not_capturable");
        answer.body["message"].as_str().unwrap().to_owned()
    };
    assert_eq!(
        ask("k-1", "live_fs_busy: /data is open in process 12").await,
        "live_fs_busy: /data is open in process 12"
    );
    // A detail that names its node after all is not used.
    let fixed = ask("k-2", "nodea is busy").await;
    assert!(fixed.contains("do not allow a capture"), "{fixed}");
}
