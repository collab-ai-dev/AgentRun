//! Who gets in, read from the contracts: every route asks for its credential, and nothing of a
//! body is read for a caller who is not let in.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_cp_api::body::{DOCUMENT, SMALL};
use agentrun_cp_api::routes::gate::PUBLIC;
use axum::body::{Body, Bytes, to_bytes};
use axum::extract::Request;
use axum::http::{Method, StatusCode, header};
use axum::response::Response;
use serde_json::{Value, json};
use support::contract::{Operation, filled, operations, sample, sample_body};
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tower::ServiceExt;

const WARM_TOKEN: &str = "warm-token-0123456789";
const NODE_TOKEN: &str = "nodea-identity-0123456789";

/// The credentials of the services the internal contract names.
const SERVICES: [(&str, &str); 5] = [
    ("dataPlaneService", DP_TOKEN),
    ("metricsScraper", SCRAPER_TOKEN),
    ("migrator", MIGRATOR_TOKEN),
    ("warmController", WARM_TOKEN),
    ("nodeIdentity", NODE_TOKEN),
];

/// The metrics route, which no contract names.
const METRICS: &str = "/internal/v1/metrics";

/// The internal operations an API server serves: the others are the store's and the nodes'.
fn own_internal() -> Vec<Operation> {
    let mut own = operations("internal");
    own.retain(|o| {
        o.credential
            .as_deref()
            .is_some_and(|c| SERVICES.iter().any(|(name, _)| *name == c))
    });
    assert!(own.len() > 20, "{} operations", own.len());
    own
}

async fn cell() -> Cell {
    Cell::with_secrets(
        store_router(),
        "\n[migration]\ntoken_file = \"/s/migrator\"\n\n[warm_controller]\ntoken_file = \"/s/warm\"\n",
        |secrets| secrets.put("/s/warm", WARM_TOKEN),
    )
    .await
}

/// A request whose body counts the bytes read from it.
fn counted(method: &Method, path: &str, token: Option<&str>, read: &Arc<AtomicUsize>) -> Request {
    let read = Arc::clone(read);
    let pieces = std::iter::repeat_with(move || {
        read.fetch_add(64 << 10, Ordering::Relaxed);
        Ok::<_, std::io::Error>(Bytes::from(vec![b' '; 64 << 10]))
    });
    let mut request = Request::builder()
        .method(method)
        .uri(path)
        .header("idempotency-key", "k-1");
    if let Some(token) = token {
        request = request.header(header::AUTHORIZATION, format!("Bearer {token}"));
    }
    request
        .body(Body::from_stream(tokio_stream::iter(pieces.take(1_000))))
        .unwrap()
}

async fn answered(cell: &Cell, request: Request) -> (Response, Value) {
    let (parts, body) = cell
        .router
        .clone()
        .oneshot(request)
        .await
        .unwrap()
        .into_parts();
    let bytes = to_bytes(body, 1 << 20).await.unwrap();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (Response::from_parts(parts, Body::empty()), body)
}

#[tokio::test]
async fn no_route_reads_the_body_of_a_caller_without_a_credential() {
    let cell = cell().await;
    let tenant = cell.tenant().to_string();
    let mut all = operations("public");
    all.extend(own_internal());
    assert!(all.len() > 70, "{} operations", all.len());
    for operation in &all {
        let path = filled(operation, &tenant, None);
        for token in [None, Some("no-such-token-0123456789")] {
            let read = Arc::new(AtomicUsize::new(0));
            let (response, body) =
                answered(&cell, counted(&operation.method, &path, token, &read)).await;
            let what = format!("{} {path}: {body}", operation.id);
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{what}");
            assert!(body["code"].is_string(), "{what}");
            assert_eq!(read.load(Ordering::Relaxed), 0, "{what}");
            assert_eq!(response.headers()[header::CONNECTION], "close", "{what}");
        }
    }
}

