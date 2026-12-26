use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use agentrun_internal_api::models::{
    CondemnationDecisionRequest, CondemnationMode, CondemnationPurgeRequest,
    CondemnationRecordRequest, CondemnedObject, NodeCondemnation, NodeInstanceKey,
    ObjectReachQuery, ReapLeaseClaim,
};
use axum::Router;
use axum::body::Bytes;
use axum::extract::Request;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use parking_lot::Mutex;
use serde_json::{Value, json};

use super::*;
use crate::error::CallError;
use crate::nodes::{HttpNodes, NodeFleet};
use agentrun_secret_file::NodeTokens;

const UID: &str = "0190d0d0000070008000000000000001";
const COPY: &str = "0190f000aaaa7bbb8ccc000000000001";

#[derive(Default)]
struct Log {
    calls: Vec<(String, String, Value, Option<String>)>,
}

fn condemnation(state: &str) -> Value {
    json!({
        "origin_id": "o1", "condemnation_id": 4, "fence": 2, "holder": "c1", "mode": "enforce",
        "state": state, "listed_at": 1000, "deleted_before": 1000,
        "candidates": [{"key": blob(1), "copies": [COPY]}], "candidate_count": 1,
        "doomed": [], "doomed_count": 0, "acknowledged": [], "artifacts": [], "deleted": false, "created_at": 1000,
        "decided_at": null, "purged_at": null
    })
}

fn condemned(n: u8) -> CondemnedObject {
    CondemnedObject::new(blob(n), vec![COPY.to_owned()])
}

fn blob(n: u8) -> String {
    format!("blobs/sha256:{}", format!("{n:02x}").repeat(32))
}

fn node(id: &str, admitted: bool) -> Value {
    json!({
        "instance": {"node_id": id, "instance_uid": UID},
        "node_tag": "tagaaaaa",
        "control_address": format!("https://{id}.cell:7001"),
        "data_plane_address": format!("https://{id}.cell:7002"),
        "fact_address": null,
        "admitted": admitted,
        "beat_interval_secs": 5,
        "updated_at": 0,
        "catalog": {"revision": 1, "descriptors": ["cpu_millis"]},
        "capabilities": [],
        "allocatable": {"cpu_millis": 8000},
        "network": {
            "egress_connect_v4": true, "egress_connect_v6": false, "nat64": false,
            "native_guest_families": ["ipv4"], "dns": true, "mtu": 1500,
            "probe_generation": 1, "observed_at": 0, "valid_until": 0
        },
        "cpu": {"vendor": "test", "family": "6", "model": "1", "current_template": "t1",
                "qualified_templates": ["t1"]},
        "restore_format": null,
        "remote_memory": [],
        "rootfs": []
    })
}

