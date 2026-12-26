//! A sandbox handed from node to node, against a real control store and fake nodes, whose source
//! is this test: from the source's commit to the run on another node.
//!
//! | The replica stops, or an answer is lost, after | The source | The sandbox |
//! |---|---|---|
//! | the target held the closure | commits again | is on the target |
//! | the store committed | commits again, and hears that it did | is on the target |
//! | the target restored it | has its answer | is on the target |
//! | the confirm | has its answer | is on the target |
//!
//! Whatever goes wrong, one node runs the sandbox in the end, and none ran it beside another.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_api::server::ApiServer;
use agentrun_identity::SandboxId;
use agentrun_internal_api::models as internal;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use support::acts::{Act, Acts};
use support::life::{Fault, Faulty, archive_commit, now_ms};
use support::restores::{Next, Stands};
use support::*;

/// Migration with four attempts, and two nodes more than each cell has.
const WIDE: &str = r#"
[migration]
token_file = "/s/migrator"
deadline_secs = 600
stop_timeout_secs = 120
restore_lease_secs = 120
retry_attempts = 4
retry_window_secs = 600
rounds = 0
round_residual_mib = 32
round_residual_ms = 200
rounds_secs = 30
hold_margin_secs = 180

[[nodes]]
node_id = "nodec"
instance_uid = "00000000000000000000000000000003"
identity_token_file = "/s/nodec-id"
control_token_file = "/s/nodec-control"

[[nodes]]
node_id = "noded"
instance_uid = "00000000000000000000000000000004"
identity_token_file = "/s/noded-id"
control_token_file = "/s/noded-control"
"#;

/// A sandbox on `nodea` that is on its way to `nodeb`: its source stopped it, and commits.
struct Move {
    cell: Cell,
    sandbox: SandboxId,
    migration: String,
    commit: Value,
}

impl Move {
    async fn begin() -> Self {
        let more = [
            FakeNode::new(3, "nodec", "node0003"),
            FakeNode::new(4, "noded", "node0004"),
        ];
        let mut cell = Cell::with_secrets(store_router(), WIDE, |secrets| {
            for node in &more {
                let path = format!("/s/{}", node.node_id);
                secrets.put(format!("{path}-id"), node.identity_token.clone());
                secrets.put(format!("{path}-control"), node.control_token.clone());
            }
        })
        .await;
        for node in more {
            cell.transport.serve(node.origin.clone(), node.router());
            cell.placer.facts.lock().push(stated(&node, 1 << 20));
            let registered = cell
                .call(
                    Method::POST,
                    "/internal/v1/nodes/register",
                    Some(&node.identity_token),
                    Some(node.registration()),
                )
                .await;
            assert_eq!(registered.status, StatusCode::OK, "{}", registered.body);
            cell.nodes.push(node);
        }
        let sandbox = cell.create().await;
        let body =
            json!({"sandbox_id": sandbox, "target_node_id": "nodeb", "source_node_id": null});
        let started = cell
            .call_with(
                Method::POST,
                "/internal/v1/migrations",
                Some(MIGRATOR_TOKEN),
                Some(body),
                &[("idempotency-key", "move")],
            )
            .await;
        assert_eq!(started.status, StatusCode::ACCEPTED, "{}", started.body);
        let source = Arc::clone(&cell.nodes[0]);
        let plan = eventually("the source hears of its handoff", async || {
            let verbs = source.verbs.lock();
            let pause = verbs.iter().find(|(verb, _)| verb == "pause");
            pause.map(|(_, body)| body["handoff"].clone())
        })
        .await;
        let commit = commit_of(&source, &sandbox, &plan);
        Move {
            cell,
            sandbox,
            migration: started.body["migration_id"].as_str().unwrap().to_owned(),
            commit,
        }
    }

    fn node(&self, index: usize) -> &Arc<FakeNode> {
        &self.cell.nodes[index]
    }

    /// The source commits at `replica`; what it is told, and whether that ends its waiting.
    async fn commit_at(&self, replica: &Arc<ApiServer>) -> Reply {
        let source = self.node(0);
        let reply = call_at(
            &replica.router(),
            Method::POST,
            "/internal/v1/archives:handoff",
            Some(&source.identity_token),
            Some(self.commit.clone()),
            &[],
        )
        .await;
        match reply.body["outcome"].as_str() {
            Some("committed") => source.moved_away(&self.sandbox),
            Some(_) => {
                let mut records = source.records.lock();
                let record = records.get_mut(&self.sandbox.to_string()).unwrap();
                record.state = internal::NodeSandboxLifecycle::Running;
            }
            None => {}
        }
        reply
    }

