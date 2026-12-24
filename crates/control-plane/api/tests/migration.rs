//! A migration before its commit, against a real control store and two fake nodes: which node
//! it asks for room, that a migration that moved nothing leaves no room held, and that one whose
//! replica stopped is started again.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use agentrun_cp_api::clock::SystemClock;
use agentrun_cp_api::server::ApiServer;
use agentrun_cp_placement::planner::StartAnswer;
use agentrun_identity::{OperationId, SandboxId};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use support::life::{Ahead, Fault, Faulty};
use support::*;

const MIGRATION: &str = r#"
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

/// A cell that offers migration, with a sandbox on its first node, `nodea`.
async fn cell() -> (Cell, SandboxId) {
    let cell = Cell::with(store_router(), MIGRATION).await;
    let sandbox = cell.create().await;
    (cell, sandbox)
}

async fn migrate(cell: &Cell, sandbox: &SandboxId, key: &str, target: Option<&str>) -> Value {
    migrate_at(&cell.server, sandbox, key, target).await.body
}

async fn migrate_at(
    replica: &Arc<ApiServer>,
    sandbox: &SandboxId,
    key: &str,
    target: Option<&str>,
) -> Reply {
    let body = json!({
        "sandbox_id": sandbox.to_string(),
        "target_node_id": target,
        "source_node_id": null,
    });
    let reply = call_at(
        &replica.router(),
        Method::POST,
        "/internal/v1/migrations",
        Some(MIGRATOR_TOKEN),
        Some(body),
        &[("idempotency-key", key)],
    )
    .await;
    assert_eq!(reply.status, StatusCode::ACCEPTED, "{}", reply.body);
    reply
}

/// The handoffs that `node` was sent, by the operation of their pause.
fn handoffs_at(node: &FakeNode) -> Vec<String> {
    let verbs = node.verbs.lock();
    let pauses = verbs.iter().filter(|(verb, _)| verb == "pause");
    pauses
        .map(|(_, body)| {
            body["mutation"]["operation_id"]
                .as_str()
                .unwrap()
                .to_owned()
        })
        .collect()
}

