//! A replica's boot from its snapshot, its reload, tenants that wait for the store, and cluster
//! operations with their event stream.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;

use agentrun_cp_api::config::ServerConfig;
use agentrun_cp_api::transport::RouterTransport;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode, header};
use http_body_util::BodyExt;
use serde_json::json;
use support::*;
use tower::ServiceExt;

const INITECH: &str =
    "[[tenants]]\nname = \"initech\"\ntoken_file = \"/s/initech\"\nauth_epoch = 1\n";
const INITECH_TOKEN: &str = "initech-token-0123456789";

#[tokio::test]
async fn a_replica_boots_from_its_snapshot_when_the_store_is_away() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    // The keeper brings the snapshot up to date: the nodes registered after the boot.
    cell.server.keep_boot_snapshot().await.unwrap();
    let away = RouterTransport::new();
    for node in &cell.nodes {
        away.serve(node.origin.clone(), node.router());
    }
    cell.secrets.put("/s/initech", INITECH_TOKEN);
    let config = ServerConfig::parse(&config_text(cell.dir.path(), INITECH)).unwrap();
    let server = Cell::boot(config, &away, &cell.secrets, &cell.placer)
        .await
        .unwrap();
    assert_eq!(
        server.tenants().len(),
        2,
        "the snapshot names acme and globex"
    );
    let router = server.router();
    let call = |token: &'static str, path: String| {
        let router = router.clone();
        async move {
            let request = Request::builder()
                .uri(path)
                .header(header::AUTHORIZATION, format!("Bearer {token}"))
                .body(Body::empty())
                .unwrap();
            router.oneshot(request).await.unwrap().status()
        }
    };
    assert_eq!(
        call(TENANT_TOKEN, format!("/v1/sandboxes/{id}")).await,
        StatusCode::OK,
        "served from the snapshot"
    );
    assert_eq!(
        call(INITECH_TOKEN, "/v1/sandboxes".into()).await,
        StatusCode::SERVICE_UNAVAILABLE,
        "a tenant the snapshot does not name waits for the store"
    );
    away.serve(STORE, cell.store.clone());
    server.refresh_policies().await.unwrap();
    assert_eq!(
        call(INITECH_TOKEN, "/v1/sandboxes".into()).await,
        StatusCode::OK,
        "registered once the store answers"
    );
}

#[tokio::test]
async fn without_the_store_or_a_snapshot_a_replica_does_not_start() {
    let cell = Cell::new().await;
    let dir = tempfile::tempdir().unwrap();
    let config = ServerConfig::parse(&config_text(dir.path(), "")).unwrap();
    let error = Cell::boot(config, &RouterTransport::new(), &cell.secrets, &cell.placer)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("boot snapshot"), "{error}");
}

#[tokio::test]
async fn a_reload_installs_all_of_it_or_none_of_it() {
    let cell = Cell::new().await;
    cell.secrets.put("/s/initech", INITECH_TOKEN);
    let added = ServerConfig::parse(&config_text(cell.dir.path(), INITECH)).unwrap();
    cell.server.reload(added).await.unwrap();
    cell.server.refresh_policies().await.unwrap();
    let reply = cell
        .call(Method::GET, "/v1/sandboxes", Some(INITECH_TOKEN), None)
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert!(cell.server.tenants().contains_key("initech"));
    assert!(
        cell.placer
            .terms
            .lock()
            .iter()
            .any(|(t, _)| *t == cell.server.tenants()["initech"])
    );

    // Rotating a token file: the old token stops, the new one serves.
    cell.secrets.put("/s/acme", "acme-token-rotated-0123456789");
    cell.server
        .reload(ServerConfig::parse(&config_text(cell.dir.path(), INITECH)).unwrap())
        .await
        .unwrap();
    assert_eq!(
        cell.call(Method::GET, "/v1/sandboxes", Some(TENANT_TOKEN), None)
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        cell.call(
            Method::GET,
            "/v1/sandboxes",
            Some("acme-token-rotated-0123456789"),
            None
        )
        .await
        .status,
        StatusCode::OK
    );

    // A reload that changes another setting, removes a tenant or cannot read a secret is refused whole.
    let moved = config_text(cell.dir.path(), INITECH).replace("8443", "9443");
    assert!(
        cell.server
            .reload(ServerConfig::parse(&moved).unwrap())
            .await
            .is_err()
    );
    assert!(
        cell.server
            .reload(ServerConfig::parse(&config_text(cell.dir.path(), "")).unwrap())
            .await
            .is_err()
    );
    cell.secrets.put("/s/acme", "x");
    assert!(
        cell.server
            .reload(ServerConfig::parse(&config_text(cell.dir.path(), INITECH)).unwrap())
            .await
            .is_err()
    );
    assert_eq!(
        cell.call(
            Method::GET,
            "/v1/sandboxes",
            Some("acme-token-rotated-0123456789"),
            None
        )
        .await
        .status,
        StatusCode::OK,
        "the running tables stay"
    );
}

