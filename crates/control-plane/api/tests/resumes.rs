//! The resume of an archived sandbox, whatever it finds and whatever goes wrong: a resume that was
//! answered with success has its sandbox run at the one node that its anchor names.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::{ArtifactId, OperationId, SandboxId, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_scheduling::{NodeKind, NodeSnapshot};
use axum::Json;
use axum::http::{Method, StatusCode};
use axum::response::IntoResponse;
use futures_util::StreamExt;
use serde_json::{Value, json};
use support::life::{Calls, Fault, Faulty, refusing};
use support::restores::{Next, Stands};
use support::*;

/// The operation of a resume that another replica began.
fn earlier() -> OperationId {
    OperationId::from_uuid(Uuid::from_bytes(u128::to_be_bytes(0x77)))
}

async fn resume(cell: &Cell, id: &SandboxId, key: &str) -> Reply {
    resume_with(&cell.router, id, key, json!({})).await
}

async fn resume_with(router: &axum::Router, id: &SandboxId, key: &str, body: Value) -> Reply {
    let headers = [("idempotency-key", key)];
    let path = format!("/v1/sandboxes/{id}:resume");
    call_at(
        router,
        Method::POST,
        &path,
        Some(TENANT_TOKEN),
        Some(body),
        &headers,
    )
    .await
}

/// Where a sandbox is when its resume comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Where {
    Archived,
    /// Its restore is assigned to a node that never got it.
    AssignedUnsent,
    /// Its restore still runs at its target, and ends in a moment.
    Restoring,
    /// Its restore is over, and nobody told the store.
    RestoredUnconfirmed,
    /// Its restore failed at its target.
    RestoreFailed,
    /// Its restore's target is gone for good.
    TargetWithdrawn,
}

const EVERYWHERE: [Where; 6] = [
    Where::Archived,
    Where::AssignedUnsent,
    Where::Restoring,
    Where::RestoredUnconfirmed,
    Where::RestoreFailed,
    Where::TargetWithdrawn,
];

/// A cell with a sandbox that is `there`. It left the first node, and an earlier resume chose the
/// second one.
async fn cell_with(there: Where) -> (Cell, SandboxId) {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let key = id.to_string();
    cell.archive(&cell.nodes[0], &id, None).await;
    if there == Where::Archived {
        return (cell, id);
    }
    let away = &cell.nodes[1];
    let anchor = cell.assign(&id, away, earlier()).await;
    let put = |stands| away.restores.put(&key, 1, earlier().uuid(), stands);
    match there {
        Where::Archived | Where::AssignedUnsent => {}
        Where::Restoring => {
            put(Stands::Restoring);
            let (node, id) = (Arc::clone(away), id);
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(300)).await;
                node.restored(&id, &anchor);
                (node.restores).put(&id.to_string(), 1, earlier().uuid(), Stands::Running);
            });
        }
        Where::RestoredUnconfirmed => {
            put(Stands::Running);
            away.restored(&id, &anchor);
        }
        Where::RestoreFailed => put(Stands::Failed),
        Where::TargetWithdrawn => cell.host_gone(1).await,
    }
    (cell, id)
}

