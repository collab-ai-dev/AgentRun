//! A migration before its commit, against a real control store and two fake nodes: which node
//! it asks for room, and that a migration that moved nothing leaves no room held.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use agentrun_identity::SandboxId;
use agentrun_scheduling::{
    DISK, DomainId, MEMORY, NATIVE_NETWORK_SLOTS, NodeSnapshot, PressureLevel, ResourceVector,
    SANDBOX, VCPU,
};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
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
    let body = json!({
        "sandbox_id": sandbox.to_string(),
        "target_node_id": target,
        "source_node_id": null,
    });
    let reply = cell
        .call_with(
            Method::POST,
            "/internal/v1/migrations",
            Some(MIGRATOR_TOKEN),
            Some(body),
            &[("idempotency-key", key)],
        )
        .await;
    assert_eq!(reply.status, StatusCode::ACCEPTED, "{}", reply.body);
    reply.body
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

/// What the placement step states of `node`, with `disk_mib` of its disk free.
fn stated(node: &FakeNode, disk_mib: u64) -> Arc<NodeSnapshot> {
    let vector = |disk_mib: u64| {
        ResourceVector::of(&[
            (SANDBOX, 100),
            (NATIVE_NETWORK_SLOTS, 100),
            (VCPU, 16_000),
            (MEMORY, 64 << 30),
            (DISK, disk_mib << 20),
        ])
        .unwrap()
    };
    Arc::new(NodeSnapshot {
        key: node.key(),
        domain: DomainId::default_domain(),
        kind: None,
        tag: agentrun_identity::NodeTag::from_value(1).unwrap(),
        live: true,
        placeable: true,
        operator_drain: false,
        capabilities: Vec::new(),
        cpu_templates: Vec::new(),
        restore_formats: Vec::new(),
        origins: Vec::new(),
        memory_backends: Vec::new(),
        withdrawn_memory_backends: Vec::new(),
        root_realizations: Vec::new(),
        withdrawn_root_realizations: Vec::new(),
        agent_wire_majors: Vec::new(),
        mounts: Vec::new(),
        catalog: Vec::new(),
        allocatable: vector(1 << 20),
        free: vector(disk_mib),
        pressure: PressureLevel::Normal,
        traffic_degraded: false,
        holdings: None,
        holdings_revision: 1,
        images: BTreeMap::new(),
        capacity_revision: 1,
        host_memory: None,
        warm_stock: BTreeMap::new(),
        refusals: std::sync::Arc::default(),
    })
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