fn answer(method: &str, path: &str) -> Response {
    let body = match (method, path) {
        ("PUT", "/internal/v1/reap-leases/collector%3Ao1") => json!({
            "cell_id": "collector:o1", "granted": true, "holder": "c1", "fence": 2,
            "lease_until": 61000, "observer_resumed_at": 1000
        }),
        ("GET", "/internal/v1/origins/o1/condemnations") => {
            json!({"condemnations": [condemnation("recorded")], "released": 3})
        }
        ("POST", "/internal/v1/origins/o1/reached") => json!({"reached": [blob(1)]}),
        ("POST", "/internal/v1/origins/o1/condemnations") => condemnation("recorded"),
        ("PUT", "/internal/v1/origins/o1/condemnations/4/decision") => condemnation("decided"),
        ("PUT", "/internal/v1/origins/o1/condemnations/4/purge") => condemnation("purged"),
        ("GET", "/internal/v1/nodes/watch") => json!({
            "epoch": "e", "reset": false, "more": false,
            "requested_after": 0,
            "current_revision": 9,
            "events": [
                {"revision": 3, "node": node("node-a", true)},
                {"revision": 5, "node": node("node-b", false)}
            ]
        }),
        ("PUT", "/internal/v1/condemnations/o1/4") => json!({
            "instance": {"node_id": "node-a", "instance_uid": UID},
            "claimed": [blob(1)]
        }),
        ("DELETE", "/internal/v1/condemnations/o1/4") => {
            return StatusCode::NO_CONTENT.into_response();
        }
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    axum::Json(body).into_response()
}

async fn serve(log: Arc<Mutex<Log>>) -> SocketAddr {
    let router = Router::new().fallback(move |request: Request| {
        let log = Arc::clone(&log);
        async move {
            let method = request.method().to_string();
            let path = request.uri().path().to_owned();
            let token = request
                .headers()
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned);
            let bytes: Bytes = axum::body::to_bytes(request.into_body(), 1 << 20)
                .await
                .unwrap_or_default();
            let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            log.lock()
                .calls
                .push((method.clone(), path.clone(), body, token));
            answer(&method, &path)
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    address
}

#[test]
fn an_origins_tenure_is_named_after_it() {
    assert_eq!(tenure_name("o1"), "collector:o1");
}

#[tokio::test]
async fn every_store_call_takes_its_route_and_model() {
    let log = Arc::new(Mutex::new(Log::default()));
    let address = serve(Arc::clone(&log)).await;
    let caller = Arc::new(HttpCaller::new(None, Duration::from_secs(5)));
    let store = HttpStore::new(
        caller,
        &format!("http://{address}/"),
        Token::parse("store-token-0123456789").unwrap(),
    );

    let lease = store
        .claim_tenure("collector:o1", ReapLeaseClaim::new("c1".to_owned(), 60))
        .await
        .unwrap();
    assert_eq!((lease.holder.as_str(), lease.fence), ("c1", 2));
    let list = store.condemnations("o1").await.unwrap();
    assert_eq!((list.condemnations.len(), list.released), (1, 3));
    let reached = store
        .reached("o1", ObjectReachQuery::new(vec![blob(1), blob(2)]))
        .await
        .unwrap();
    assert_eq!(reached.reached, vec![blob(1)]);
    let recorded = store
        .record(
            "o1",
            CondemnationRecordRequest::new(
                "c1".to_owned(),
                2,
                CondemnationMode::Enforce,
                1000,
                vec![condemned(2)],
            ),
        )
        .await
        .unwrap();
    assert_eq!(recorded.condemnation_id, 4);
    let decided = store
        .decide(
            "o1",
            4,
            CondemnationDecisionRequest::new("c1".to_owned(), 2, Vec::new(), Vec::new()),
        )
        .await
        .unwrap();
    assert_eq!(
        decided.state,
        agentrun_internal_api::models::CondemnationState::Decided
    );
    let purged = store
        .purge(
            "o1",
            4,
            CondemnationPurgeRequest::new("c1".to_owned(), 2, true),
        )
        .await
        .unwrap();
    assert_eq!(
        purged.state,
        agentrun_internal_api::models::CondemnationState::Purged
    );
    let nodes = store.admitted_nodes().await.unwrap();
    assert_eq!(nodes.len(), 1, "a withdrawn incarnation is not asked");
    assert_eq!(nodes[0].instance.node_id, "node-a");
    assert_eq!(nodes[0].control_address, "https://node-a.cell:7001");

    let log = log.lock();
    let routes: Vec<(&str, &str)> = log
        .calls
        .iter()
        .map(|(m, p, _, _)| (m.as_str(), p.as_str()))
        .collect();
    assert_eq!(
        routes,
        vec![
            ("PUT", "/internal/v1/reap-leases/collector%3Ao1"),
            ("GET", "/internal/v1/origins/o1/condemnations"),
            ("POST", "/internal/v1/origins/o1/reached"),
            ("POST", "/internal/v1/origins/o1/condemnations"),
            ("PUT", "/internal/v1/origins/o1/condemnations/4/decision"),
            ("PUT", "/internal/v1/origins/o1/condemnations/4/purge"),
            ("GET", "/internal/v1/nodes/watch"),
        ]
    );
    assert!(
        log.calls
            .iter()
            .all(|(_, _, _, token)| token.as_deref() == Some("Bearer store-token-0123456789"))
    );
    assert_eq!(
        log.calls[0].2,
        json!({"holder": "c1", "lease_ttl_secs": 60})
    );
    assert_eq!(
        log.calls[3].2["candidates"],
        json!([{"key": blob(2), "copies": [COPY]}])
    );
    assert_eq!(
        log.calls[5].2,
        json!({"holder": "c1", "fence": 2, "deleted": true})
    );
}

const NODE_A_TOKEN: &str = "node-a-control-token";
const NODE_B_TOKEN: &str = "node-b-control-token";

fn node_tokens() -> NodeTokens {
    NodeTokens::parse(&format!("node-a={NODE_A_TOKEN} node-b={NODE_B_TOKEN}")).unwrap()
}

#[tokio::test]
async fn a_node_is_asked_to_hold_and_to_forget_at_its_control_address() {
    let log = Arc::new(Mutex::new(Log::default()));
    let address = serve(Arc::clone(&log)).await;
    let caller = Arc::new(HttpCaller::new(None, Duration::from_secs(5)));
    let nodes = HttpNodes::new(caller, node_tokens());
    let node = AdmittedNode {
        instance: NodeInstanceKey::new("node-a".to_owned(), UID.parse().unwrap()),
        control_address: format!("http://{address}/"),
    };
    let ack = nodes
        .hold(
            &node,
            "o1",
            4,
            &NodeCondemnation::new(CondemnationMode::Observe, vec![condemned(1)]),
        )
        .await
        .unwrap();
    assert_eq!(ack.instance, node.instance);
    assert_eq!(ack.claimed, vec![blob(1)]);
    nodes.forget(&node, "o1", 4).await.unwrap();
    let log = log.lock();
    assert_eq!(log.calls.len(), 2);
    assert_eq!(
        (log.calls[0].0.as_str(), log.calls[0].1.as_str()),
        ("PUT", "/internal/v1/condemnations/o1/4")
    );
    assert_eq!(
        log.calls[0].2,
        json!({"mode": "observe", "candidates": [{"key": blob(1), "copies": [COPY]}]})
    );
    // The node's own token, and no other node's.
    assert_eq!(
        log.calls[0].3.as_deref(),
        Some(format!("Bearer {NODE_A_TOKEN}").as_str())
    );
    assert_eq!(
        (log.calls[1].0.as_str(), log.calls[1].1.as_str()),
        ("DELETE", "/internal/v1/condemnations/o1/4")
    );
    assert_eq!(
        log.calls[1].3.as_deref(),
        Some(format!("Bearer {NODE_A_TOKEN}").as_str())
    );
}

#[tokio::test]
async fn a_node_the_collector_holds_no_token_for_is_not_called() {
    let log = Arc::new(Mutex::new(Log::default()));
    let address = serve(Arc::clone(&log)).await;
    let caller = Arc::new(HttpCaller::new(None, Duration::from_secs(5)));
    let nodes = HttpNodes::new(caller, node_tokens());
    let node = AdmittedNode {
        instance: NodeInstanceKey::new("node-c".to_owned(), UID.parse().unwrap()),
        control_address: format!("http://{address}/"),
    };
    let held = nodes
        .hold(
            &node,
            "o1",
            4,
            &NodeCondemnation::new(CondemnationMode::Observe, vec![condemned(1)]),
        )
        .await;
    assert!(matches!(held, Err(CallError::NoToken { .. })), "{held:?}");
    let forgot = nodes.forget(&node, "o1", 4).await;
    assert!(
        matches!(forgot, Err(CallError::NoToken { .. })),
        "{forgot:?}"
    );
    assert!(log.lock().calls.is_empty());
}