/// Waits, for at most 5 s, until `node` was sent `count` handoffs or more.
async fn is_sent(node: &FakeNode, count: usize, why: &str) {
    for _ in 0..500 {
        if handoffs_at(node).len() >= count {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{why}: {:?}", handoffs_at(node));
}

/// Waits, for at most 5 s, until `node` holds room for `count` moves.
async fn holds(node: &FakeNode, count: usize) {
    for _ in 0..500 {
        if node.inbound.lock().len() == count {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!(
        "{} holds room for {} moves, not for {count}",
        node.node_id,
        node.inbound.lock().len()
    );
}

#[tokio::test]
async fn a_move_its_source_rolled_back_gives_the_target_its_room_back() {
    let (cell, sandbox) = cell().await;
    let [source, target] = [&cell.nodes[0], &cell.nodes[1]];
    let started = migrate(&cell, &sandbox, "one", None).await;
    assert_eq!(started["target_node_id"], "nodeb");
    holds(target, 1).await;

    let failed = cell
        .call(
            Method::POST,
            "/internal/v1/archives:fail",
            Some(&source.identity_token),
            Some(json!({
                "operation_id": started["migration_id"],
                "sandbox_id": sandbox.to_string(),
                "failure": "expired",
                "outcome": "running_on_source",
                "message": "the source could not commit before its stop timeout",
            })),
        )
        .await;
    assert_eq!(failed.status, StatusCode::NO_CONTENT, "{}", failed.body);
    holds(target, 0).await;
}

#[tokio::test]
async fn an_aborted_move_gives_the_target_its_room_back() {
    let (cell, sandbox) = cell().await;
    let target = &cell.nodes[1];
    let started = migrate(&cell, &sandbox, "one", None).await;
    holds(target, 1).await;
    let id = started["migration_id"].as_str().unwrap();
    let aborted = cell
        .call(
            Method::POST,
            &format!("/internal/v1/migrations/{id}:abort"),
            Some(MIGRATOR_TOKEN),
            None,
        )
        .await;
    assert_eq!(aborted.status, StatusCode::OK, "{}", aborted.body);
    assert_eq!(aborted.body["status"], "failed");
    holds(target, 0).await;
}

#[tokio::test]
async fn a_full_node_is_asked_only_where_the_migrator_names_it() {
    let (cell, sandbox) = cell().await;
    let target = &cell.nodes[1];
    // The sandbox takes 4,096 MiB of disk.
    *cell.placer.facts.lock() = vec![stated(target, 4_095)];
    let unplaced = migrate(&cell, &sandbox, "one", None).await;
    assert_eq!(unplaced["status"], "failed");
    assert_eq!(unplaced["error"]["reason"], "no_target");
    assert_eq!(unplaced["outcome"], "running_on_source");
    assert_eq!(target.inbound_asked.load(Ordering::SeqCst), 0);

    // The node's own ledger answers for a node that is named.
    let named = migrate(&cell, &sandbox, "two", Some("nodeb")).await;
    assert_eq!(named["target_node_id"], "nodeb");
    holds(target, 1).await;

    // Room again: chosen.
    let (cell, sandbox) = self::cell().await;
    let target = &cell.nodes[1];
    *cell.placer.facts.lock() = vec![stated(target, 4_096)];
    let placed = migrate(&cell, &sandbox, "one", None).await;
    assert_eq!(placed["target_node_id"], "nodeb");
    holds(target, 1).await;
    // The placement step was told of the room it asked and of the answer.
    let asked = cell.placer.starts.lock().clone();
    assert_eq!(asked, [(target.key(), Some(StartAnswer::Started))]);
}

/// Whether the source was sent the handoff's pause: the node ran it.
fn handed_off(node: &FakeNode, sandbox: &SandboxId) -> bool {
    node.records.lock()[&sandbox.to_string()].state
        == agentrun_internal_api::models::NodeSandboxLifecycle::PausedLocalReady
}

async fn status_of(cell: &Cell, migration: &Value) -> Value {
    let id = migration["migration_id"].as_str().unwrap();
    let reply = cell
        .call(
            Method::GET,
            &format!("/internal/v1/migrations/{id}"),
            Some(MIGRATOR_TOKEN),
            None,
        )
        .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    reply.body
}

#[tokio::test]
async fn a_source_that_restarts_is_sent_its_handoff_once_it_is_back() {
    let (cell, sandbox) = cell().await;
    let [source, target] = [&cell.nodes[0], &cell.nodes[1]];
    // Its control process is down, then listens and recovers, then serves.
    source.recovering.store(true, Ordering::SeqCst);
    let started = migrate(&cell, &sandbox, "one", None).await;
    holds(target, 1).await;
    for _ in 0..2 {
        cell.transport.remove(&source.origin);
        tokio::time::sleep(Duration::from_millis(700)).await;
        cell.transport.serve(&source.origin, source.router());
        tokio::time::sleep(Duration::from_millis(700)).await;
    }
    assert_eq!(status_of(&cell, &started).await["status"], "accepted");
    assert_eq!(target.inbound.lock().len(), 1, "the room waits for it");
    assert!(!handed_off(source, &sandbox));
    source.recovering.store(false, Ordering::SeqCst);
    for _ in 0..500 {
        if handed_off(source, &sandbox) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(handed_off(source, &sandbox));
    assert_eq!(status_of(&cell, &started).await["status"], "accepted");
}

#[tokio::test]
async fn a_source_that_comes_back_after_the_move_was_aborted_is_sent_nothing() {
    let (cell, sandbox) = cell().await;
    let [source, target] = [&cell.nodes[0], &cell.nodes[1]];
    source.recovering.store(true, Ordering::SeqCst);
    let started = migrate(&cell, &sandbox, "one", None).await;
    holds(target, 1).await;
    let id = started["migration_id"].as_str().unwrap();
    let aborted = cell
        .call(
            Method::POST,
            &format!("/internal/v1/migrations/{id}:abort"),
            Some(MIGRATOR_TOKEN),
            None,
        )
        .await;
    assert_eq!(aborted.status, StatusCode::OK, "{}", aborted.body);
    holds(target, 0).await;
    // One retry may have been under way as the move ended; none follows it.
    tokio::time::sleep(Duration::from_millis(1_100)).await;
    source.recovering.store(false, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(1_100)).await;
    assert!(!handed_off(source, &sandbox));
    assert_eq!(
        status_of(&cell, &started).await["error"]["reason"],
        "aborted"
    );
}

#[tokio::test]
async fn a_repeat_starts_a_migration_whose_replica_stopped() {
    // The store's word on the key, the owner's record, the acceptance, the room, the handoff.
    for at in 0..5 {
        let (cell, sandbox) = cell().await;
        let source = &cell.nodes[0];
        let way = Faulty::new(&cell);
        let text = config_text(cell.dir.path(), MIGRATION);
        let replica = cell.replica_of(&way, &text).await;
        way.arm(at, Fault::Stopped);
        let first = way.drive(async {
            migrate_at(&replica, &sandbox, "one", None).await;
            std::future::pending::<()>().await;
        });
        first.await;
        let calls = way.take();
        let case = format!("after {calls:?}");
        assert_eq!(calls.len(), at + 1, "{case}");

        let again = migrate(&cell, &sandbox, "one", None).await;
        is_sent(source, 1, &case).await;
        // Every delivery names the same pause, which the source does once.
        let mut sent = handoffs_at(source);
        sent.dedup();
        assert_eq!(sent.len(), 1, "{case}: {sent:?}");
        assert_eq!(cell.nodes[1].inbound.lock().len(), 1, "{case}");
        let status = status_of(&cell, &again).await;
        assert_ne!(status["status"], "failed", "{case}: {status}");
    }
}

#[tokio::test]
async fn an_advance_starts_a_migration_that_nobody_repeats() {
    let (cell, sandbox) = cell().await;
    let source = &cell.nodes[0];
    let way = Faulty::new(&cell);
    let text = config_text(cell.dir.path(), MIGRATION);
    let replica = cell.replica_of(&way, &text).await;
    // It stops once the target holds room.
    way.arm(3, Fault::Stopped);
    let first = way.drive(async {
        migrate_at(&replica, &sandbox, "one", None).await;
        std::future::pending::<()>().await;
    });
    first.await;
    assert!(way.take()[3].ends_with("hold-inbound"));
    let operation = OperationId::mutation(sandbox.tenant(), "migrations", "one").uuid();
    let advance = async |replica: &Arc<ApiServer>| {
        let path = format!("/internal/v1/migrations/{operation}:advance");
        let token = Some(MIGRATOR_TOKEN);
        let reply = call_at(&replica.router(), Method::POST, &path, token, None, &[]).await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    };
    // A start may be under way elsewhere.
    advance(&cell.server).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(handoffs_at(source).len(), 0);

    let clock = Arc::new(Ahead(SystemClock::new(), 31_000));
    let way = Faulty::new(&cell);
    let later = cell.replica_at(&way, &text, clock).await;
    advance(&later).await;
    is_sent(source, 1, "the start was lost").await;
}

#[tokio::test]
async fn a_migration_whose_sandbox_went_is_ended_by_its_repeat() {
    let (cell, sandbox) = cell().await;
    let way = Faulty::new(&cell);
    let text = config_text(cell.dir.path(), MIGRATION);
    let replica = cell.replica_of(&way, &text).await;
    way.arm(3, Fault::Stopped);
    let first = way.drive(async {
        migrate_at(&replica, &sandbox, "one", None).await;
        std::future::pending::<()>().await;
    });
    first.await;
    holds(&cell.nodes[1], 1).await;
    let killed = cell
        .call_with(
            Method::DELETE,
            &format!("/v1/sandboxes/{sandbox}"),
            Some(TENANT_TOKEN),
            None,
            &[("idempotency-key", "k")],
        )
        .await;
    assert!(killed.status.is_success(), "{}", killed.body);
    let again = migrate(&cell, &sandbox, "one", None).await;
    holds(&cell.nodes[1], 0).await;
    let status = status_of(&cell, &again).await;
    assert_eq!(status["error"]["reason"], "sandbox_ended", "{status}");
    assert_eq!(handoffs_at(&cell.nodes[0]).len(), 0);
}

#[tokio::test]
async fn the_end_of_a_start_reaches_a_store_that_was_away() {
    let (cell, sandbox) = cell().await;
    let way = Faulty::new(&cell);
    let text = config_text(cell.dir.path(), MIGRATION);
    let replica = cell.replica_of(&way, &text).await;
    // The target is away, and so is the store when it is to be told of it.
    way.arm(4, Fault::Unreached);
    cell.transport.remove(&cell.nodes[1].origin);
    let started = migrate_at(&replica, &sandbox, "one", None).await.body;
    for _ in 0..500 {
        if status_of(&cell, &started).await["status"] == "failed" {
            let calls = way.take();
            assert!(calls[4].ends_with("migration-failure"), "{calls:?}");
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{:?}", way.take());
}