#[tokio::test]
async fn an_internal_route_lets_in_its_own_caller_and_no_other() {
    let cell = cell().await;
    let tenant = cell.tenant().to_string();
    for operation in own_internal() {
        let path = filled(&operation, &tenant, None);
        let own = operation.credential.as_deref().unwrap();
        let mut tokens: Vec<(&str, &str)> = SERVICES.to_vec();
        tokens.push(("tenant", TENANT_TOKEN));
        tokens.push(("operator", OPERATOR_TOKEN));
        for (name, token) in tokens {
            let read = Arc::new(AtomicUsize::new(0));
            let (response, body) =
                answered(&cell, counted(&operation.method, &path, Some(token), &read)).await;
            let what = format!("{} as {name}: {} {body}", operation.id, response.status());
            // The operator drives migrations and evacuations beside the migrator.
            let let_in = name == own
                || (name == "operator"
                    && own == "migrator"
                    && !operation.id.contains("Recover")
                    && operation.id != "postInternalNodesHeard"
                    && operation.id != "postInternalMigrations");
            if let_in {
                assert!(!matches!(response.status().as_u16(), 401 | 403), "{what}");
            } else {
                assert_eq!(response.status(), StatusCode::FORBIDDEN, "{what}");
                assert_eq!(read.load(Ordering::Relaxed), 0, "{what}");
            }
        }
    }
}

/// What a replica counts tells of every tenant.
#[tokio::test]
async fn the_metrics_are_the_scraper_s_alone() {
    let cell = cell().await;
    let mut tokens: Vec<(&str, &str, StatusCode)> = SERVICES
        .iter()
        .map(|(name, token)| (*name, *token, StatusCode::FORBIDDEN))
        .collect();
    tokens.push(("tenant", TENANT_TOKEN, StatusCode::FORBIDDEN));
    tokens.push(("operator", OPERATOR_TOKEN, StatusCode::FORBIDDEN));
    let near = format!("{}0", &SCRAPER_TOKEN[..SCRAPER_TOKEN.len() - 1]);
    tokens.push(("nearly the scraper", &near, StatusCode::UNAUTHORIZED));
    for (name, token, refused) in tokens {
        let reply = cell.call(Method::GET, METRICS, Some(token), None).await;
        let expected = match name {
            "metricsScraper" => StatusCode::OK,
            _ => refused,
        };
        assert_eq!(reply.status, expected, "{name}");
    }
}

/// The services, the operator, a tenant whose access was withdrawn, and a token sent wrongly: none
/// of them is a tenant, on any route.
#[tokio::test]
async fn a_public_route_lets_in_a_tenant_and_nobody_else() {
    let cell = Cell::with_secrets(
        store_router(),
        "revoked = true\n\n[migration]\ntoken_file = \"/s/migrator\"\n\n[warm_controller]\ntoken_file = \"/s/warm\"\n",
        |secrets| secrets.put("/s/warm", WARM_TOKEN),
    )
    .await;
    let tenant = cell.tenant().to_string();
    let mut foreign: Vec<(&str, &str)> = SERVICES.to_vec();
    foreign.push(("operator", OPERATOR_TOKEN));
    foreign.push(("revoked", OTHER_TOKEN));
    let all = operations("public");
    assert!(all.len() > 50, "{} operations", all.len());
    for operation in &all {
        let path = filled(operation, &tenant, None);
        for (name, token) in &foreign {
            let read = Arc::new(AtomicUsize::new(0));
            let request = counted(&operation.method, &path, Some(token), &read);
            let (response, body) = answered(&cell, request).await;
            let what = format!("{} as {name}: {body}", operation.id);
            // The tenant is known and shut out; the others hold no tenant's credential.
            let (status, code) = match *name {
                "revoked" => (StatusCode::FORBIDDEN, "forbidden"),
                _ => (StatusCode::UNAUTHORIZED, "unauthenticated"),
            };
            assert_eq!(response.status(), status, "{what}");
            assert_eq!(body["code"], code, "{what}");
            assert_eq!(read.load(Ordering::Relaxed), 0, "{what}");
        }
        let long = format!("Bearer {}", "a".repeat(4_097));
        let spaced = format!("Bearer {TENANT_TOKEN} {TENANT_TOKEN}");
        for wrong in [
            &["Basic YWNtZTphY21l"][..],
            &[long.as_str()],
            &[spaced.as_str()],
            &[
                "Bearer acme-token-0123456789",
                "Bearer acme-token-0123456789",
            ],
        ] {
            let read = Arc::new(AtomicUsize::new(0));
            let mut request = counted(&operation.method, &path, None, &read);
            for value in wrong {
                let value = value.parse().unwrap();
                request.headers_mut().append(header::AUTHORIZATION, value);
            }
            let (response, body) = answered(&cell, request).await;
            let what = format!("{} with {} headers: {body}", operation.id, wrong.len());
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED, "{what}");
            assert_eq!(read.load(Ordering::Relaxed), 0, "{what}");
        }
    }
}

