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
use support::acts::{Act, Acts};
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

/// The source tells the end of its handoff until it hears that the store has it: one the store did
/// not write is no `204`.
#[tokio::test]
async fn the_end_of_a_move_that_the_store_did_not_write_is_not_taken() {
    let (cell, sandbox) = cell().await;
    let source = &cell.nodes[0];
    let started = migrate(&cell, &sandbox, "one", None).await;
    holds(&cell.nodes[1], 1).await;
    let way = Faulty::new(&cell);
    let text = config_text(cell.dir.path(), MIGRATION);
    let replica = cell.replica_of(&way, &text).await;
    let report = async |replica: &Arc<ApiServer>| {
        let body = json!({
            "operation_id": started["migration_id"],
            "sandbox_id": sandbox.to_string(),
            "failure": "expired",
            "outcome": "running_on_source",
            "message": "m",
        });
        let (path, token) = ("/internal/v1/archives:fail", Some(&*source.identity_token));
        call_at(
            &replica.router(),
            Method::POST,
            path,
            token,
            Some(body),
            &[],
        )
        .await
    };
    let status = async || status_of(&cell, &started).await["status"].clone();
    for (fault, written) in [(Fault::Unreached, false), (Fault::AnswerLost, true)] {
        // The operation is read, and then its end is written.
        way.arm(1, fault);
        let lost = report(&replica).await;
        let calls = way.take();
        assert!(calls[1].contains("migration-failure"), "{calls:?}");
        assert_eq!(
            lost.status,
            StatusCode::SERVICE_UNAVAILABLE,
            "{}",
            lost.body
        );
        assert_eq!(lost.body["retryable"], true, "{}", lost.body);
        assert_eq!(status().await == "failed", written, "{fault:?}");
    }
    let ended = status_of(&cell, &started).await;
    let taken = report(&cell.server).await;
    assert_eq!(taken.status, StatusCode::NO_CONTENT, "{}", taken.body);
    assert_eq!(status_of(&cell, &started).await, ended, "told twice");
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

/// Asks `replica` for a move whose body has `more` beside the sandbox.
async fn ask(cell: &Cell, sandbox: &SandboxId, key: &str, more: Value) -> Reply {
    let mut body = json!({"sandbox_id": sandbox, "target_node_id": null, "source_node_id": null});
    let fields = more.as_object().unwrap().clone();
    body.as_object_mut().unwrap().extend(fields);
    let (path, token) = ("/internal/v1/migrations", Some(MIGRATOR_TOKEN));
    let key = [("idempotency-key", key)];
    cell.call_with(Method::POST, path, token, Some(body), &key)
        .await
}

/// The operation of the move that `key` asks for, as the store has it.
async fn stored(cell: &Cell, sandbox: &SandboxId, key: &str) -> Option<Value> {
    let operation = OperationId::mutation(sandbox.tenant(), "migrations", key).uuid();
    let path = format!("/internal/v1/operations/{operation}");
    let (status, view) = cell.store_call(Method::GET, &path, Value::Null).await;
    status.is_success().then_some(view)
}

/// No node was told anything of a move.
fn assert_nobody_heard(cell: &Cell) {
    for node in &cell.nodes {
        let verbs: Vec<_> = node.verbs.lock().iter().map(|(v, _)| v.clone()).collect();
        assert_eq!(verbs, [""; 0], "{}", node.node_id);
    }
}

#[tokio::test]
async fn a_sandbox_that_cannot_move_starts_no_migration() {
    use agentrun_internal_api::models::NodeSandboxLifecycle::{PausedLocalReady, Resuming};
    // From a node that does not have it.
    let (cell, sandbox) = cell().await;
    let elsewhere = ask(&cell, &sandbox, "one", json!({"source_node_id": "nodeb"})).await;
    assert_eq!(elsewhere.status, StatusCode::CONFLICT);
    assert_eq!(elsewhere.body["code"], "lifecycle_conflict");
    // While it is on its way from one state to another.
    let state = |state| {
        let mut records = cell.nodes[0].records.lock();
        records.get_mut(&sandbox.to_string()).unwrap().state = state;
    };
    state(Resuming);
    let resuming = ask(&cell, &sandbox, "one", json!({})).await;
    assert_eq!(resuming.status, StatusCode::CONFLICT, "{}", resuming.body);
    // While it keeps versions of a disk, which stay on their node.
    for (data_disk, root) in [(true, false), (false, true)] {
        let keeps = |kept| {
            let mut records = cell.nodes[0].records.lock();
            let record = records.get_mut(&sandbox.to_string()).unwrap();
            record.state = agentrun_internal_api::models::NodeSandboxLifecycle::Running;
            record.kept_versions = kept;
        };
        keeps(Some(agentrun_internal_api::models::NodeKeptVersions {
            data_disk,
            root,
        }));
        let versions = ask(&cell, &sandbox, "one", json!({})).await;
        keeps(None);
        assert_eq!(versions.status, StatusCode::CONFLICT, "{}", versions.body);
        let message = versions.body["message"].as_str().unwrap();
        assert!(message.contains("node_local"), "{message}");
    }
    assert_eq!(stored(&cell, &sandbox, "one").await, None);
    assert_nobody_heard(&cell);

    // A paused one moves as it is: nothing is copied while it runs.
    state(PausedLocalReady);
    let paused = ask(&cell, &sandbox, "one", json!({})).await;
    assert_eq!(paused.status, StatusCode::ACCEPTED, "{}", paused.body);
    is_sent(&cell.nodes[0], 1, "a paused sandbox moves").await;
    assert_eq!(plan_at(&cell.nodes[0])["mode"], json!({"kind": "paused"}));

    // One that no node has.
    let gone = cell.nodes[0].attempt(sandbox.tenant(), OperationId::new_create());
    let unknown = ask(&cell, &gone, "two", json!({})).await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND, "{}", unknown.body);
    assert_eq!(stored(&cell, &gone, "two").await, None);
}

