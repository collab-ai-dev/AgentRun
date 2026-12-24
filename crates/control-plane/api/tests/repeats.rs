//! A client repeats a request whose answer it lost, and finds what the first one began, whatever
//! became of the sandbox meanwhile.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_identity::SandboxId;
use agentrun_internal_api::models::NodeSandboxLifecycle;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use support::*;

async fn ask(cell: &Cell, id: &SandboxId, verb: &str, body: Value, name: &str) -> Reply {
    let path = format!("/v1/sandboxes/{id}:{verb}");
    let headers = [("idempotency-key", name)];
    cell.call_with(
        Method::POST,
        &path,
        Some(TENANT_TOKEN),
        Some(body),
        &headers,
    )
    .await
}

#[tokio::test]
async fn a_repeat_finds_its_operation_after_the_sandbox_paused_or_ended() {
    let verbs = [
        ("fork", json!({"count": 2}), json!({"count": 1})),
        ("snapshot", json!({}), json!({"drop_page_cache": true})),
    ];
    for (verb, body, other) in &verbs {
        for ends in [false, true] {
            let case = format!("{verb}, ends: {ends}");
            let cell = Cell::new().await;
            let id = cell.create().await;
            let first = ask(&cell, &id, verb, body.clone(), "k").await;
            assert_eq!(first.status, StatusCode::ACCEPTED, "{case}: {}", first.body);
            let home = &cell.nodes[0];
            if ends {
                let path = format!("/v1/sandboxes/{id}");
                let headers = [("idempotency-key", "d")];
                let killed =
                    cell.call_with(Method::DELETE, &path, Some(TENANT_TOKEN), None, &headers);
                assert!(killed.await.status.is_success(), "{case}");
            } else {
                let mut records = home.records.lock();
                let record = records.get_mut(&id.to_string()).unwrap();
                record.state = NodeSandboxLifecycle::PausedLocalReady;
                record.execution_id = None;
            }

            // Nobody asks a node about it, so it does not matter that they are away.
            for node in &cell.nodes {
                cell.transport.remove(&node.origin);
            }
            let again = ask(&cell, &id, verb, body.clone(), "k").await;
            assert_eq!(again.status, StatusCode::ACCEPTED, "{case}: {}", again.body);
            assert_eq!(again.headers["idempotency-replayed"], "true", "{case}");
            for member in ["operation_id", "children", "artifact_id"] {
                assert_eq!(again.body[member], first.body[member], "{case}: {member}");
            }
            let wrong = ask(&cell, &id, verb, other.clone(), "k").await;
            assert_eq!(wrong.body["code"], "idempotency_conflict", "{case}");
            for node in &cell.nodes {
                cell.transport.serve(&node.origin, node.router());
            }
            // A new key is a new request: it is told of the sandbox.
            let new = ask(&cell, &id, verb, body.clone(), "n").await;
            let code = if ends { "gone" } else { "lifecycle_conflict" };
            assert_eq!(new.body["code"], code, "{case}: {}", new.body);
        }
    }
}