#[tokio::test]
async fn a_raised_epoch_rotates_the_tenant_s_credentials() {
    let cell = Cell::new().await;
    cell.secrets.put("/s/acme", "acme-token-epoch2-0123456789");
    let raised = config_text(cell.dir.path(), "").replacen("auth_epoch = 1", "auth_epoch = 2", 1);
    cell.server
        .reload(ServerConfig::parse(&raised).unwrap())
        .await
        .unwrap();
    let early = cell
        .call(
            Method::GET,
            "/v1/sandboxes",
            Some("acme-token-epoch2-0123456789"),
            None,
        )
        .await;
    assert_eq!(
        early.status,
        StatusCode::FORBIDDEN,
        "a newer epoch until its policy arrives"
    );
    cell.server.refresh_policies().await.unwrap();
    let ok = cell
        .call(
            Method::GET,
            "/v1/sandboxes",
            Some("acme-token-epoch2-0123456789"),
            None,
        )
        .await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.body);
}

#[tokio::test]
async fn an_archived_pause_answers_its_operation_and_its_events() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let paused = cell
        .call_with(
            Method::POST,
            &format!("/v1/sandboxes/{id}:pause"),
            Some(TENANT_TOKEN),
            Some(json!({"retention": "archived"})),
            &[("idempotency-key", "arch-1")],
        )
        .await;
    let operation =
        agentrun_identity::OperationId::mutation(cell.tenant(), &id.to_string(), "arch-1");
    let operation = operation.uuid();
    assert_eq!(
        paused.status,
        StatusCode::ACCEPTED,
        "a node that answers the record still leaves an archived pause to its operation: {}",
        paused.body
    );
    assert_eq!(paused.body["operation_id"], operation.to_string());
    assert_eq!(paused.body["kind"], "pause");
    let read = cell
        .call(
            Method::GET,
            &format!("/v1/operations/{operation}"),
            Some(TENANT_TOKEN),
            None,
        )
        .await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    assert_eq!(read.body["kind"], "pause");
    assert_eq!(read.body["resource"]["id"], id.to_string());
    let foreign = cell
        .call(
            Method::GET,
            &format!("/v1/operations/{operation}"),
            Some(OTHER_TOKEN),
            None,
        )
        .await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);

    let revision = read.body["revision"].as_u64().unwrap();
    let request = Request::builder()
        .uri(format!("/v1/operations/{operation}/events"))
        .header(header::AUTHORIZATION, format!("Bearer {TENANT_TOKEN}"))
        .body(Body::empty())
        .unwrap();
    let response = cell.router.clone().oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.headers()[header::CONTENT_TYPE],
        "text/event-stream"
    );
    let mut body = response.into_body();
    let frame = body.frame().await.unwrap().unwrap().into_data().unwrap();
    let text = String::from_utf8(frame.to_vec()).unwrap();
    assert!(text.starts_with("event: operation\n"), "{text}");
    assert!(text.contains(&format!("id: {revision}\n")));

    let ahead = cell
        .call_with(
            Method::GET,
            &format!("/v1/operations/{operation}/events"),
            Some(TENANT_TOKEN),
            None,
            &[("last-event-id", &(revision + 1).to_string())],
        )
        .await;
    assert_eq!(ahead.status, StatusCode::CONFLICT);
    assert_eq!(ahead.body["code"], "revision_gap");
    let _ = Arc::clone(&cell.placer);
}
