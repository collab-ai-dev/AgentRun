//! A sandbox whose host is gone comes back from its replica, against a real control store and two
//! fake nodes: the first target takes the anchor from the lost owner, and nothing is written
//! before the replica was read.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_api::clock::SystemClock;
use agentrun_cp_api::server::ApiServer;
use agentrun_identity::{OperationId, SandboxId};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use support::life::{Ahead, Fault, Faulty, archive_commit};
use support::restores::Next;
use support::*;

/// The admin worker's token is the migrator's.
const PROTECTED: &str = r#"
[migration]
token_file = "/s/migrator"
deadline_secs = 600
stop_timeout_secs = 120
restore_lease_secs = 120
retry_attempts = 3
retry_window_secs = 600
rounds = 8
round_residual_mib = 32
round_residual_ms = 200
rounds_secs = 30
hold_margin_secs = 180
"#;

/// A sandbox of `nodea` with a replica, whose host is gone.
async fn lost() -> (Cell, SandboxId) {
    let cell = Cell::with(store_router(), PROTECTED).await;
    let id = cell.create().await;
    let home = &cell.nodes[0];
    let record = home.records.lock()[&id.to_string()].clone();
    let tenancy = record.tenancy.parse().unwrap();
    let round = OperationId::replica_round(id, tenancy, 1);
    let archive = archive_commit(home, &record, &id, Some(round));
    let commit = json!({
        "caller": archive["caller"],
        "commit": {
            "sandbox_id": id, "tenancy": record.tenancy, "round": 1,
            "artifact": archive["commit"]["artifact"],
            "resume_mode": archive["commit"]["resume_mode"],
            "restore_spec": archive["commit"]["restore_spec"],
            "expires_at": archive["commit"]["expires_at"],
        },
    });
    let path = "/internal/v1/replicas/commits";
    let (status, answer) = cell.store_call(Method::POST, path, commit).await;
    assert_eq!(status, StatusCode::OK, "{answer}");
    assert_eq!(answer["outcome"], "committed", "{answer}");
    cell.host_gone(0).await;
    home.records.lock().clear();
    (cell, id)
}

async fn recover_at(replica: &Arc<ApiServer>, id: &SandboxId) -> Reply {
    let path = format!("/internal/v1/sandboxes/{id}:recover");
    let token = Some(MIGRATOR_TOKEN);
    call_at(&replica.router(), Method::POST, &path, token, None, &[]).await
}