/// The sandbox runs once, where its anchor says; the anchor owes nothing any more.
async fn assert_runs(cell: &Cell, id: &SandboxId, why: &str) -> Value {
    let began = Instant::now();
    let anchor = loop {
        let anchor = cell.anchor(id).await;
        // Nobody waits for the confirm.
        if anchor["pending"].is_null() || began.elapsed() > Duration::from_secs(5) {
            break anchor;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert_eq!(anchor["state"], "active", "{why}: {anchor}");
    assert!(anchor["pending"].is_null(), "{why}: {anchor}");
    for node in &cell.nodes {
        let owns = anchor["owner"]["node_id"] == node.node_id.as_str();
        assert_eq!(node.runs(id), owns, "{why}: {} with {anchor}", node.node_id);
    }
    let owner = cell.nodes.iter().find(|node| node.runs(id)).unwrap();
    let record = owner.records.lock()[&id.to_string()].clone();
    assert_eq!(anchor["tenancy"], record.tenancy.as_str(), "{why}");
    anchor
}

#[tokio::test]
async fn a_resume_restores_a_sandbox_whatever_it_finds() {
    for there in EVERYWHERE {
        let (cell, id) = cell_with(there).await;
        let resumed = resume(&cell, &id, "r-1").await;
        assert_eq!(
            resumed.status,
            StatusCode::OK,
            "{there:?}: {}",
            resumed.body
        );
        assert_eq!(resumed.body["state"], "running", "{there:?}");
        assert_eq!(resumed.body["archived"], false, "{there:?}");
        let anchor = assert_runs(&cell, &id, &format!("{there:?}")).await;
        // What the resume answered is what a read answers.
        let path = format!("/v1/sandboxes/{id}");
        let read = cell
            .call(Method::GET, &path, Some(TENANT_TOKEN), None)
            .await;
        assert_eq!(read.status, StatusCode::OK, "{there:?}: {}", read.body);
        for field in ["execution_id", "vcpus", "mem_mib", "data_plane", "labels"] {
            assert_eq!(resumed.body[field], read.body[field], "{there:?} {field}");
        }
        // The one that nobody could have started went back to the archive first.
        let tenancy = match there {
            Where::Archived | Where::Restoring | Where::RestoredUnconfirmed => "1",
            _ => "2",
        };
        assert_eq!(anchor["tenancy"], tenancy, "{there:?}");
    }
}

/// The crash table: each call of each resume loses its answer, or is the last that the replica
/// makes. The caller asks again, at another replica, and the sandbox runs once.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn whatever_call_goes_wrong_a_repeat_has_the_sandbox_run() {
    let mut cases = Vec::new();
    for there in EVERYWHERE {
        let (mut cell, id) = cell_with(there).await;
        let faulty = Faulty::new(&cell);
        cell.router = cell.replica(&faulty, "").await.router();
        faulty.take();
        let resumed = resume(&cell, &id, "r-1").await;
        assert_eq!(
            resumed.status,
            StatusCode::OK,
            "{there:?}: {}",
            resumed.body
        );
        assert_runs(&cell, &id, "without a fault").await;
        // The looks at a restore under way are as many as it takes.
        let mut steps = faulty.take();
        steps.dedup();
        assert!(!steps.is_empty());
        for at in 0..steps.len() {
            for fault in [Fault::AnswerLost, Fault::Stopped] {
                cases.push((there, at, fault, steps.clone()));
            }
        }
    }
    let run = |(there, at, fault, steps): (Where, usize, Fault, Vec<String>)| async move {
        let why = format!("{there:?}: {fault:?} at {at} of {steps:?}");
        let (mut cell, id) = cell_with(there).await;
        let next = cell.router.clone();
        let faulty = Faulty::new(&cell);
        cell.router = cell.replica(&faulty, "").await.router();
        faulty.arm(at, fault);
        let first = faulty.drive(resume(&cell, &id, "r-1")).await;
        if let Some(first) = first {
            if first.status == StatusCode::OK {
                if fault == Fault::AnswerLost {
                    assert_runs(&cell, &id, &why).await;
                }
            } else {
                assert!(first.status.is_server_error(), "{why}: {}", first.body);
                assert_eq!(first.body["retryable"], true, "{why}: {}", first.body);
            }
        }
        cell.router = next;
        let again = resume(&cell, &id, "r-1").await;
        assert_eq!(again.status, StatusCode::OK, "{why}: {}", again.body);
        if again.header("idempotency-replayed").is_none() {
            assert_eq!(again.body["state"], "running", "{why}");
        }
        // A replica that stopped before its confirm leaves that to the admin worker.
        let anchor = cell.anchor(&id).await;
        if !(fault == Fault::Stopped && !anchor["pending"].is_null()) {
            assert_runs(&cell, &id, &why).await;
        }
        let running: Vec<_> = cell.nodes.iter().filter(|node| node.runs(&id)).collect();
        assert_eq!(running.len(), 1, "{why}");
    };
    assert!(cases.len() > 40, "{} cases", cases.len());
    futures_util::stream::iter(cases.into_iter().map(|case| tokio::spawn(run(case))))
        .buffer_unordered(16)
        .for_each(|done| async { done.unwrap() })
        .await;
}

#[tokio::test]
async fn a_caller_that_leaves_does_not_stop_the_resume() {
    let (cell, id) = cell_with(Where::Archived).await;
    for node in &cell.nodes {
        let slow = Next::Slow(Duration::from_millis(400));
        node.restores.next.lock().push_back(slow);
    }
    let left = tokio::time::timeout(Duration::from_millis(100), resume(&cell, &id, "r-1")).await;
    assert!(left.is_err(), "it was not answered yet");
    let began = Instant::now();
    while cell.anchor(&id).await["pending"].is_object() || !cell.nodes.iter().any(|n| n.runs(&id)) {
        assert!(began.elapsed() < Duration::from_secs(5));
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_runs(&cell, &id, "nobody waits").await;
}

#[tokio::test]
async fn all_who_resume_a_sandbox_have_one_restore() {
    let (cell, id) = cell_with(Where::Archived).await;
    for node in &cell.nodes {
        let slow = Next::Slow(Duration::from_millis(300));
        node.restores.next.lock().push_back(slow);
    }
    let calls = Calls::default();
    calls.watch(&cell, STORE, cell.store.clone(), |_| None);
    // Two of one replica, and one of another that finds the first one's assignment.
    let other = cell.replica(&Faulty::new(&cell), "").await.router();
    let (one, two, three) = tokio::join!(
        resume(&cell, &id, "r-1"),
        resume(&cell, &id, "r-2"),
        async {
            tokio::time::sleep(Duration::from_millis(100)).await;
            resume_with(&other, &id, "r-3", json!({})).await
        }
    );
    for reply in [&one, &two, &three] {
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
        assert_eq!(reply.body["execution_id"], one.body["execution_id"]);
    }
    let sent: usize = cell
        .nodes
        .iter()
        .map(|n| n.restores.sent.lock().len())
        .sum();
    assert_eq!(sent, 1, "one restore for three callers");
    assert_runs(&cell, &id, "three callers").await;
    let writes = calls.take();
    let writes = writes.iter().filter(|call| *call == "store PUT anchors");
    // The assignment, and each replica's word that the run exists.
    assert!(writes.count() <= 3);
}

#[tokio::test]
async fn a_lost_race_for_the_anchor_joins_the_winner() {
    let (cell, id) = cell_with(Where::Archived).await;
    let other = cell.replica(&Faulty::new(&cell), "").await.router();
    for node in &cell.nodes {
        let slow = Next::Slow(Duration::from_millis(200));
        node.restores.next.lock().push_back(slow);
    }
    let (one, two) = tokio::join!(
        resume(&cell, &id, "r-1"),
        resume_with(&other, &id, "r-2", json!({})),
    );
    for reply in [&one, &two] {
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    }
    assert_eq!(one.body["execution_id"], two.body["execution_id"]);
    assert_runs(&cell, &id, "a race").await;
}

#[tokio::test]
async fn a_caller_whose_time_is_over_hears_that_the_sandbox_is_on_its_way() {
    let (mut cell, id) = cell_with(Where::Archived).await;
    cell.router = {
        let text = config_text(cell.dir.path(), "").replace(
            "restore_fence_after_ms = 500",
            "restore_fence_after_ms = 500\narchived_resume_timeout_secs = 1",
        );
        cell.replica_of(&Faulty::new(&cell), &text).await.router()
    };
    for node in &cell.nodes {
        let slow = Next::Slow(Duration::from_millis(1_500));
        node.restores.next.lock().push_back(slow);
    }
    let resumed = resume(&cell, &id, "r-1").await;
    assert_eq!(resumed.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(resumed.body["code"], "restoring", "{}", resumed.body);
    assert_eq!(resumed.body["retryable"], true);
    // It goes on without another call.
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert_runs(&cell, &id, "its caller left").await;
}

/// The node that the next resume would choose, and the other one.
fn first_and_second(cell: &Cell) -> (usize, usize) {
    let sent = |i: usize| !cell.nodes[i].restores.sent.lock().is_empty();
    if sent(0) { (0, 1) } else { (1, 0) }
}

#[tokio::test]
async fn a_target_that_is_not_heard_any_more_is_passed_over() {
    let (cell, id) = cell_with(Where::Archived).await;
    // Whichever is chosen first takes the restore on and falls silent; the other one is well.
    let silent: Arc<parking_lot::Mutex<Option<String>>> = Arc::default();
    for node in &cell.nodes {
        node.restores.next.lock().push_back(Next::Mute);
        let (silent, name) = (Arc::clone(&silent), node.node_id.to_string());
        let calls = Calls::default();
        calls.watch(&cell, &node.origin, node.router(), move |call| {
            let mut silent = silent.lock();
            if call.ends_with("POST restore") && silent.is_none() {
                *silent = Some(name.clone());
                return None;
            }
            // A host without power answers nothing; the test's transport says so at once.
            (silent.as_ref() == Some(&name)).then(|| {
                let mut lost = refusing(StatusCode::BAD_GATEWAY, "internal", true);
                *lost.body_mut() = axum::body::Body::from("no answer of a node");
                lost
            })
        });
    }
    let watched = async {
        // Its last frame is old already.
        for _ in 0..1_000 {
            let name = silent.lock().clone();
            if let Some(name) = name {
                let gone = cell.nodes.iter().find(|n| n.node_id.as_str() == name);
                let gone = gone.unwrap();
                cell.placer.restate(gone, |fact| fact.live = false);
                for node in &cell.nodes {
                    if node.node_id != gone.node_id {
                        node.restores.next.lock().clear();
                    }
                }
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let began = Instant::now();
    let (resumed, ()) = tokio::join!(resume(&cell, &id, "r-1"), watched);
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    assert!(
        began.elapsed() < Duration::from_secs(15),
        "{:?}",
        began.elapsed()
    );
    let anchor = cell.anchor(&id).await;
    assert_eq!(anchor["tenancy"], "2", "{anchor}");
    assert_ne!(
        anchor["owner"]["node_id"].as_str(),
        silent.lock().as_deref(),
        "{anchor}"
    );
}

#[tokio::test]
async fn a_restore_whose_answer_is_lost_is_waited_for_and_not_sent_again() {
    let (cell, id) = cell_with(Where::Archived).await;
    for node in &cell.nodes {
        let broken = Next::Broken(Duration::from_millis(700));
        node.restores.next.lock().push_back(broken);
    }
    let resumed = resume(&cell, &id, "r-1").await;
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    let anchor = assert_runs(&cell, &id, "a lost answer").await;
    assert_eq!(anchor["tenancy"], "1", "nothing was taken back");
    let sent: usize = cell
        .nodes
        .iter()
        .map(|n| n.restores.sent.lock().len())
        .sum();
    assert_eq!(sent, 1);
}

#[tokio::test]
async fn a_store_that_is_away_when_a_target_refused_strands_nothing() {
    let (cell, id) = cell_with(Where::Archived).await;
    for node in &cell.nodes {
        for next in [true, false] {
            node.restores.next.lock().push_back(Next::Refuse {
                code: "capacity_unavailable",
                on_record: next,
            });
        }
    }
    // The first target refuses it, and then the store takes no write for a while.
    let writes = Arc::new(parking_lot::Mutex::new((0_u32, None::<Instant>)));
    let calls = Calls::default();
    let seen = Arc::clone(&writes);
    let nodes = cell.nodes.clone();
    calls.watch(&cell, STORE, cell.store.clone(), move |call| {
        if call != "store PUT anchors" {
            return None;
        }
        let mut seen = seen.lock();
        seen.0 += 1;
        if seen.0 == 1 {
            return None;
        }
        // The second target is well by then.
        for node in &nodes {
            node.restores.next.lock().clear();
        }
        let since = *seen.1.get_or_insert_with(Instant::now);
        (since.elapsed() < Duration::from_millis(1_500)).then(|| {
            refusing(
                StatusCode::SERVICE_UNAVAILABLE,
                "capacity_unavailable",
                true,
            )
        })
    });
    let resumed = resume(&cell, &id, "r-1").await;
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    let anchor = assert_runs(&cell, &id, "the store was away").await;
    assert_eq!(anchor["tenancy"], "2");
    // It was asked again with pauses, not in a burst.
    assert!(writes.lock().0 < 12, "{} writes", writes.lock().0);
}

#[tokio::test]
async fn a_resume_whose_every_target_refuses_leaves_the_archive_and_says_why() {
    let (cell, id) = cell_with(Where::Archived).await;
    for node in &cell.nodes {
        node.restores.next.lock().push_back(Next::Refuse {
            code: "capacity_unavailable",
            on_record: true,
        });
    }
    let refused = resume(&cell, &id, "r-1").await;
    assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(refused.body["code"], "capacity_unavailable");
    let anchor = cell.anchor(&id).await;
    assert_eq!(anchor["state"], "archived", "{anchor}");
    assert_eq!(anchor["tenancy"], "2", "{anchor}");
    // The node that refused it last had no room then. It is not refused for good.
    let (_, other) = first_and_second(&cell);
    let last = anchor["reverted_owner"]["node_id"].as_str().unwrap();
    let only = cell.nodes.iter().find(|n| n.node_id.as_str() == last);
    for node in &cell.nodes {
        if node.node_id != only.unwrap().node_id {
            cell.placer.restate(node, |fact| fact.placeable = false);
        }
    }
    let resumed = resume(&cell, &id, "r-2").await;
    assert_eq!(resumed.status, StatusCode::OK, "{other}: {}", resumed.body);
    let anchor = assert_runs(&cell, &id, "room again").await;
    assert_eq!(anchor["owner"]["node_id"], last);
}

#[tokio::test]
async fn the_answer_does_not_wait_for_the_confirm() {
    let (cell, id) = cell_with(Where::Archived).await;
    let writes = Arc::new(parking_lot::Mutex::new(0_u32));
    let calls = Calls::default();
    let seen = Arc::clone(&writes);
    calls.watch(&cell, STORE, cell.store.clone(), move |call| {
        if call != "store PUT anchors" {
            return None;
        }
        let mut seen = seen.lock();
        *seen += 1;
        // The store takes the assignment, and the confirm only when it is sent the fourth time.
        (2..5).contains(&*seen).then(|| {
            refusing(
                StatusCode::SERVICE_UNAVAILABLE,
                "capacity_unavailable",
                true,
            )
        })
    });
    let resumed = resume(&cell, &id, "r-1").await;
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    assert!(*writes.lock() < 5, "the confirm was still refused");
    let after = calls.take();
    let ready = after.iter().rposition(|call| call.ends_with("PUT anchors"));
    assert!(
        after[ready.unwrap()..]
            .iter()
            .all(|call| !call.contains("GET")),
        "{after:?}"
    );
    // A verb of another replica finds the sandbox before the confirm.
    let other = cell.replica(&Faulty::new(&cell), "").await;
    let path = format!("/v1/sandboxes/{id}");
    let read = call_at(
        &other.router(),
        Method::GET,
        &path,
        Some(TENANT_TOKEN),
        None,
        &[],
    )
    .await;
    assert_eq!(read.status, StatusCode::OK, "{}", read.body);
    assert_runs(&cell, &id, "confirmed in the end").await;
}

#[tokio::test]
async fn a_restored_sandbox_has_what_its_tenant_s_policy_says_today() {
    let (cell, id) = cell_with(Where::Archived).await;
    // The policy changed while the sandbox was at rest.
    let text = config_text(cell.dir.path(), "").replace(
        "e2b_key_file = \"/s/acme-e2b\"",
        "e2b_key_file = \"/s/acme-e2b\"\nreplica_period_secs = 300\narchive_after_secs = 600\nvirt = \"hardware\"",
    );
    for (node, kind) in cell.nodes.iter().zip([NodeKind::Pvm, NodeKind::Hardware]) {
        let state = |fact: &mut NodeSnapshot| Arc::make_mut(&mut fact.traits).kind = Some(kind);
        cell.placer.restate(node, state);
    }
    let today = cell.replica_of(&Faulty::new(&cell), &text).await.router();
    let resumed = resume_with(&today, &id, "r-1", json!({})).await;
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    let sent = cell.nodes[1].restores.sent.lock()[0].clone();
    assert_eq!(sent.virt, internal::TenantVirt::Hardware);
    assert_eq!(sent.replica_period_secs, Some(300));
    assert_eq!(sent.archive_after_secs, Some(600));
    assert_eq!(resumed.body["survives_node_failure"], true);
    let path = format!("/v1/sandboxes/{id}");
    let read = cell
        .call(Method::GET, &path, Some(TENANT_TOKEN), None)
        .await;
    assert_eq!(read.body["survives_node_failure"], true, "{}", read.body);
}

#[tokio::test]
async fn a_joiner_whose_wish_the_winner_did_not_have_is_told_so() {
    let (cell, id) = cell_with(Where::Archived).await;
    for node in &cell.nodes {
        let slow = Next::Slow(Duration::from_millis(300));
        node.restores.next.lock().push_back(slow);
    }
    let restart = json!({"restart_application": true});
    let (one, two) = tokio::join!(resume(&cell, &id, "r-1"), async {
        tokio::time::sleep(Duration::from_millis(100)).await;
        resume_with(&cell.router, &id, "r-2", restart).await
    });
    assert_eq!(one.status, StatusCode::OK, "{}", one.body);
    assert_eq!(two.status, StatusCode::CONFLICT, "{}", two.body);
    assert_eq!(two.body["code"], "lifecycle_conflict");
    assert_runs(&cell, &id, "its application goes on").await;
}

#[tokio::test]
async fn a_replica_that_stops_waits_for_its_resumes() {
    let (cell, id) = cell_with(Where::Archived).await;
    for node in &cell.nodes {
        let slow = Next::Slow(Duration::from_millis(300));
        node.restores.next.lock().push_back(slow);
    }
    let left = tokio::time::timeout(Duration::from_millis(100), resume(&cell, &id, "r-1")).await;
    assert!(left.is_err(), "it was not answered yet");
    assert!(!cell.server.settles(Duration::from_millis(20)).await);
    assert!(cell.server.settles(Duration::from_secs(5)).await);
    assert_runs(&cell, &id, "the replica stops").await;
}

#[tokio::test]
async fn a_kill_during_a_resume_ends_both() {
    let (cell, id) = cell_with(Where::Archived).await;
    for node in &cell.nodes {
        node.restores.next.lock().push_back(Next::Mute);
    }
    let path = format!("/v1/sandboxes/{id}");
    let (resumed, killed) = tokio::join!(resume(&cell, &id, "r-1"), async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        let headers = [("idempotency-key", "k-1")];
        cell.call_with(Method::DELETE, &path, Some(TENANT_TOKEN), None, &headers)
            .await
    });
    assert_eq!(killed.status, StatusCode::OK, "{}", killed.body);
    assert_eq!(resumed.status, StatusCode::GONE, "{}", resumed.body);
    assert_eq!(cell.anchor(&id).await["state"], "deleted");
    assert!(!cell.nodes.iter().any(|node| node.runs(&id)));
}

/// The checkpoint of `id` is in no origin: the nodes `holders` alone have it, as after a move that
/// ended without a run.
async fn held_by(cell: &Cell, id: &SandboxId, holders: &[usize]) -> Calls {
    let anchor = cell.anchor(id).await;
    let artifact = anchor["artifact_id"].as_str().unwrap();
    let path = format!("/internal/v1/artifacts/{artifact}?reader={}", id.tenant());
    let (status, mut record) = cell.store_call(Method::GET, &path, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{record}");
    let holders = holders.iter().map(|i| &cell.nodes[*i]);
    let holders = holders.map(|n| json!({"node_id": n.node_id, "instance_uid": n.instance}));
    record["state"] = json!("sealed");
    record["durable_locations"] = json!([]);
    record["held"] = json!({
        "root": format!("sha256:{}", "ab".repeat(32)),
        "holders": holders.collect::<Vec<_>>(),
    });
    let calls = Calls::default();
    calls.watch(cell, STORE, cell.store.clone(), move |call| {
        (call == "store GET artifacts").then(|| Json(record.clone()).into_response())
    });
    calls
}

/// Lets `node` answer the holds of a closure: whether it can bring one here.
fn holds(cell: &Cell, id: &SandboxId, node: usize, calls: &Calls, can: bool) {
    let node = &cell.nodes[node];
    let artifact = ArtifactId::archive(*id, 0, earlier());
    calls.watch(cell, &node.origin, node.router(), move |call| {
        call.ends_with("POST hold").then(|| {
            if can {
                let held = json!({"artifact_id": artifact, "already_held": false, "objects": 1, "bytes": 1});
                Json(held).into_response()
            } else {
                refusing(StatusCode::SERVICE_UNAVAILABLE, "remote_memory_unavailable", true)
            }
        })
    });
}

#[tokio::test]
async fn a_checkpoint_that_only_nodes_hold_is_resumed_where_it_is() {
    for holder in [0, 1] {
        let (cell, id) = cell_with(Where::Archived).await;
        let calls = held_by(&cell, &id, &[holder]).await;
        holds(&cell, &id, holder, &calls, true);
        let resumed = resume(&cell, &id, "r-1").await;
        assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
        let anchor = assert_runs(&cell, &id, "at its holder").await;
        let node = &cell.nodes[holder];
        assert_eq!(anchor["owner"]["node_id"], node.node_id.as_str());
        let sent = node.restores.sent.lock()[0].clone();
        assert!(sent.source.ready.is_none());
        assert_eq!(sent.source.held.unwrap().holders.len(), 1);
    }
}

#[tokio::test]
async fn a_checkpoint_is_brought_from_the_nodes_that_hold_it_before_the_anchor_moves() {
    let (cell, id) = cell_with(Where::Archived).await;
    let calls = held_by(&cell, &id, &[0]).await;
    cell.placer
        .restate(&cell.nodes[0], |fact| fact.placeable = false);
    holds(&cell, &id, 1, &calls, false);
    // The other node cannot get it now: nothing is assigned, and nothing has to be taken back.
    let refused = resume(&cell, &id, "r-1").await;
    assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(refused.body["retryable"], true, "{}", refused.body);
    let anchor = cell.anchor(&id).await;
    assert_eq!(anchor["state"], "archived");
    assert_eq!(anchor["tenancy"], "0");

    holds(&cell, &id, 1, &calls, true);
    calls.take();
    let resumed = resume(&cell, &id, "r-2").await;
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    assert_runs(&cell, &id, "away from its holder").await;
    let calls = calls.take();
    let at = |what: &str| calls.iter().position(|call| call.ends_with(what)).unwrap();
    assert!(at("POST hold") < at("PUT anchors"), "{calls:?}");
    assert!(at("PUT anchors") < at("POST restore"), "{calls:?}");
}

/// Whatever the store says that an archive is: a guest that is not this sandbox's is not started
/// as it.
#[tokio::test]
async fn a_checkpoint_that_is_not_the_sandbox_s_own_is_not_restored() {
    let (cell, id) = cell_with(Where::Archived).await;
    let anchor = cell.anchor(&id).await;
    let artifact = anchor["artifact_id"].as_str().unwrap();
    let path = format!("/internal/v1/artifacts/{artifact}?reader={}", id.tenant());
    let (status, record) = cell.store_call(Method::GET, &path, Value::Null).await;
    assert_eq!(status, StatusCode::OK, "{record}");
    let said = Arc::new(parking_lot::Mutex::new(Value::Null));
    let (calls, answer) = (Calls::default(), Arc::clone(&said));
    calls.watch(&cell, STORE, cell.store.clone(), move |call| {
        (call == "store GET artifacts").then(|| Json(answer.lock().clone()).into_response())
    });
    let other = cell.nodes[0].attempt(id.tenant(), OperationId::new_create());
    let ask = async |field: Option<&str>, value: Value, key: &str| {
        let mut record = record.clone();
        match field {
            Some(field) => record["recovery"][field] = value,
            None => record["recovery"] = value,
        }
        *said.lock() = record;
        resume(&cell, &id, key).await
    };
    for (n, (field, value)) in [
        (None, Value::Null),
        (Some("sandbox_id"), json!(other)),
        (Some("tenancy"), json!("9")),
    ]
    .into_iter()
    .enumerate()
    {
        let refused = ask(field, value, &format!("r-{n}")).await;
        let what = format!("{field:?}: {}", refused.body);
        assert_eq!(refused.status, StatusCode::CONFLICT, "{what}");
        assert_eq!(refused.body["retryable"], false, "{what}");
        assert_eq!(cell.anchor(&id).await, anchor, "{what}");
    }
    let made = calls.take();
    assert!(!made.iter().any(|call| call.contains("PUT")), "{made:?}");
    assert!(cell.nodes.iter().all(|n| n.restores.sent.lock().is_empty()));
    // The sandbox's own, of the run it was archived from.
    let tenancy = anchor["tenancy"].clone();
    let resumed = ask(Some("tenancy"), tenancy, "r-own").await;
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    assert_runs(&cell, &id, "its own").await;
}

#[tokio::test]
async fn a_checkpoint_whose_every_holder_is_gone_is_gone() {
    let (cell, id) = cell_with(Where::Archived).await;
    held_by(&cell, &id, &[1]).await;
    cell.host_gone(1).await;
    let refused = resume(&cell, &id, "r-1").await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
    assert_eq!(refused.body["code"], "lifecycle_conflict");
    assert_eq!(refused.body["retryable"], false);
    assert_eq!(cell.anchor(&id).await["state"], "archived");
}

/// The operator of a cell says how a tenant's guests read their memory and their root: no verb
/// that starts one takes more, and what it refuses it names.
#[tokio::test]
async fn no_verb_widens_the_root_realizations_of_its_tenant() {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let of = Checkpoint {
        n: 1,
        vcpus: 1,
        mem_mib: 512,
        revision: 1,
    };
    let snapshot = ready_checkpoint(&cell.store, cell.tenant(), of).await;
    let text = config_text(cell.dir.path(), "").replace(
        "e2b_key_file = \"/s/acme-e2b\"",
        "e2b_key_file = \"/s/acme-e2b\"\nrootfs = [\"assembled\"]",
    );
    let way = Faulty::new(&cell);
    let replica = cell.replica_of(&way, &text).await.router();
    let ask = async |path: &str, body: &Value, root: Value, name: &str| {
        let mut body = body.clone();
        match body.get_mut("source") {
            Some(source) => source["root"] = root,
            None => body["root"] = root,
        }
        let headers = [("idempotency-key", name)];
        let token = Some(TENANT_TOKEN);
        call_at(&replica, Method::POST, path, token, Some(body), &headers).await
    };
    let from = json!({"kind": "snapshot", "snapshot": snapshot});
    let create = json!({"source": {"kind": "restore", "from": from, "template": "base"}});
    let verbs = [
        ("/v1/sandboxes".to_owned(), create.clone()),
        (format!("/v1/sandboxes/{id}:resume"), json!({})),
        (
            format!("/v1/sandboxes/{id}:rollback"),
            json!({"snapshot_id": snapshot}),
        ),
        (format!("/v1/sandboxes/{id}:fork"), json!({"count": 1})),
    ];
    let before = cell.placer.requests.lock().len();
    way.take();
    for (path, body) in &verbs {
        let wide = ask(path, body, json!(["served", "assembled"]), "k-1").await;
        assert_eq!(
            wide.status,
            StatusCode::BAD_REQUEST,
            "{path}: {}",
            wide.body
        );
        assert_eq!(wide.body["code"], "invalid_request", "{path}");
        let said = wide.body["message"].as_str().unwrap();
        assert!(said.contains("root \"served\""), "{path}: {said}");
        let none = ask(path, body, json!([]), "k-2").await;
        assert_eq!(
            none.status,
            StatusCode::BAD_REQUEST,
            "{path}: {}",
            none.body
        );
    }
    assert_eq!(cell.placer.requests.lock().len(), before);
    // A node may be read before the refusal, and is asked for nothing.
    let calls = way.take();
    let asks = |call: &String| call.starts_with("node") && !call.contains(" GET ");
    assert!(!calls.iter().any(asks), "{calls:?}");

    let made = ask("/v1/sandboxes", &create, json!(["assembled"]), "k-3").await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let request = cell.placer.requests.lock().last().unwrap().clone();
    let workload: Value = serde_json::from_slice(&request.workload).unwrap();
    assert_eq!(workload["rootfs"], json!(["assembled"]));
}