/// What another tenant has reads as what nobody has: the same code and the same words.
#[tokio::test]
async fn a_foreign_id_reads_as_one_that_nobody_has() {
    let cell = cell().await;
    let sandbox = cell.create().await;
    let owner = cell.tenant().to_string();
    let headers = [("idempotency-key", "k-foreign")];
    let mut asked = 0;
    for operation in operations("public") {
        if !operation.path.starts_with("/v1/sandboxes/{id}") {
            continue;
        }
        asked += 1;
        let own = filled(&operation, &owner, None);
        let sample = sample("SandboxId", &owner);
        let body = sample_body(&operation.id, &owner);
        let mut answers = Vec::new();
        for id in [sandbox.to_string(), sample.clone()] {
            let path = own.replace(&sample, &id);
            let method = operation.method.clone();
            let reply = cell
                .call_with(method, &path, Some(OTHER_TOKEN), body.clone(), &headers)
                .await;
            assert_eq!(
                reply.status,
                StatusCode::NOT_FOUND,
                "{path}: {}",
                reply.body
            );
            answers.push((reply.body["code"].clone(), reply.body["message"].clone()));
        }
        assert_eq!(answers[0], answers[1], "{}", operation.id);
    }
    assert!(asked > 20, "{asked} operations");
}

#[test]
fn every_public_operation_has_its_row_and_no_row_is_left_over() {
    let contract: BTreeSet<(String, String, String, String)> = operations("public")
        .into_iter()
        .map(|o| {
            // The verb of a path that serves several is a row's own.
            let (path, verb) = match o.path.rsplit_once("}:") {
                Some((path, verb)) => (format!("{path}}}"), verb.to_owned()),
                None => (o.path.clone(), String::new()),
            };
            // The contract names the parameter; the router names it as the handler reads it.
            let path = path
                .replace("{sandbox_id}", "{id}")
                .replace("{operation_id}", "{id}");
            (o.id, o.method.to_string(), path, verb)
        })
        .collect();
    let rows: BTreeSet<(String, String, String, String)> = PUBLIC
        .iter()
        .map(|row| {
            (
                row.name.to_owned(),
                row.method.to_string(),
                row.path.to_owned(),
                row.verb.to_owned(),
            )
        })
        .collect();
    assert_eq!(rows, contract);
}

/// A client that is generated from the contract knows each answer that a sandbox's owner, or its
/// absence, brings to any of its routes.
#[test]
fn every_sandbox_operation_declares_what_its_owner_may_answer() {
    // Ended or archived: a ticket is signed with no word of the owner, and these reads answer for
    // a sandbox that ended too.
    let without = |id: &str| -> &[u16] {
        match id {
            "issueConnectTicket" | "issueIngressTicket" | "issuePortTicket" => &[409, 410],
            "getSandboxDiagnostics" | "listSandboxExports" => &[409],
            _ => &[],
        }
    };
    let mut asked = 0;
    for operation in operations("public") {
        if !operation.path.starts_with("/v1/sandboxes/{id}") {
            continue;
        }
        asked += 1;
        let missing: Vec<u16> = [401, 404, 409, 410, 503]
            .into_iter()
            .filter(|status| !operation.statuses.contains(status))
            .collect();
        assert_eq!(missing, without(&operation.id), "{}", operation.id);
    }
    assert!(asked > 20, "{asked} operations");
}