/// The sandbox runs on `nodeb`, and its anchor owes nothing.
async fn is_back(cell: &Cell, id: &SandboxId, why: &str) {
    assert!(cell.nodes[1].runs(id), "{why}");
    let mut anchor = Value::Null;
    for _ in 0..500 {
        anchor = cell.anchor(id).await;
        if anchor["pending"].is_null() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(anchor["state"], "active", "{why}: {anchor}");
    assert_eq!(anchor["owner"]["node_id"], "nodeb", "{why}: {anchor}");
    assert!(anchor["pending"].is_null(), "{why}: {anchor}");
}

#[tokio::test]
async fn whatever_call_goes_wrong_a_repeat_brings_the_sandbox_back() {
    for fault in [Fault::Unreached, Fault::AnswerLost, Fault::Stopped] {
        for at in 0.. {
            let (cell, id) = lost().await;
            let way = Faulty::new(&cell);
            let text = config_text(cell.dir.path(), PROTECTED);
            let replica = cell.replica_of(&way, &text).await;
            way.arm(at, fault);
            let first = way.drive(recover_at(&replica, &id)).await;
            let case = format!("{fault:?} at {at}");
            if first.is_none_or(|reply| !reply.status.is_success()) {
                // The replica may have stopped between the confirm and its answer: then the sandbox
                // is back, and a repeat finds nothing to restore.
                let anchor = cell.anchor(&id).await;
                let is_done = anchor["state"] == "active"
                    && anchor["pending"].is_null()
                    && anchor["replica"].is_null();
                let again = recover_at(&cell.server, &id).await;
                if is_done {
                    assert_eq!(again.body["code"], "lifecycle_conflict", "{case}");
                } else {
                    assert!(again.status.is_success(), "{case}: {}", again.body);
                }
            }
            is_back(&cell, &id, &case).await;
            let made = way.take();
            if made.len() <= at {
                // The anchor, its replica's record, the target's anchor, the restore, the confirm.
                assert!(at >= 5, "{made:?}");
                break;
            }
        }
    }
}

#[tokio::test]
async fn a_replica_that_cannot_be_read_leaves_the_anchor_alone() {
    let (cell, id) = lost().await;
    let before = cell.anchor(&id).await;
    let way = Faulty::new(&cell);
    let text = config_text(cell.dir.path(), PROTECTED);
    let replica = cell.replica_of(&way, &text).await;
    way.arm(1, Fault::Unreached);
    let refused = recover_at(&replica, &id).await;
    assert_eq!(way.take(), ["store GET anchors", "store GET artifacts"]);
    assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(cell.anchor(&id).await, before);
    assert!(before["replica"].is_object(), "{before}");
}

#[tokio::test]
async fn a_repeat_and_a_resume_join_the_restore_that_is_under_way() {
    let (cell, id) = lost().await;
    // A sandbox of a node that left is unknown for certain once its ID is older than the clocks
    // may differ.
    let clock = Arc::new(Ahead(SystemClock::new(), 60_000));
    let text = config_text(cell.dir.path(), PROTECTED);
    let replica = cell.replica_at(&Faulty::new(&cell), &text, clock).await;
    let target = &cell.nodes[1];
    let slow = Next::Slow(Duration::from_millis(300));
    target.restores.next.lock().push_back(slow);
    let resume = async {
        // The tenant comes while the target is at work.
        while target.restores.sent.lock().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let path = format!("/v1/sandboxes/{id}:resume");
        let headers = [("idempotency-key", "r")];
        let body = Some(json!({}));
        let token = Some(TENANT_TOKEN);
        call_at(
            &replica.router(),
            Method::POST,
            &path,
            token,
            body,
            &headers,
        )
        .await
    };
    let (one, other, tenant) =
        tokio::join!(recover_at(&replica, &id), recover_at(&replica, &id), resume);
    for reply in [one, other, tenant] {
        assert!(reply.status.is_success(), "{} {}", reply.status, reply.body);
    }
    is_back(&cell, &id, "all three").await;
    assert_eq!(target.restores.sent.lock().len(), 1);
}

/// The admin worker's call ends long before a large checkpoint is read.
#[tokio::test]
async fn a_restore_goes_on_without_the_call_that_asked_for_it() {
    let (cell, id) = lost().await;
    let text = config_text(cell.dir.path(), PROTECTED).replace(
        "restore_fence_after_ms = 500",
        "restore_fence_after_ms = 500\narchived_resume_timeout_secs = 1",
    );
    let replica = cell.replica_of(&Faulty::new(&cell), &text).await;
    let target = &cell.nodes[1];
    let slow = Next::Slow(Duration::from_millis(1_500));
    target.restores.next.lock().push_back(slow);
    let began = std::time::Instant::now();
    let reply = recover_at(&replica, &id).await;
    assert!(began.elapsed() < Duration::from_millis(1_400));
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.body["code"], "restoring", "{}", reply.body);
    // Nobody asks again.
    is_back(&cell, &id, "without the call").await;
    assert_eq!(target.restores.sent.lock().len(), 1);
}

#[tokio::test]
async fn a_replica_whose_target_refuses_is_still_owed() {
    let (cell, id) = lost().await;
    let target = &cell.nodes[1];
    let refusal = Next::Refuse {
        code: "capacity_unavailable",
        on_record: false,
    };
    target.restores.next.lock().push_back(refusal);
    let refused = recover_at(&cell.server, &id).await;
    assert!(!refused.status.is_success(), "{}", refused.body);
    let anchor = cell.anchor(&id).await;
    assert_eq!(anchor["state"], "archived", "{anchor}");
    assert_eq!(anchor["resume_wanted"], true, "{anchor}");
    // It is listed where the round looks for what the lost node ran.
    let lost = &cell.nodes[0];
    let path = format!(
        "/internal/v1/anchors/replicated?node_id={}&instance_uid={}",
        lost.node_id, lost.instance
    );
    let page = store_admin(&cell.store, Method::GET, &path, Value::Null).await;
    assert_eq!(page["anchors"][0]["sandbox_id"], id.to_string(), "{page}");
    // Room came: it runs again, and no tenant asked for it.
    let again = recover_at(&cell.server, &id).await;
    assert!(again.status.is_success(), "{}", again.body);
    is_back(&cell, &id, "the second round").await;
    let page = store_admin(&cell.store, Method::GET, &path, Value::Null).await;
    assert_eq!(page["anchors"], json!([]));
}