    async fn commit(&self) -> Reply {
        self.commit_at(&self.cell.server).await
    }

    /// What the admin worker asks of any replica while the handoff is open.
    async fn advance_at(&self, replica: &Arc<ApiServer>) -> Reply {
        call_at(
            &replica.router(),
            Method::POST,
            &format!("/internal/v1/migrations/{}:advance", self.migration),
            Some(MIGRATOR_TOKEN),
            None,
            &[],
        )
        .await
    }

    /// The migration as it ended.
    async fn ended(&self) -> Value {
        let path = format!("/internal/v1/migrations/{}", self.migration);
        eventually("the migration ends", async || {
            let view = self
                .cell
                .call(Method::GET, &path, Some(MIGRATOR_TOKEN), None)
                .await;
            let ended = matches!(view.body["status"].as_str(), Some("completed" | "failed"));
            ended.then_some(view.body)
        })
        .await
    }

    /// The tenant's resume.
    async fn resume_at(&self, replica: &Arc<ApiServer>) -> Reply {
        let path = format!("/v1/sandboxes/{}:resume", self.sandbox);
        let (token, key) = (Some(TENANT_TOKEN), [("idempotency-key", "r-1")]);
        let (router, body) = (replica.router(), Some(json!({})));
        call_at(&router, Method::POST, &path, token, body, &key).await
    }

    fn runs_at(&self) -> Vec<&str> {
        let nodes = self.cell.nodes.iter();
        let running = nodes.filter(|node| {
            let records = node.records.lock();
            let record = records.get(&self.sandbox.to_string());
            record.is_some_and(|r| r.state == internal::NodeSandboxLifecycle::Running)
        });
        running.map(|node| node.node_id.as_str()).collect()
    }

    /// Another replica of the cell.
    async fn replica(&self, way: &Faulty) -> Arc<ApiServer> {
        self.cell
            .replica_of(way, &config_text(self.cell.dir.path(), WIDE))
            .await
    }
}

/// What the source commits of the handoff that `plan` orders: its nodes alone hold the checkpoint.
fn commit_of(source: &FakeNode, sandbox: &SandboxId, plan: &Value) -> Value {
    let record = source.records.lock()[&sandbox.to_string()].clone();
    let mut commit = archive_commit(source, &record, sandbox, None)["commit"].clone();
    commit["operation_id"] = Value::Null;
    commit["commit_not_after"] = json!(now_ms() + 100_000);
    let artifact = &mut commit["artifact"];
    let root = artifact["object_digests"][0].clone();
    for at_origin in ["durable_locations", "copies", "object_digests"] {
        artifact[at_origin] = json!([]);
    }
    artifact["object_count"] = json!(0);
    json!({
        "commit": commit, "handoff": plan, "source_ms": 20,
        "peers": {
            "root": root,
            "holders": [{"node_id": source.node_id, "instance_uid": source.instance}],
        },
    })
}

