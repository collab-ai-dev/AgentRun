//! The resume of an archived sandbox, whatever it finds and whatever goes wrong: a resume that was
//! answered with success has its sandbox run at the one node that its anchor names.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_cp_api::clock::SystemClock;
use agentrun_cp_derived::{
    Change, DerivedBackend, DerivedConfig, Entry, HintState, Owner, Version,
};
use agentrun_cp_placement::planner::StartAnswer;
use agentrun_identity::{ArtifactId, OperationId, SandboxId, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_scheduling::{NodeKind, NodeSnapshot};
use axum::Json;
use axum::http::{Method, StatusCode};
use axum::response::IntoResponse;
use futures_util::StreamExt;
use serde_json::{Value, json};
use support::acts::{Act, Acts};
use support::life::{Ahead, Calls, Fault, Faulty, now_ms, refusing};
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
        // A slow confirm is not waited for to its end.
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

/// The restore belongs to the sandbox, not to the caller that asked for it first.
#[tokio::test]
async fn who_comes_after_a_caller_that_left_has_the_restore_that_goes_on() {
    let (cell, id) = cell_with(Where::Archived).await;
    for node in &cell.nodes {
        let slow = Next::Slow(Duration::from_millis(400));
        node.restores.next.lock().push_back(slow);
    }
    let left = tokio::time::timeout(Duration::from_millis(100), resume(&cell, &id, "r-1")).await;
    assert!(left.is_err(), "it was not answered yet");
    let peers = Acts::over(&cell);
    let resumed = resume(&cell, &id, "r-2").await;
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    let mut nodes = cell.nodes.iter();
    let target = nodes.find(|n| !n.restores.sent.lock().is_empty()).unwrap();
    let run = target.restores.sent.lock()[0].execution_id;
    assert_eq!(resumed.body["execution_id"], run.to_string());
    let calls = peers.take();
    let asked = |c: &&String| c.ends_with("restore") || c.contains("restore-");
    assert_eq!(calls.iter().find(asked), None, "{calls:?}");
    assert_eq!(assert_runs(&cell, &id, "the second").await["tenancy"], "1");
    assert_eq!(restores_sent(&cell), 1);
}

/// A read tells how far the sandbox is, and starts, settles and stops nothing.
#[tokio::test]
async fn a_read_of_a_sandbox_on_its_way_disturbs_nothing() {
    for there in [
        Where::AssignedUnsent,
        Where::Restoring,
        Where::RestoreFailed,
    ] {
        let (cell, id) = cell_with(there).await;
        let before = cell.anchor(&id).await;
        let peers = Acts::over(&cell);
        let path = format!("/v1/sandboxes/{id}");
        let read = cell
            .call(Method::GET, &path, Some(TENANT_TOKEN), None)
            .await;
        assert_eq!(read.status, StatusCode::OK, "{there:?}: {}", read.body);
        assert_eq!(read.body["state"], "restoring", "{there:?}");
        // A visitor of a port is to come again.
        let owner = data_plane_owner(&cell, &id).await;
        assert_eq!(owner.status, StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(owner.body["retryable"], true, "{}", owner.body);
        let calls = peers.take();
        let harmless = |call: &String| call.contains(" GET ");
        assert!(calls.iter().all(harmless), "{there:?}: {calls:?}");
        assert_eq!(cell.anchor(&id).await, before, "{there:?}");
    }
    let (cell, id) = cell_with(Where::Archived).await;
    let owner = data_plane_owner(&cell, &id).await;
    assert_eq!(owner.status, StatusCode::CONFLICT, "{}", owner.body);
    assert_eq!(owner.body["code"], "explicit_resume_required");
    assert_eq!(restores_sent(&cell), 0);
}

/// What an ingress asks about a sandbox that it does not find.
async fn data_plane_owner(cell: &Cell, id: &SandboxId) -> Reply {
    let path = format!("/internal/v1/data-plane/sandboxes/{id}/owner");
    cell.call(Method::GET, &path, Some(DP_TOKEN), None).await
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
    let anchor = assert_runs(&cell, &id, "its caller left").await;
    assert_eq!(anchor["tenancy"], "1", "{anchor}");
    assert_eq!(restores_sent(&cell), 1);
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
async fn an_answer_says_what_the_store_confirmed() {
    let (cell, id) = cell_with(Where::Archived).await;
    let late = Arc::new(parking_lot::Mutex::new(0_u32));
    let calls = Calls::default();
    let seen = Arc::clone(&late);
    calls.watch(&cell, STORE, cell.store.clone(), move |call| {
        if call != "store PUT anchors" {
            return None;
        }
        let mut seen = seen.lock();
        *seen += 1;
        // The store does not take the confirm when it is first sent, but soon.
        (*seen == 2).then(|| {
            refusing(
                StatusCode::SERVICE_UNAVAILABLE,
                "capacity_unavailable",
                true,
            )
        })
    });
    let resumed = resume(&cell, &id, "r-1").await;
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    let anchor = cell.anchor(&id).await;
    assert!(
        anchor["pending"].is_null(),
        "the answer came before the confirm: {anchor}"
    );
}

/// Resumes a sandbox of a fresh cell whose store holds the confirm back until a kill of the sandbox
/// is over; answers the resume, and how long the kill took.
async fn killed_before_its_confirm() -> (Reply, Duration) {
    let (cell, id) = cell_with(Where::Archived).await;
    let gate = || Arc::new(tokio::sync::Notify::new());
    let (arrived, killed) = (gate(), gate());
    let (heard, over) = (Arc::clone(&arrived), Arc::clone(&killed));
    let layer = axum::middleware::from_fn(
        move |request: axum::extract::Request, next: axum::middleware::Next| {
            let (heard, over) = (Arc::clone(&heard), Arc::clone(&over));
            async move {
                let (head, body) = request.into_parts();
                let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
                let sent: Value = serde_json::from_slice(&body).unwrap_or_default();
                if sent["command"] == "confirm" {
                    heard.notify_one();
                    over.notified().await;
                }
                next.run(axum::extract::Request::from_parts(head, body.into()))
                    .await
            }
        },
    );
    (cell.transport).serve(STORE, cell.store.clone().layer(layer));
    let path = format!("/v1/sandboxes/{id}");
    let (resumed, took) = tokio::join!(resume(&cell, &id, "r-1"), async {
        arrived.notified().await;
        let began = Instant::now();
        let headers = [("idempotency-key", "k-1")];
        let reply = cell
            .call_with(Method::DELETE, &path, Some(TENANT_TOKEN), None, &headers)
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
        killed.notify_one();
        began.elapsed()
    });
    assert!(!cell.nodes.iter().any(|node| node.runs(&id)));
    (resumed, took)
}

#[tokio::test]
async fn a_run_that_was_killed_before_its_confirm_is_not_answered_as_running() {
    // An answer does not wait for a kill that takes long, as on a busy machine: that one says
    // nothing here.
    for _ in 0..20 {
        let (resumed, took) = killed_before_its_confirm().await;
        if took < Duration::from_millis(150) {
            assert_eq!(resumed.status, StatusCode::GONE, "{}", resumed.body);
            return;
        }
    }
    panic!("no kill of twenty was over in time");
}

#[tokio::test]
async fn a_run_whose_confirm_is_somebody_else_s_is_answered() {
    let (cell, id) = cell_with(Where::Archived).await;
    let writes = Arc::new(parking_lot::Mutex::new(0_u32));
    let calls = Calls::default();
    calls.watch(&cell, STORE, cell.store.clone(), move |call| {
        if call != "store PUT anchors" {
            return None;
        }
        let mut seen = writes.lock();
        *seen += 1;
        // As the store answers while a move of the sandbox is on record.
        (*seen > 1).then(|| refusing(StatusCode::CONFLICT, "anchor_superseded", false))
    });
    let resumed = resume(&cell, &id, "r-1").await;
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    let after = calls.take();
    let refused = after.iter().rposition(|call| call.ends_with("PUT anchors"));
    assert_eq!(after[refused.unwrap() + 1..], ["store GET anchors"]);
    assert!(cell.nodes.iter().any(|node| node.runs(&id)));
}

#[tokio::test]
async fn an_answer_waits_only_a_moment_for_the_confirm() {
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
    let began = Instant::now();
    let resumed = resume(&cell, &id, "r-1").await;
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    assert!(*writes.lock() < 5, "the confirm was still refused");
    let took = began.elapsed();
    assert!(took >= Duration::from_millis(250), "{took:?}");
    assert!(took < Duration::from_secs(2), "{took:?}");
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

/// How many restores the cell's nodes were sent.
fn restores_sent(cell: &Cell) -> usize {
    let sent = cell.nodes.iter().map(|n| n.restores.sent.lock().len());
    sent.sum()
}

/// The node that the resume of an archived sandbox chooses first, and the other one.
async fn in_turn() -> (usize, usize) {
    let (cell, id) = cell_with(Where::Archived).await;
    let resumed = resume(&cell, &id, "r-1").await;
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    first_and_second(&cell)
}

/// The configuration of a replica whose callers wait 5 s for an archived resume, which fences an
/// attempt and gives a target up only after `patience`.
fn patient(cell: &Cell, patience: Duration) -> String {
    let ms = patience.as_millis();
    let text = config_text(cell.dir.path(), "");
    let text = text.replace(
        "restore_fence_after_ms = 500",
        &format!("archived_resume_timeout_secs = 5\nrestore_fence_after_ms = {ms}"),
    );
    let silent = format!("silent_target_after_ms = {}", ms.max(1_000));
    text.replace("silent_target_after_ms = 1000", &silent)
}

/// The anchor names the target before the target hears of it, and nothing else is asked or written:
/// no node resumes what it does not hold, and no operation is made.
#[tokio::test]
async fn a_resume_from_the_archive_is_two_writes_and_one_restore() {
    let (mut cell, id) = cell_with(Where::Archived).await;
    let way = Faulty::new(&cell);
    cell.router = cell.replica(&way, "").await.router();
    way.take();
    let resumed = resume(&cell, &id, "r-1").await;
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    assert_eq!(resumed.body["application_start"], "restored");
    let anchor = assert_runs(&cell, &id, "a resume").await;
    let owner = cell.nodes.iter().find(|n| n.runs(&id)).unwrap();
    let to_owner = format!("{} POST restore", owner.node_id);
    assert_eq!(
        way.take(),
        [
            "nodea GET sandboxes",
            "store GET anchors",
            "store GET artifacts",
            "store PUT anchors",
            to_owner.as_str(),
            "store PUT anchors",
        ]
    );
    let sent = owner.restores.sent.lock()[0].clone();
    assert_eq!(anchor["tenancy"], sent.tenancy.as_str());
    let lease = sent.lease_expires_at - now_ms();
    assert!((1..=900_000).contains(&lease), "{lease}");
    let run = resumed.body["execution_id"].as_str().unwrap();
    assert_eq!(run, sent.execution_id.to_string());

    // The same request has the same answer, and starts nothing.
    let again = resume(&cell, &id, "r-1").await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(again.header("idempotency-replayed"), Some("true"));
    for field in ["execution_id", "data_plane", "state"] {
        assert_eq!(again.body[field], resumed.body[field], "{field}");
    }
    // Another one is told what runs, and the application of a run that it did not start stays.
    let other = resume(&cell, &id, "r-2").await;
    assert_eq!(other.status, StatusCode::OK, "{}", other.body);
    assert_eq!(other.body["execution_id"], resumed.body["execution_id"]);
    let restart = json!({"restart_application": true});
    let refused = resume_with(&cell.router, &id, "r-3", restart.clone()).await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
    assert_eq!(refused.body["code"], "lifecycle_conflict");
    let changed = resume_with(&cell.router, &id, "r-1", restart).await;
    assert_eq!(changed.body["code"], "idempotency_conflict");
    assert_eq!(restores_sent(&cell), 1);
    assert_eq!(cell.anchor(&id).await, anchor);
}

#[tokio::test]
async fn an_archive_that_the_cell_does_not_hold_is_said_to_be_missing() {
    let (cell, id) = cell_with(Where::Archived).await;
    let before = cell.anchor(&id).await;
    let peers = Acts::over(&cell);
    let missing = Act::Refuse(StatusCode::NOT_FOUND, "not_found", false);
    peers.next("store GET artifacts", missing);
    let refused = resume(&cell, &id, "r-1").await;
    assert_eq!(refused.body["code"], "artifact_unavailable");
    assert!(!refused.status.is_success(), "{}", refused.body);
    let made = peers.take();
    // The node that had it is asked to resume it, and says that it does not hold it.
    let (asked, read) = made.split_first().unwrap();
    assert_eq!(asked, "nodea POST resume");
    assert!(
        read.iter().all(|call| call.contains(" GET ")),
        "nothing is written, and no node is told to restore it: {made:?}"
    );
    assert_eq!(cell.anchor(&id).await, before);
}

/// A paused sandbox whose archive commits while its resume is on its way to its node.
#[tokio::test]
async fn a_resume_goes_on_from_the_archive_that_committed_under_it() {
    // The node settled the archive's commit first, or it ended its row before the verb came.
    for (status, code) in [
        (StatusCode::CONFLICT, "lifecycle_conflict"),
        (StatusCode::CONFLICT, "explicit_resume_required"),
        (StatusCode::NOT_FOUND, "not_found"),
    ] {
        for archived in [true, false] {
            let case = format!("{code}, archived: {archived}");
            let cell = Cell::new().await;
            let id = cell.create().await;
            let paused = {
                let mut records = cell.nodes[0].records.lock();
                let record = records.get_mut(&id.to_string()).unwrap();
                record.state = internal::NodeSandboxLifecycle::PausedLocalReady;
                serde_json::to_value(&*record).unwrap()
            };
            if archived {
                cell.archive(&cell.nodes[0], &id, None).await;
            }
            let peers = Acts::over(&cell);
            peers.next("nodea GET sandboxes", Act::Say(paused));
            peers.next("nodea POST resume", Act::Refuse(status, code, false));
            let resumed = resume(&cell, &id, "r-1").await;
            if archived {
                assert_eq!(resumed.status, StatusCode::OK, "{case}: {}", resumed.body);
                let anchor = assert_runs(&cell, &id, &case).await;
                assert_eq!(anchor["tenancy"], "1", "{case}");
            } else if code != "not_found" {
                // What the node says of a sandbox that it still holds stands, and is said once.
                assert_eq!(resumed.status, status, "{case}: {}", resumed.body);
                assert_eq!(resumed.body["code"], code, "{case}");
                assert_eq!(restores_sent(&cell), 0, "{case}");
            }
            let resumes = peers.take();
            let resumes = resumes.iter().filter(|c| c.ends_with("POST resume"));
            let most = if archived || code != "not_found" {
                1
            } else {
                2
            };
            assert!(resumes.count() <= most, "{case}");
        }
    }
}

#[tokio::test]
async fn a_target_that_refuses_is_taken_back_and_cannot_start_the_sandbox_later() {
    let (first, second) = in_turn().await;
    for on_record in [false, true] {
        let (cell, id) = cell_with(Where::Archived).await;
        let refusal = Next::Refuse {
            code: "capacity_unavailable",
            on_record,
        };
        cell.nodes[first].restores.next.lock().push_back(refusal);
        let resumed = resume(&cell, &id, "r-1").await;
        assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
        let anchor = assert_runs(&cell, &id, "the second target").await;
        assert_eq!(anchor["tenancy"], "2", "{anchor}");
        let other = &cell.nodes[second];
        assert_eq!(anchor["owner"]["node_id"], other.node_id.as_str());
        assert_eq!(other.restores.sent.lock()[0].tenancy, "2");
        assert_eq!(other.restores.sent.lock().len(), 1);

        // The restore it refused turns up once more.
        let refused = &cell.nodes[first];
        let sent = refused.restores.sent.lock().clone();
        assert_eq!(sent.len(), 1, "it was asked once");
        assert_eq!(sent[0].tenancy, "1");
        assert!(!sent_late(refused, &id, &sent[0]).await.is_success());
        assert!(!refused.runs(&id), "on record: {on_record}");
    }
}

/// `node` gets `restore` from a replica that is long gone.
async fn sent_late(
    node: &Arc<FakeNode>,
    id: &SandboxId,
    restore: &internal::NodeRestoreRequest,
) -> StatusCode {
    let path = format!("/internal/v1/sandboxes/{id}:restore");
    let body = Some(serde_json::to_value(restore).unwrap());
    let token = Some(node.control_token.as_str());
    let reply = call_at(&node.router(), Method::POST, &path, token, body, &[]).await;
    reply.status
}

/// The anchor counts each attempt once, however often a write of it had to be sent.
#[tokio::test]
async fn an_anchor_write_whose_answer_is_lost_applies_once() {
    let (first, _) = in_turn().await;
    for (refusals, lost, tenancy) in [(0, 0, "1"), (1, 1, "2")] {
        let (mut cell, id) = cell_with(Where::Archived).await;
        for _ in 0..refusals {
            cell.nodes[first]
                .restores
                .next
                .lock()
                .push_back(Next::Refuse {
                    code: "capacity_unavailable",
                    on_record: true,
                });
        }
        let peers = Acts::over(&cell);
        let way = Faulty::new(&cell);
        cell.router = cell.replica(&way, "").await.router();
        // The assignment, or the write that takes it back.
        let writes = "store PUT anchors";
        for _ in 0..lost {
            peers.next(writes, Act::Hold(ready()));
        }
        peers.next(writes, Act::EffectThenDrop);
        let resumed = resume(&cell, &id, "r-1").await;
        assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
        assert!(peers.played());
        let anchor = assert_runs(&cell, &id, "a lost answer").await;
        assert_eq!(anchor["tenancy"], tenancy, "{refusals} refusals");
        assert_eq!(restores_sent(&cell), refusals + 1);
    }
}

/// A gate that is open.
fn ready() -> Arc<tokio::sync::Notify> {
    let gate = Arc::new(tokio::sync::Notify::new());
    gate.notify_one();
    gate
}

/// It says that it does not know the end of the restore, and then that it is at work: a second VM
/// could run beside the first.
#[tokio::test(start_paused = true)]
async fn a_target_that_may_still_restore_keeps_the_sandbox() {
    let (mut cell, id) = cell_with(Where::Archived).await;
    for node in &cell.nodes {
        node.restores.next.lock().push_back(Next::Hold);
    }
    let way = Faulty::new(&cell);
    let text = patient(&cell, Duration::from_millis(500));
    cell.router = cell.replica_of(&way, &text).await.router();
    way.take();
    let resumed = resume(&cell, &id, "r-1").await;
    assert_eq!(resumed.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(resumed.body["code"], "restoring", "{}", resumed.body);
    assert_eq!(resumed.body["retryable"], true);
    let anchor = cell.anchor(&id).await;
    assert_eq!(anchor["tenancy"], "1", "{anchor}");
    assert!(anchor["pending"].is_object(), "{anchor}");
    assert_eq!(restores_sent(&cell), 1);
    let calls = way.take();
    assert!(!calls.iter().any(|c| c.contains("fence")), "{calls:?}");
}

/// Who finds the restore of another asks its target now and then, and leaves it alone.
#[tokio::test(start_paused = true)]
async fn a_resume_waits_for_a_restore_under_way_and_disturbs_nothing() {
    let (cell, id) = cell_with(Where::AssignedUnsent).await;
    let target = &cell.nodes[1];
    let key = id.to_string();
    let stands = |stands| (target.restores).put(&key, 1, earlier().uuid(), stands);
    stands(Stands::Restoring);
    let calls = Calls::default();
    let asked: Arc<parking_lot::Mutex<Vec<tokio::time::Instant>>> = Arc::default();
    let times = Arc::clone(&asked);
    calls.watch(&cell, &target.origin, target.router(), move |call| {
        let mut times = times.lock();
        if call.ends_with("restore-status") {
            times.push(tokio::time::Instant::now());
            // One connection breaks: that proves nothing.
            return (times.len() == 2).then(|| StatusCode::BAD_GATEWAY.into_response());
        }
        None
    });
    let anchor = cell.anchor(&id).await;
    let ends = async {
        tokio::time::sleep(Duration::from_secs(6)).await;
        target.restored(&id, &anchor);
        stands(Stands::Running);
    };
    let (resumed, ()) = tokio::join!(resume(&cell, &id, "r-1"), ends);
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    let made = calls.take();
    let touched = |call: &&String| call.contains("fence") || call.ends_with("POST restore");
    assert_eq!(made.iter().find(touched), None, "{made:?}");
    let anchor = cell.anchor(&id).await;
    assert_eq!(anchor["tenancy"], "1", "{anchor}");
    assert_eq!(anchor["owner"]["node_id"], target.node_id.as_str());
    let asked = asked.lock();
    let waits: Vec<_> = asked.windows(2).map(|w| w[1] - w[0]).collect();
    // Each wait is about twice the last one, and about a second in the end.
    assert!(waits[0] < Duration::from_millis(200), "{waits:?}");
    assert!((8..=12).contains(&asked.len()), "{waits:?}");
    let longest = waits.iter().max().unwrap();
    assert!(*longest <= Duration::from_millis(1_300), "{waits:?}");
}

/// The replica that chose the target stopped before it sent the restore, or its call is still on
/// its way.
#[tokio::test(start_paused = true)]
async fn an_attempt_its_target_does_not_know_is_waited_for_first_and_fenced_later() {
    for (ahead, is_old) in [(1_000, false), (60_000, true)] {
        let (mut cell, id) = cell_with(Where::AssignedUnsent).await;
        let way = Faulty::new(&cell);
        let text = patient(&cell, Duration::from_secs(30));
        let clock = Arc::new(Ahead(SystemClock::new(), ahead));
        cell.router = cell.replica_at(&way, &text, clock).await.router();
        way.take();
        let resumed = resume(&cell, &id, "r-1").await;
        let calls = way.take();
        let fences = calls.iter().filter(|c| c.contains("fence")).count();
        let anchor = cell.anchor(&id).await;
        if !is_old {
            assert_eq!(resumed.body["code"], "restoring", "{}", resumed.body);
            assert_eq!((fences, restores_sent(&cell)), (0, 0), "{calls:?}");
            assert_eq!(anchor["tenancy"], "1", "{anchor}");
            assert!(anchor["pending"].is_object(), "{anchor}");
            continue;
        }
        assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
        assert_eq!((fences, restores_sent(&cell)), (1, 1), "{calls:?}");
        let anchor = assert_runs(&cell, &id, "an old attempt").await;
        assert_eq!(anchor["tenancy"], "2", "{anchor}");
        // The first replica's restore arrives after all.
        let ran = cell.nodes.iter().find(|n| n.runs(&id)).unwrap();
        let mut late = ran.restores.sent.lock()[0].clone();
        late.tenancy = "1".to_owned();
        late.operation_id = earlier().uuid();
        let status = sent_late(&cell.nodes[1], &id, &late).await;
        assert!(!status.is_success());
        assert_runs(&cell, &id, "the late restore").await;
    }
}

/// The target of another's restore does not answer. That its stream fell silent is a sign that it
/// is gone; that this replica never had one is none.
#[tokio::test(start_paused = true)]
async fn a_silent_target_is_passed_over_only_where_it_was_heard_before() {
    for heard in [true, false] {
        let (mut cell, id) = cell_with(Where::AssignedUnsent).await;
        let target = &cell.nodes[1];
        cell.transport.remove(&target.origin);
        if heard {
            cell.placer.restate(target, |fact| fact.live = false);
        } else {
            let key = target.key();
            cell.placer.facts.lock().retain(|fact| fact.key != key);
        }
        let before = cell.anchor(&id).await;
        let way = Faulty::new(&cell);
        let text = patient(&cell, Duration::from_secs(30));
        cell.router = cell.replica_of(&way, &text).await.router();
        let began = tokio::time::Instant::now();
        let resumed = resume(&cell, &id, "r-1").await;
        let after = cell.anchor(&id).await;
        if heard {
            assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
            assert!(began.elapsed() < Duration::from_secs(1));
            assert_eq!(after["tenancy"], "2", "{after}");
            assert_eq!(after["owner"]["node_id"], cell.nodes[0].node_id.as_str());
        } else {
            assert_eq!(resumed.body["code"], "restoring", "{}", resumed.body);
            assert_eq!(after, before);
        }
    }
}

/// Another replica told the shared directory that the run is there: a tenant may have heard of it,
/// and what it did since is only there.
#[tokio::test(start_paused = true)]
async fn a_run_that_somebody_was_told_of_is_never_passed_over() {
    let (mut cell, id) = cell_with(Where::RestoredUnconfirmed).await;
    let target = &cell.nodes[1];
    let entry = Entry {
        sandbox_id: id.to_string(),
        data_plane_address: "https://nodeb.data.test:443".to_owned(),
        state: HintState::Running,
        warm: None,
        version: Version {
            tenancy: 1,
            owner: Owner {
                node_id: target.node_id.clone(),
                instance: target.instance.to_string(),
            },
            seq: 9,
        },
    };
    let key = DerivedConfig::api_server("agentrun").sandbox_key(&id.to_string());
    let round = [(key, Change::Publish(entry))];
    cell.derived.write_directory(&round, 600).await.unwrap();
    cell.transport.remove(&target.origin);
    cell.placer.restate(target, |fact| fact.live = false);
    let before = cell.anchor(&id).await;
    let way = Faulty::new(&cell);
    let text = patient(&cell, Duration::from_millis(500));
    cell.router = cell.replica_of(&way, &text).await.router();
    way.take();
    let resumed = resume(&cell, &id, "r-1").await;
    assert_eq!(resumed.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(resumed.body["retryable"], true, "{}", resumed.body);
    assert_eq!(cell.anchor(&id).await, before);
    assert_eq!(restores_sent(&cell), 0);
    let calls = way.take();
    assert!(!calls.iter().any(|c| c.contains("PUT")), "{calls:?}");
}

/// A checkpoint of the disks alone boots at the size that its resume names. One of the memory runs
/// at the size that it was taken at, and is resized then.
#[tokio::test]
async fn a_resume_of_another_size_boots_at_it_or_is_resized_once() {
    for cold in [true, false] {
        let cell = Cell::new().await;
        let id = cell.create().await;
        let home = &cell.nodes[0];
        let record = home.records.lock()[&id.to_string()].clone();
        let mut commit = support::life::archive_commit(home, &record, &id, None);
        let spec = &mut commit["commit"]["restore_spec"];
        spec["vcpus_max"] = json!(8);
        spec["mem_resize"] = json!({"mode": "grow_and_shrink", "max_mib": 8_192});
        if cold {
            commit["commit"]["resume_mode"] = json!("cold_boot");
        }
        let path = "/internal/v1/archives/commits";
        let (status, answer) = cell.store_call(Method::POST, path, commit).await;
        assert_eq!(status, StatusCode::OK, "{answer}");
        home.moved_away(&id);
        let before = cell.anchor(&id).await;

        let odd = resume_with(&cell.router, &id, "r-0", json!({"mem_mib": 4_097})).await;
        assert_eq!(odd.status, StatusCode::BAD_REQUEST, "{}", odd.body);
        assert_eq!(cell.anchor(&id).await, before);

        let size = json!({"vcpus": 4, "mem_mib": 4_096});
        let resumed = resume_with(&cell.router, &id, "r-1", size).await;
        assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
        assert_eq!(resumed.body["vcpus"], 4);
        assert_eq!(resumed.body["mem_mib"], 4_096);
        assert_eq!(restores_sent(&cell), 1);
        let owner = cell.nodes.iter().find(|n| n.runs(&id)).unwrap();
        let sent = owner.restores.sent.lock()[0].restore_spec.clone();
        let restored = (sent.resources.vcpus, sent.resources.mem_mib);
        assert_eq!(restored, if cold { (4, 4_096) } else { (2, 2_048) });
        let verbs = owner.verbs.lock();
        let mut resizes = verbs.iter().filter(|(verb, _)| verb == "resize");
        if cold {
            assert!(resizes.next().is_none());
        } else {
            let (_, resize) = resizes.next().unwrap();
            let to = (resize["vcpus"].clone(), resize["mem_mib"].clone());
            assert_eq!(to, (json!(4), json!(4_096)), "{resize}");
            assert!(resizes.next().is_none());
        }
    }
}

/// What a node, or a proxy before it, says amiss about a restore is no word that the run is not
/// there.
#[tokio::test]
async fn a_strange_answer_about_a_restore_neither_takes_it_back_nor_repeats_it() {
    let refuse = |status, code| Act::Refuse(status, code, false);
    for strange in [
        refuse(StatusCode::UNAUTHORIZED, "unauthenticated"),
        refuse(StatusCode::FORBIDDEN, "forbidden"),
        Act::Refuse(StatusCode::INTERNAL_SERVER_ERROR, "internal", true),
        Act::Page(StatusCode::OK),
        Act::Page(StatusCode::UNAUTHORIZED),
        Act::Page(StatusCode::NOT_FOUND),
        Act::Page(StatusCode::CONFLICT),
        Act::Drop,
    ] {
        let (cell, id) = cell_with(Where::RestoredUnconfirmed).await;
        let peers = Acts::over(&cell);
        peers.next("nodeb POST restore-status", strange.clone());
        let mut resumed = resume(&cell, &id, "r-1").await;
        assert!(peers.played(), "{strange:?}");
        if resumed.status != StatusCode::OK {
            assert!(resumed.status.is_server_error(), "{strange:?}");
            resumed = resume(&cell, &id, "r-1").await;
        }
        assert_eq!(
            resumed.status,
            StatusCode::OK,
            "{strange:?}: {}",
            resumed.body
        );
        let anchor = assert_runs(&cell, &id, "a strange answer").await;
        assert_eq!(anchor["tenancy"], "1", "{strange:?}");
        assert_eq!(restores_sent(&cell), 0, "{strange:?}");
    }
    // The target ran it, and its answer is of no use.
    for lost in [
        Act::EffectThenDrop,
        Act::EffectThenCut,
        Act::EffectThenFlood,
    ] {
        let (cell, id) = cell_with(Where::Archived).await;
        let peers = Acts::over(&cell);
        for node in ["nodea", "nodeb"] {
            peers.next(&format!("{node} POST restore"), lost.clone());
        }
        let resumed = resume(&cell, &id, "r-1").await;
        assert_eq!(resumed.status, StatusCode::OK, "{lost:?}: {}", resumed.body);
        let anchor = assert_runs(&cell, &id, "a lost answer").await;
        assert_eq!(anchor["tenancy"], "1", "{lost:?}");
        assert_eq!(restores_sent(&cell), 1, "{lost:?}");
    }
}

/// The placement step counts a sandbox at the node that it was sent to before the node reports it,
/// and gives the room back where the node refused it.
#[tokio::test]
async fn a_resume_tells_the_placement_step_what_it_sent_and_what_was_answered() {
    let (first, second) = in_turn().await;
    for (code, said) in [
        ("capacity_unavailable", StartAnswer::Busy),
        ("unsupported_combination", StartAnswer::Refused),
    ] {
        let (cell, id) = cell_with(Where::Archived).await;
        let refuse = Next::Refuse {
            code,
            on_record: true,
        };
        cell.nodes[first].restores.next.lock().push_back(refuse);
        let resumed = resume(&cell, &id, "r-1").await;
        assert_eq!(resumed.status, StatusCode::OK, "{code}: {}", resumed.body);
        let starts = cell.placer.starts.lock().clone();
        assert_eq!(
            starts,
            [
                (cell.nodes[first].key(), Some(said)),
                (cell.nodes[second].key(), Some(StartAnswer::Started)),
            ],
            "{code}"
        );
    }
}

/// Its incarnation is over: whatever answers at its address is not the node that was assigned.
#[tokio::test]
async fn a_target_that_left_the_cell_is_passed_over_without_a_question() {
    let (cell, id) = cell_with(Where::TargetWithdrawn).await;
    let peers = Acts::over(&cell);
    let resumed = resume(&cell, &id, "r-1").await;
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    let anchor = assert_runs(&cell, &id, "elsewhere").await;
    assert_eq!(anchor["tenancy"], "2", "{anchor}");
    let calls = peers.take();
    assert!(!calls.iter().any(|c| c.starts_with("nodeb")), "{calls:?}");
}