#[tokio::test]
async fn a_sandbox_whose_host_is_there_is_not_restored() {
    let cell = Cell::with(store_router(), PROTECTED).await;
    let id = cell.create().await;
    let refused = recover_at(&cell.server, &id).await;
    assert_eq!(refused.status, StatusCode::NOT_FOUND, "{}", refused.body);
    // An archive is its tenant's to resume.
    let node = &cell.nodes[0];
    node.records.lock().get_mut(&id.to_string()).unwrap().state =
        agentrun_internal_api::models::NodeSandboxLifecycle::PausedLocalReady;
    cell.archive(node, &id, None).await;
    let refused = recover_at(&cell.server, &id).await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
}

/// Nothing brings back what no copy was kept of, and an anchor that says so is left as it is.
#[tokio::test]
async fn a_lost_sandbox_without_a_replica_stays_where_its_anchor_says() {
    let cell = Cell::with(store_router(), PROTECTED).await;
    let id = cell.create().await;
    cell.nodes[0]
        .records
        .lock()
        .get_mut(&id.to_string())
        .unwrap()
        .state = agentrun_internal_api::models::NodeSandboxLifecycle::PausedLocalReady;
    cell.archive(&cell.nodes[0], &id, None).await;
    let path = format!("/v1/sandboxes/{id}:resume");
    let body = Some(json!({}));
    let resumed = cell
        .call_with(Method::POST, &path, Some(TENANT_TOKEN), body, &key("r"))
        .await;
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    let settled = tokio::time::timeout(Duration::from_secs(5), async {
        while !cell.anchor(&id).await["pending"].is_null() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    });
    settled.await.expect("the resume is confirmed");
    let runs = |node: &std::sync::Arc<FakeNode>| node.runs(&id);
    let owner = cell.nodes.iter().position(runs).unwrap();
    cell.host_gone(owner).await;
    let before = cell.anchor(&id).await;
    let refused = recover_at(&cell.server, &id).await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
    assert_eq!(refused.body["code"], "lifecycle_conflict");
    assert_eq!(cell.anchor(&id).await, before);
}

/// Before the admin worker takes a node it cannot reach for lost, it asks who heard it last: any
/// incarnation may be named, and one this replica never had a channel to was never heard.
#[tokio::test]
async fn the_migrator_reads_how_long_ago_a_node_was_heard() {
    let cell = Cell::with(store_router(), PROTECTED).await;
    let node = cell.nodes[0].key();
    let silent = Duration::from_millis(12_345);
    cell.placer.silent.lock().insert(node.clone(), silent);
    let named = |uid: &str| json!({"node_id": node.node_id.to_string(), "instance_uid": uid});
    let known = named(&node.incarnation.uuid().to_string());
    let other = named(&agentrun_identity::Uuid::now_v7().to_string());
    let body = json!({"instances": [known, other]});
    let path = "/internal/v1/nodes:heard";
    let reply = (cell.call(Method::POST, path, Some(MIGRATOR_TOKEN), Some(body))).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    let expected = json!({"nodes": [
        {"instance": known, "silent_ms": 12_345},
        {"instance": other, "silent_ms": null},
    ]});
    assert_eq!(reply.body, expected);
}

#[tokio::test]
async fn a_sandbox_that_came_back_is_not_brought_back_twice() {
    let (cell, id) = lost().await;
    let first = recover_at(&cell.server, &id).await;
    assert!(first.status.is_success(), "{}", first.body);
    is_back(&cell, &id, "once").await;
    let anchor = cell.anchor(&id).await;
    assert!(anchor["replica"].is_null(), "{anchor}");
    let again = recover_at(&cell.server, &id).await;
    assert_eq!(again.status, StatusCode::CONFLICT, "{}", again.body);
    assert_eq!(again.body["code"], "lifecycle_conflict");
    assert_eq!(cell.anchor(&id).await, anchor);
    assert_eq!(cell.nodes[1].restores.sent.lock().len(), 1);
}