/// Asks until there is an answer, for at most 5 s.
async fn eventually<T>(what: &str, mut ask: impl AsyncFnMut() -> Option<T>) -> T {
    for _ in 0..500 {
        if let Some(answer) = ask().await {
            return answer;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("not within 5 s: {what}");
}

#[tokio::test]
async fn a_stopped_guest_waits_for_three_calls() {
    let moved = Move::begin().await;
    let way = Faulty::new(&moved.cell);
    let replica = moved.replica(&way).await;
    way.take();
    let committed = moved.commit_at(&replica).await;
    assert_eq!(committed.body["outcome"], "committed", "{}", committed.body);
    let ended = moved.ended().await;
    assert_eq!(ended["status"], "completed", "{ended}");
    assert_eq!(ended["target_node_id"], "nodeb");
    assert_eq!(ended["stop"]["source_ms"], 20, "{ended}");
    assert!(ended["stop"]["after_commit_ms"].is_u64(), "{ended}");
    assert_eq!(
        way.take(),
        [
            "nodeb POST hold",
            "store POST handoffs",
            "nodeb POST restore",
            "store POST confirm",
        ]
    );
    assert_eq!(moved.runs_at(), ["nodeb"]);
    // The room that the target held since before the stop is the run's.
    assert_eq!(moved.node(1).inbound.lock().len(), 0);
    let sent = moved.node(1).restores.sent.lock().clone();
    assert_eq!(sent.len(), 1);
    let restore = &sent[0];
    assert_eq!(
        restore.inbound_hold.map(|id| id.to_string()),
        Some(moved.migration.clone())
    );
    // The move gives the sandbox no new time to live: it keeps the end that it had.
    assert_eq!(restore.tenancy, "1");
    assert_eq!(restore.expiry, Some(internal::RestoreExpiry::Inherited));
    let expires_at = &moved.commit["commit"]["expires_at"];
    assert_eq!(json!(restore.expires_at), *expires_at, "{}", moved.commit);
    assert_lease(restore);

    // There is nothing left to do.
    let advanced = moved.advance_at(&replica).await;
    assert_eq!(advanced.body["status"], "completed", "{}", advanced.body);
    assert_eq!(way.take(), ["store GET operations"]);
}

/// A target of a handoff has the two minutes that the cell's settings give it.
fn assert_lease(restore: &internal::NodeRestoreRequest) {
    let left = restore.lease_expires_at - now_ms();
    assert!((60_000..=120_000).contains(&left), "{left} ms");
}

#[tokio::test]
async fn whatever_goes_wrong_once_the_sandbox_moves_once() {
    for fault in [Fault::AnswerLost, Fault::Stopped] {
        for at in 0..4 {
            let moved = Move::begin().await;
            let way = Faulty::new(&moved.cell);
            let replica = moved.replica(&way).await;
            way.arm(at, fault);
            let case = format!("{fault:?} at {at}");
            // The source hears nothing of a replica that stopped, and asks another one.
            let heard = way.drive(moved.commit_at(&replica)).await;
            let told = |reply: &Reply| reply.body["outcome"].as_str().is_some();
            if !heard.as_ref().is_some_and(told) {
                let again = moved.commit().await;
                assert_eq!(again.body["outcome"], "committed", "{case}: {}", again.body);
            }
            if fault == Fault::Stopped {
                // Its drive went with it: the admin worker asks another replica.
                tokio::time::sleep(Duration::from_millis(50)).await;
                let advanced = moved.advance_at(&moved.cell.server).await;
                assert_eq!(advanced.status, StatusCode::OK, "{case}: {}", advanced.body);
            }
            let ended = moved.ended().await;
            assert_eq!(ended["status"], "completed", "{case}: {ended}");
            assert_eq!(moved.runs_at(), ["nodeb"], "{case}");
            let anchor = moved.cell.anchor(&moved.sandbox).await;
            assert_eq!(anchor["owner"]["node_id"], "nodeb", "{case}: {anchor}");
            assert_eq!(anchor["pending"], Value::Null, "{case}: {anchor}");
            assert_eq!(moved.node(1).inbound.lock().len(), 0, "{case}");
            // A restore whose answer was lost is asked about, and not sent again.
            assert_eq!(moved.node(1).restores.sent.lock().len(), 1, "{case}");
        }
    }
}

#[tokio::test]
async fn a_drive_goes_through_the_nodes_that_refuse() {
    let moved = Move::begin().await;
    for target in [1, 2] {
        moved
            .node(target)
            .restores
            .next
            .lock()
            .push_back(Next::Refuse {
                code: "capacity_unavailable",
                on_record: true,
            });
    }
    // The second candidate cannot get the closure: it is not even named.
    let committed = moved.commit().await;
    assert_eq!(committed.body["outcome"], "committed", "{}", committed.body);
    let ended = moved.ended().await;
    assert_eq!(ended["status"], "completed", "{ended}");
    // Which of the two others comes first is the planner's.
    let runs = moved.runs_at();
    assert_eq!(runs.len(), 1);
    assert!(["nodec", "noded"].contains(&runs[0]), "{runs:?}");
    assert_eq!(moved.node(1).inbound.lock().len(), 0);
}

#[tokio::test]
async fn the_source_takes_its_sandbox_back_where_nobody_else_does() {
    let moved = Move::begin().await;
    for target in [1, 2, 3] {
        moved
            .node(target)
            .restores
            .next
            .lock()
            .push_back(Next::Refuse {
                code: "capacity_unavailable",
                on_record: false,
            });
    }
    assert_eq!(moved.commit().await.body["outcome"], "committed");
    let ended = moved.ended().await;
    assert_eq!(ended["status"], "failed", "{ended}");
    assert_eq!(ended["error"]["reason"], "target_failed", "{ended}");
    assert_eq!(ended["outcome"], "running_on_source", "{ended}");
    assert_eq!(moved.runs_at(), ["nodea"]);
    // It was the last that was asked, and each one was asked once.
    for (index, tenancies) in [(1, &["1"][..]), (2, &["2", "3"]), (3, &["2", "3"])] {
        let sent = moved.node(index).restores.sent.lock().clone();
        assert_eq!(sent.len(), 1, "node {index}");
        assert!(tenancies.contains(&sent[0].tenancy.as_str()), "{index}");
        assert_lease(&sent[0]);
    }
    let sent = moved.node(0).restores.sent.lock().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].tenancy, "4");
    assert_lease(&sent[0]);
}