/// The plan of the handoff that `node` was sent.
fn plan_at(node: &FakeNode) -> Value {
    let verbs = node.verbs.lock();
    let mut pauses = verbs.iter().filter(|(verb, _)| verb == "pause");
    pauses.next().unwrap().1["handoff"].clone()
}

#[tokio::test]
async fn the_source_is_sent_the_rounds_that_the_settings_give_and_the_request_s_word_on_time() {
    for (asked, on_timeout) in [
        (json!({}), "abort"),
        (json!({"on_timeout": "force_complete"}), "force_complete"),
    ] {
        let (cell, sandbox) = cell().await;
        let started = ask(&cell, &sandbox, "one", asked).await;
        assert_eq!(started.status, StatusCode::ACCEPTED, "{}", started.body);
        let source = &cell.nodes[0];
        is_sent(source, 1, "the source hears of it").await;
        let plan = plan_at(source);
        assert_eq!(plan["target"]["node_id"], "nodeb");
        assert_eq!(
            plan["mode"],
            json!({
                "kind": "running", "stop_timeout_secs": 120,
                "rounds": {
                    "max_rounds": 8, "residual_mib": 32, "residual_ms": 200,
                    "budget_secs": 30, "on_timeout": on_timeout,
                },
            })
        );
    }
}

/// The room is kept as long as the move may take, and somewhat longer.
#[tokio::test]
async fn the_target_holds_room_before_the_source_stops_its_guest() {
    let (cell, sandbox) = cell().await;
    let peers = Acts::over(&cell);
    migrate(&cell, &sandbox, "one", None).await;
    is_sent(&cell.nodes[0], 1, "the source hears of it").await;
    let calls = peers.take();
    let at = |call: &str| calls.iter().position(|c| c == call);
    let hold = at("nodeb POST hold-inbound").unwrap();
    assert!(hold < at("nodea POST pause").unwrap(), "{calls:?}");
    assert_eq!(at("nodeb POST release-inbound"), None, "{calls:?}");
    let verbs = cell.nodes[1].verbs.lock().clone();
    assert_eq!(verbs[0].1["ceiling_secs"], 780, "{verbs:?}");

    // One that has none after all: the guest is not stopped for nothing.
    let (cell, sandbox) = self::cell().await;
    let peers = Acts::over(&cell);
    let full = Act::Refuse(
        StatusCode::SERVICE_UNAVAILABLE,
        "capacity_unavailable",
        true,
    );
    peers.next("nodeb POST hold-inbound", full);
    let started = migrate(&cell, &sandbox, "one", None).await;
    let ended = ended(&cell, &started).await;
    assert_eq!(ended["error"]["reason"], "no_target", "{ended}");
    assert_eq!(ended["outcome"], "running_on_source", "{ended}");
    assert_eq!(handoffs_at(&cell.nodes[0]).len(), 0);
}

