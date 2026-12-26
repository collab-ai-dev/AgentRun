use std::sync::Arc;

use super::*;
use crate::testkit::{Scripted, node_record, record};
use crate::transport::HttpTransport;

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
    assert_eq!(origin_of("http://x:1/").unwrap().as_str(), "http://x:1");
    assert_eq!(origin_of("x:1").unwrap().as_str(), "https://x:1");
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

/// A node of incarnation 1 whose control routes are at `origin`.
fn node_at(origin: &str) -> NodeEntry {
    let instance = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1));
    NodeEntry::of_record(&node_record("nodea", instance, "node0001", origin)).unwrap()
}

#[tokio::test]
async fn a_connection_opened_ahead_serves_the_first_call() {
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", socket.local_addr().unwrap());
    let accepted = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = Arc::clone(&accepted);
    let node = axum::Router::new()
        .route("/livez", axum::routing::get(|| async { "" }))
        .fallback(|| async { StatusCode::NO_CONTENT });
    tokio::spawn(async move {
        loop {
            let (connection, _) = socket.accept().await.unwrap();
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let service = hyper_util::service::TowerToHyperService::new(node.clone());
            let connection = hyper_util::rt::TokioIo::new(connection);
            tokio::spawn(async move {
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(connection, service)
                    .await;
            });
        }
    });
    let transport = Arc::new(HttpTransport::new(None, Duration::from_secs(1)));
    let client = NodeClient::new(transport, Arc::new(admissions()));
    let node = node_at(&origin);
    client.open(&node).await;
    let opened = || accepted.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!(opened(), 1);
    let path = InternalPath::new("/internal/v1/sandboxes");
    let reply = client.send(&node, Method::GET, &path, None, FAST).await;
    assert_eq!(reply.unwrap().status, StatusCode::NO_CONTENT);
    assert_eq!(opened(), 1);
}

#[tokio::test]
async fn a_dead_control_address_costs_the_opening_two_seconds_at_most() {
    // The peer takes the connection from its backlog and never answers.
    let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let transport = Arc::new(HttpTransport::new(None, Duration::from_secs(1)));
    let client = NodeClient::new(transport, Arc::new(admissions()));
    let node = node_at(&format!("http://{}", socket.local_addr().unwrap()));
    let before = std::time::Instant::now();
    client.open(&node).await;
    assert!(before.elapsed() < Duration::from_secs(4));
}

#[test]
fn both_contracts_bound_an_application_restart_as_the_server_does() {
    let longest = u64::try_from(APPLICATION_RESTART_MAX.as_millis()).unwrap();
    let id = "0190f1e2d3c47a5b8c6d00000001b13f";
    let request = |timeout_ms: u64| {
        serde_json::json!({
            "expected_epoch": id, "expected_revision": 1, "expected_generation": 1,
            "timeout_ms": timeout_ms
        })
    };
    let taken = |timeout_ms: u64| {
        let public = request(timeout_ms);
        let mut internal = public.clone();
        internal["operation_id"] = id.into();
        let schema = "RestartApplicationRequest";
        let public = agentrun_api::validate::validate(schema, &public).unwrap();
        let internal = agentrun_internal_api::validate::validate(schema, &internal).unwrap();
        [public.is_ok(), internal.is_ok()]
    };
    assert_eq!(taken(longest), [true, true]);
    assert_eq!(taken(longest + 1), [false, false]);
    // It restarts what the sandbox runs: the caller names no command.
    let mut other = request(1_000);
    other["argv"] = serde_json::json!(["/bin/sh"]);
    let refused = agentrun_api::validate::validate("RestartApplicationRequest", &other).unwrap();
    refused.unwrap_err();
}