#[tokio::test]
async fn a_sandbox_that_no_node_takes_stays_archived_and_resumes_later() {
    let moved = Move::begin().await;
    for index in 0..4 {
        let refusal = Next::Refuse {
            code: "capacity_unavailable",
            on_record: true,
        };
        moved.node(index).restores.next.lock().push_back(refusal);
    }
    assert_eq!(moved.commit().await.body["outcome"], "committed");
    // One drive goes to so many nodes; the admin worker has the next one go on.
    let ended = eventually("the migration is given up", async || {
        let advanced = moved.advance_at(&moved.cell.server).await;
        (advanced.body["status"] == "failed").then_some(advanced.body)
    })
    .await;
    assert_eq!(ended["error"]["reason"], "target_failed", "{ended}");
    assert_eq!(ended["outcome"], "archived", "{ended}");
    assert_eq!(moved.runs_at(), [""; 0]);
    let anchor = moved.cell.anchor(&moved.sandbox).await;
    assert_eq!(anchor["state"], "archived", "{anchor}");
    assert_eq!(anchor["tenancy"], "4", "{anchor}");

    let resumed = moved.resume_at(&moved.cell.server).await;
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    assert_eq!(resumed.body["state"], "running");
    assert_eq!(moved.runs_at().len(), 1);
}

/// A tenant's resume finds a target that the move named and did not tell yet. Only the move knows
/// whether its restore is on the way.
#[tokio::test(start_paused = true)]
async fn a_resume_waits_for_the_move_it_meets_and_takes_nothing_from_it() {
    let moved = Move::begin().await;
    let way = Faulty::new(&moved.cell);
    let replica = moved.replica(&way).await;
    way.arm(1, Fault::Stopped);
    assert!(way.drive(moved.commit_at(&replica)).await.is_none());
    assert_eq!(way.take(), ["nodeb POST hold", "store POST handoffs"]);
    moved.node(0).moved_away(&moved.sandbox);
    let before = moved.cell.anchor(&moved.sandbox).await;
    assert!(before["pending"].is_object(), "{before}");

    let text = config_text(moved.cell.dir.path(), WIDE).replace(
        "restore_fence_after_ms = 500",
        "archived_resume_timeout_secs = 5\nrestore_fence_after_ms = 500",
    );
    let way = Faulty::new(&moved.cell);
    let replica = moved.cell.replica_of(&way, &text).await;
    way.take();
    let waited = moved.resume_at(&replica).await;
    assert_eq!(waited.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(waited.body["code"], "restoring", "{}", waited.body);
    let calls = way.take();
    let does = |call: &&String| call.contains("fence") || call.contains("PUT");
    assert_eq!(calls.iter().find(does), None, "{calls:?}");
    assert_eq!(moved.cell.anchor(&moved.sandbox).await, before);

    let advanced = moved.advance_at(&replica).await;
    assert_eq!(advanced.body["status"], "completed", "{}", advanced.body);
    assert_eq!(moved.runs_at(), ["nodeb"]);
    let sent = moved.node(1).restores.sent.lock().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].tenancy, "1");
}