#[tokio::test]
async fn a_tenant_past_its_budget_sends_no_body() {
    let cell = cell().await;
    let sandbox = cell.create().await;
    let path = format!("/v1/sandboxes/{sandbox}/connect");
    let mut last = StatusCode::OK;
    for _ in 0..3 {
        let read = Arc::new(AtomicUsize::new(0));
        let (response, _) = answered(
            &cell,
            counted(&Method::POST, &path, Some(TENANT_TOKEN), &read),
        )
        .await;
        last = response.status();
        if last == StatusCode::TOO_MANY_REQUESTS {
            assert_eq!(read.load(Ordering::Relaxed), 0);
            assert!(response.headers().contains_key(header::RETRY_AFTER));
        }
    }
    assert_eq!(last, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn a_body_past_its_routes_limit_is_refused_by_the_contract() {
    let cell = cell().await;
    let sandbox = cell.create().await;
    for (path, limit) in [
        (format!("/v1/sandboxes/{sandbox}:pause"), SMALL),
        ("/v1/sandboxes".to_owned(), DOCUMENT),
        (format!("/v1/sandboxes/{sandbox}:fork"), DOCUMENT),
    ] {
        let read = Arc::new(AtomicUsize::new(0));
        let (response, body) = answered(
            &cell,
            counted(&Method::POST, &path, Some(TENANT_TOKEN), &read),
        )
        .await;
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE, "{path}");
        assert_eq!(body["code"], "invalid_request", "{path}: {body}");
        assert_eq!(read.load(Ordering::Relaxed), limit + SMALL, "{path}");
    }
    // The largest environment the contract takes fits: 128 KiB of values.
    let environment: serde_json::Map<String, Value> = (0..31)
        .map(|n| (format!("K{n}"), json!("\u{1}".repeat(4_000))))
        .collect();
    let reply = cell
        .call(
            Method::POST,
            "/v1/sandboxes",
            Some(TENANT_TOKEN),
            Some(json!({
                "source": {"kind": "boot", "template": "base"}, "env": environment
            })),
        )
        .await;
    assert_ne!(
        reply.status,
        StatusCode::PAYLOAD_TOO_LARGE,
        "{}",
        reply.body
    );
}

#[tokio::test]
async fn a_known_path_answers_a_foreign_method_by_the_contract() {
    let cell = cell().await;
    let tenant = cell.tenant().to_string();
    let id = "0190f0e87c1a7000800000000000002a";
    let mut all = operations("public");
    all.extend(own_internal());
    for operation in all {
        let path = filled(&operation, &tenant, None);
        let headers = [("x-agentrun-request-id", id)];
        let reply = cell
            .call_with(Method::TRACE, &path, Some(TENANT_TOKEN), None, &headers)
            .await;
        let what = format!("{path}: {}", reply.body);
        assert_eq!(reply.status, StatusCode::METHOD_NOT_ALLOWED, "{what}");
        assert_eq!(reply.body["code"], "invalid_request", "{what}");
        assert_eq!(reply.body["request_id"], id, "{what}");
        let allowed = reply.header("allow").unwrap();
        assert!(
            allowed.contains(operation.method.as_str()),
            "{what}: {allowed}"
        );
    }
    let reply = cell
        .call(Method::GET, "/v1/nothing", Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    assert_eq!(reply.body["code"], "not_found");
}

/// A path whose escapes are no text is refused by the contract, and only to a caller who is let
/// in.
#[tokio::test]
async fn a_path_that_is_no_text_is_refused_by_the_contract() {
    let cell = cell().await;
    for path in [
        "/v1/sandboxes/%FF",
        "/v1/sandboxes/%C3%28/environment",
        "/v1/templates/%FF/base",
        "/v1/operations/%FF",
    ] {
        let reply = cell.call(Method::GET, path, None, None).await;
        assert_eq!(
            reply.status,
            StatusCode::UNAUTHORIZED,
            "{path}: {}",
            reply.body
        );
        let reply = cell.call(Method::GET, path, Some(TENANT_TOKEN), None).await;
        assert_eq!(
            reply.status,
            StatusCode::BAD_REQUEST,
            "{path}: {}",
            reply.body
        );
        assert_eq!(
            reply.body["code"], "invalid_request",
            "{path}: {}",
            reply.body
        );
        assert!(
            reply.body["request_id"].is_string(),
            "{path}: {}",
            reply.body
        );
    }
}

/// Over a connection: the answer comes while the body is still owed, and the connection ends.
#[tokio::test]
async fn a_refused_sender_is_answered_before_its_body_and_its_connection_ends() {
    let cell = cell().await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let router = cell.router.clone();
    let server = tokio::spawn(async move { axum::serve(listener, router).await });
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    stream
        .write_all(
            b"POST /v1/sandboxes HTTP/1.1\r\nhost: x\r\ncontent-length: 1000000\r\n\r\n{\"source\"",
        )
        .await
        .unwrap();
    let mut answer = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut answer))
        .await
        .expect("the connection stays open")
        .unwrap();
    let answer = String::from_utf8_lossy(&answer);
    assert!(answer.starts_with("HTTP/1.1 401 "), "{answer}");
    assert!(answer.contains("connection: close"), "{answer}");
    server.abort();
}