/// The migration once it has ended, for at most 5 s.
async fn ended(cell: &Cell, migration: &Value) -> Value {
    for _ in 0..500 {
        let status = status_of(cell, migration).await;
        if status["status"] == "failed" || status["status"] == "completed" {
            return status;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{}", status_of(cell, migration).await);
}

/// The guest's memory goes from node to node over their peer endpoints.
#[tokio::test]
async fn a_sandbox_moves_only_between_nodes_that_reach_each_other() {
    for without in [0, 1] {
        let (cell, sandbox) = cell().await;
        let node = &cell.nodes[without];
        let mut registration = node.registration();
        registration.as_object_mut().unwrap().remove("peer");
        let path = "/internal/v1/nodes/register";
        let token = Some(node.identity_token.as_str());
        let registered = cell
            .call(Method::POST, path, token, Some(registration))
            .await;
        assert_eq!(registered.status, StatusCode::OK, "{}", registered.body);
        let registry = cell.server.state().service.owner().registry();
        registry.refresh().await.unwrap();
        for (key, target) in [("one", None), ("two", Some("nodeb"))] {
            let started = migrate(&cell, &sandbox, key, target).await;
            let ended = ended(&cell, &started).await;
            assert_eq!(ended["error"]["reason"], "no_target", "{ended}");
            assert_eq!(ended["outcome"], "running_on_source", "{ended}");
        }
        assert_nobody_heard(&cell);
    }
}

/// It is moved from where the migrator saw it, or not at all.
#[tokio::test]
async fn a_sandbox_that_went_elsewhere_after_the_acceptance_is_not_moved_again() {
    let (cell, sandbox) = cell().await;
    let way = Faulty::new(&cell);
    let text = config_text(cell.dir.path(), MIGRATION);
    let replica = cell.replica_of(&way, &text).await;
    // It stops right after it accepted the move.
    way.arm(2, Fault::Stopped);
    let first = way.drive(async {
        migrate_at(&replica, &sandbox, "one", None).await;
        std::future::pending::<()>().await;
    });
    first.await;
    assert!(way.take()[2].ends_with("POST operations"));
    // Its own node archived the sandbox, and a resume had it run on the other one.
    let [home, away] = [&cell.nodes[0], &cell.nodes[1]];
    cell.archive(home, &sandbox, None).await;
    let anchor = cell.assign(&sandbox, away, OperationId::new_create()).await;
    away.restored(&sandbox, &anchor);
    cell.confirm(&sandbox).await;

    let again = migrate(&cell, &sandbox, "one", None).await;
    let ended = ended(&cell, &again).await;
    assert_eq!(ended["error"]["reason"], "operation_in_flight", "{ended}");
    assert_eq!(ended["outcome"], Value::Null, "{ended}");
    assert_eq!(handoffs_at(home).len() + handoffs_at(away).len(), 0);
    assert!(away.runs(&sandbox));
}

#[tokio::test]
async fn a_migration_that_is_none_is_not_found_and_an_early_advance_tells_nobody_anything() {
    let (cell, sandbox) = cell().await;
    // The operation of an archived pause is no migration.
    let path = format!("/v1/sandboxes/{sandbox}:pause");
    let body = Some(json!({"retention": "archived"}));
    let headers = [("idempotency-key", "p")];
    let paused = cell
        .call_with(Method::POST, &path, Some(TENANT_TOKEN), body, &headers)
        .await;
    assert_eq!(paused.status, StatusCode::ACCEPTED, "{}", paused.body);
    let other = paused.body["operation_id"].as_str().unwrap().to_owned();
    for id in [other, "0".repeat(31) + "9"] {
        let path = format!("/internal/v1/migrations/{id}");
        for (method, path) in [
            (Method::GET, path.clone()),
            (Method::POST, format!("{path}:advance")),
            (Method::POST, format!("{path}:abort")),
        ] {
            let reply = cell.call(method, &path, Some(MIGRATOR_TOKEN), None).await;
            assert_eq!(
                reply.status,
                StatusCode::NOT_FOUND,
                "{path}: {}",
                reply.body
            );
        }
    }

    // The source has not committed: whatever comes next is its own.
    let (cell, sandbox) = self::cell().await;
    let started = migrate(&cell, &sandbox, "one", None).await;
    assert_eq!(started["status"], "accepted", "{started}");
    assert_eq!(started["error"], Value::Null, "{started}");
    is_sent(&cell.nodes[0], 1, "the source hears of it").await;
    let peers = Acts::over(&cell);
    let id = started["migration_id"].as_str().unwrap();
    let path = format!("/internal/v1/migrations/{id}:advance");
    let advanced = cell
        .call(Method::POST, &path, Some(MIGRATOR_TOKEN), None)
        .await;
    assert_eq!(advanced.status, StatusCode::OK, "{}", advanced.body);
    assert_eq!(advanced.body["status"], "accepted", "{}", advanced.body);
    let calls = peers.take();
    assert!(
        calls.iter().all(|c| c.starts_with("store GET")),
        "{calls:?}"
    );
}

/// A guest's memory is copied in rounds while it runs; the target fetches each from the source.
#[tokio::test]
async fn a_round_goes_to_the_target_of_the_move_and_to_nobody_else() {
    let (cell, sandbox) = cell().await;
    let started = migrate(&cell, &sandbox, "one", None).await;
    is_sent(&cell.nodes[0], 1, "the source hears of it").await;
    let chain = |byte: &str| format!("sha256:{}", byte.repeat(32));
    let own = agentrun_identity::ArtifactId::new_v7(false, sandbox.tenant()).to_string();
    let base = json!({"layers": 2, "image": chain("cc"), "image_size": 4_096});
    let round = json!({
        "migration_id": started["migration_id"], "sandbox_id": sandbox, "artifact_id": own,
        "round": 2, "memory_chain": chain("ab"), "rootfs_chain": chain("bb"),
        "rootfs_base": base, "deadline_at": support::life::now_ms() + 10_000,
    });
    let peers = Acts::over(&cell);
    let fetched = json!({"objects": 3, "bytes": 8_192, "fetched_bytes": 4_096});
    peers.next("nodeb POST prefetch", Act::Say(fetched.clone()));
    let send = async |node: usize, body: &Value| {
        let token = Some(cell.nodes[node].identity_token.as_str());
        let path = "/internal/v1/archives:handoff-round";
        cell.call(Method::POST, path, token, Some(body.clone()))
            .await
    };
    let relayed = send(0, &round).await;
    assert_eq!(relayed.status, StatusCode::OK, "{}", relayed.body);
    assert_eq!(relayed.body, fetched);
    let calls = peers.take();
    let asked = |calls: &[String]| calls.iter().filter(|c| c.ends_with("prefetch")).count();
    assert_eq!(asked(&calls), 1, "{calls:?}");

    let other = cell.create().await;
    let foreign = agentrun_identity::TenantId::parse("tzzzzzz9").unwrap();
    let foreign = agentrun_identity::ArtifactId::new_v7(false, foreign).to_string();
    let with = |field: &str, value: Value| {
        let mut round = round.clone();
        round[field] = value;
        round
    };
    for (node, body, status) in [
        (1, round.clone(), StatusCode::FORBIDDEN),
        (0, with("sandbox_id", json!(other)), StatusCode::NOT_FOUND),
        (
            0,
            with("artifact_id", json!(foreign)),
            StatusCode::FORBIDDEN,
        ),
    ] {
        let refused = send(node, &body).await;
        assert_eq!(refused.status, status, "{}", refused.body);
    }
    let id = started["migration_id"].as_str().unwrap();
    let path = format!("/internal/v1/migrations/{id}:abort");
    cell.call(Method::POST, &path, Some(MIGRATOR_TOKEN), None)
        .await;
    let late = send(0, &round).await;
    assert_eq!(late.status, StatusCode::CONFLICT, "{}", late.body);
    assert_eq!(asked(&peers.take()), 0);
}