#[tokio::test]
async fn no_room_now_does_not_end_a_handoff() {
    let moved = Move::begin().await;
    let cell = &moved.cell;
    moved.node(1).restores.next.lock().push_back(Next::Hold);
    for node in &cell.nodes[2..] {
        cell.placer.restate(node, |fact| fact.placeable = false);
    }
    assert_eq!(moved.commit().await.body["outcome"], "committed");
    // The source goes, then the target fails, and no other node has room.
    cell.host_gone(0).await;
    let anchor = cell.anchor(&moved.sandbox).await;
    let operation = anchor["pending"]["operation_id"].as_str().unwrap();
    let operation = agentrun_identity::Uuid::parse(operation).unwrap();
    let id = moved.sandbox.to_string();
    let target = &moved.node(1).restores;
    eventually("the target has the restore", async || {
        target.restoring(&id).then_some(())
    })
    .await;
    target.put(&id, 1, operation, Stands::Failed);
    let waits = eventually("the first target is taken back", async || {
        let reply = moved.advance_at(&cell.server).await;
        (!reply.status.is_success()).then_some(reply)
    })
    .await;
    assert_eq!(waits.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(waits.body["code"], "capacity_unavailable", "{}", waits.body);
    assert_eq!(waits.body["retryable"], true, "{}", waits.body);
    let anchor = cell.anchor(&moved.sandbox).await;
    assert_eq!(anchor["state"], "archived", "{anchor}");

    cell.placer
        .restate(&cell.nodes[3], |fact| fact.placeable = true);
    let advanced = moved.advance_at(&cell.server).await;
    assert_eq!(advanced.body["status"], "completed", "{}", advanced.body);
    assert_eq!(moved.runs_at(), ["noded"]);
}

#[tokio::test]
async fn a_commit_that_is_told_again_is_no_longer_the_source_s_to_take_back() {
    let moved = Move::begin().await;
    let way = Faulty::new(&moved.cell);
    let replica = moved.replica(&way).await;
    // The store commits, its answer is lost, and the target goes.
    way.arm(1, Fault::AnswerLost);
    let lost = moved.commit_at(&replica).await;
    assert!(!lost.status.is_success(), "{}", lost.body);
    moved.cell.host_gone(1).await;
    let again = moved.commit().await;
    assert_eq!(again.body["outcome"], "committed", "{}", again.body);
    let advanced = moved.advance_at(&moved.cell.server).await;
    assert_eq!(advanced.body["status"], "completed", "{}", advanced.body);
    let runs = moved.runs_at();
    assert!(["nodec", "noded"].contains(&runs[0]), "{runs:?}");
}

#[tokio::test]
async fn a_handoff_that_does_not_commit_leaves_nothing_at_its_target() {
    let moved = Move::begin().await;
    let aborted = moved
        .cell
        .call(
            Method::POST,
            &format!("/internal/v1/migrations/{}:abort", moved.migration),
            Some(MIGRATOR_TOKEN),
            None,
        )
        .await;
    assert_eq!(aborted.status, StatusCode::OK, "{}", aborted.body);
    assert_eq!(moved.commit().await.body["outcome"], "superseded");
    assert_eq!(moved.runs_at(), ["nodea"]);
    let target = moved.node(1);
    eventually("the target lets go", async || {
        let restores = &target.restores;
        let empty = target.inbound.lock().is_empty() && restores.closures.lock().is_empty();
        empty.then_some(())
    })
    .await;
}

#[tokio::test]
async fn a_target_that_holds_no_closure_gets_no_sandbox() {
    let moved = Move::begin().await;
    let target = &moved.node(1).restores;
    target
        .no_closure
        .lock()
        .push_back(("unsupported_combination", false));
    let peers = Acts::over(&moved.cell);
    assert_eq!(moved.commit().await.body["outcome"], "refused");
    assert_eq!(moved.runs_at(), ["nodea"]);
    assert_nothing_committed(&peers);

    // One that may be mended is not waited for once the guest stands still for too long.
    let mut moved = Move::begin().await;
    moved.commit["source_ms"] = json!(5_000);
    let target = &moved.node(1).restores;
    target
        .no_closure
        .lock()
        .push_back(("artifact_unavailable", true));
    let peers = Acts::over(&moved.cell);
    assert_eq!(moved.commit().await.body["outcome"], "refused");
    assert_eq!(moved.runs_at(), ["nodea"]);
    assert_nothing_committed(&peers);

    // One that a repeat may mend is told again while the guest stands still.
    let moved = Move::begin().await;
    let target = &moved.node(1).restores;
    target
        .no_closure
        .lock()
        .push_back(("artifact_unavailable", true));
    assert_eq!(moved.commit().await.body["outcome"], "committed");
    assert_eq!(moved.ended().await["status"], "completed");
}

/// The target was told once to hold the closure, and the store heard of no commit.
fn assert_nothing_committed(peers: &Acts) {
    let calls = peers.take();
    let holds = calls.iter().filter(|c| *c == "nodeb POST hold").count();
    assert_eq!(holds, 1, "{calls:?}");
    let commits = calls.iter().filter(|c| c.ends_with("POST handoffs"));
    assert_eq!(commits.count(), 0, "{calls:?}");
}

/// The guest stands still meanwhile.
#[tokio::test]
async fn a_target_that_says_nothing_is_waited_for_until_the_commit_is_over() {
    let mut moved = Move::begin().await;
    moved.commit["commit"]["commit_not_after"] = json!(now_ms() + 700);
    let peers = Acts::over(&moved.cell);
    peers.next("nodeb POST hold", Act::Hang);
    let began = tokio::time::Instant::now();
    let refused = moved.commit().await;
    let took = began.elapsed();
    assert_eq!(refused.body["outcome"], "refused", "{}", refused.body);
    assert!(took < Duration::from_secs(3), "{took:?}");
    assert_eq!(moved.runs_at(), ["nodea"]);
    assert_nothing_committed(&peers);
}

#[tokio::test]
async fn an_import_has_the_time_that_the_source_waits() {
    let moved = Move::begin().await;
    let way = Faulty::new(&moved.cell);
    let replica = moved.replica(&way).await;
    way.patience.lock().clear();
    assert_eq!(moved.commit_at(&replica).await.body["outcome"], "committed");
    let patience = way.patience.lock();
    let hold = patience.iter().find(|(call, _)| call.ends_with("hold"));
    let (_, patience) = hold.unwrap();
    // The source gave it 100 s, of the 120 s that a stop may take.
    assert!(*patience > Duration::from_secs(90), "{patience:?}");
    assert!(*patience <= Duration::from_secs(100), "{patience:?}");
}

#[tokio::test]
async fn two_replicas_that_advance_one_handoff_give_it_one_run() {
    let moved = Move::begin().await;
    let ways = [Faulty::new(&moved.cell), Faulty::new(&moved.cell)];
    let replicas = [moved.replica(&ways[0]).await, moved.replica(&ways[1]).await];
    moved.node(1).restores.next.lock().push_back(Next::Refuse {
        code: "capacity_unavailable",
        on_record: true,
    });
    assert_eq!(
        moved.commit_at(&replicas[0]).await.body["outcome"],
        "committed"
    );
    let (one, other) = tokio::join!(
        moved.advance_at(&replicas[0]),
        moved.advance_at(&replicas[1])
    );
    for reply in [one, other] {
        assert!(reply.status.is_success(), "{}", reply.body);
    }
    let ended = moved.ended().await;
    assert_eq!(ended["status"], "completed", "{ended}");
    let runs = moved.runs_at();
    assert_eq!(runs.len(), 1, "{runs:?}");
    let anchor = moved.cell.anchor(&moved.sandbox).await;
    assert_eq!(anchor["owner"]["node_id"], runs[0], "{anchor}");
}

/// A replica that does not admit the target, or whose table is behind, can tell nothing of it.
#[tokio::test]
async fn a_replica_that_may_not_call_the_target_takes_nothing_back() {
    let moved = Move::begin().await;
    moved.node(1).restores.next.lock().push_back(Next::Hold);
    assert_eq!(moved.commit().await.body["outcome"], "committed");
    let text = config_text(moved.cell.dir.path(), WIDE).replace(
        "node_id = \"nodeb\"\ninstance_uid = \"00000000000000000000000000000002\"",
        "node_id = \"nodeb\"\ninstance_uid = \"00000000000000000000000000000099\"",
    );
    let way = Faulty::new(&moved.cell);
    let replica = moved.cell.replica_of(&way, &text).await;
    let advanced = moved.advance_at(&replica).await;
    assert_eq!(advanced.status, StatusCode::OK, "{}", advanced.body);
    assert_ne!(advanced.body["status"], "completed", "{}", advanced.body);
    let anchor = moved.cell.anchor(&moved.sandbox).await;
    assert_eq!(anchor["owner"]["node_id"], "nodeb", "{anchor}");
    assert!(anchor["pending"].is_object(), "{anchor}");
}
