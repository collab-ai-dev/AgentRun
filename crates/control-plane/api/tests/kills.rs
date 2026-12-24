//! A kill, whatever it finds and whatever goes wrong: a sandbox whose kill was answered with
//! success runs nowhere, and its anchor, where it has one, is a tombstone.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_identity::{OperationId, SandboxId, Uuid};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use support::life::{Calls, Fault, Faulty, refusing};
use support::restores::Stands;
use support::*;

/// The operation of the resume that a sandbox's pending restore belongs to.
fn resume_op() -> OperationId {
    OperationId::from_uuid(Uuid::from_bytes(u128::to_be_bytes(0x77)))
}

async fn kill(cell: &Cell, id: &SandboxId, key: &str) -> Reply {
    let headers = [("idempotency-key", key)];
    let path = format!("/v1/sandboxes/{id}");
    cell.call_with(Method::DELETE, &path, Some(TENANT_TOKEN), None, &headers)
        .await
}

/// Where a sandbox is when its kill comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Where {
    /// It never left the node that made it.
    Home,
    /// Paused there, and the store took a commit of its archive that the node has no answer to.
    ArchivedUnheard,
    /// The same, and the store has not seen the commit.
    CommitOnItsWay,
    Archived,
    /// Its restore is assigned to a node that never got it.
    AssignedUnsent,
    /// Its restore still fetches.
    Restoring,
    /// Its restore is over, and nobody told the store.
    RestoredUnconfirmed,
    /// Its restore failed at its target.
    RestoreFailed,
    /// It runs where it was restored, and that is known.
    Moved,
    /// It ran on a node whose host is gone.
    HostGone,
}

const EVERYWHERE: [Where; 10] = [
    Where::Home,
    Where::ArchivedUnheard,
    Where::CommitOnItsWay,
    Where::Archived,
    Where::AssignedUnsent,
    Where::Restoring,
    Where::RestoredUnconfirmed,
    Where::RestoreFailed,
    Where::Moved,
    Where::HostGone,
];

/// A cell with a sandbox that is `there`.
async fn cell_with(there: Where) -> (Cell, SandboxId) {
    let cell = Cell::new().await;
    let id = cell.create().await;
    let home = &cell.nodes[0];
    let away = &cell.nodes[1];
    let key = id.to_string();
    match there {
        Where::Home => return (cell, id),
        Where::ArchivedUnheard | Where::CommitOnItsWay => {
            if there == Where::ArchivedUnheard {
                cell.archive(home, &id, None).await;
            }
            let mut records = home.records.lock();
            let row = records.get_mut(&key).unwrap();
            row.state = agentrun_internal_api::models::NodeSandboxLifecycle::Archiving;
            row.ended_here = None;
            row.archive_in_flight = Some(true);
            drop(records);
            return (cell, id);
        }
        _ => {}
    }
    cell.archive(home, &id, None).await;
    if there == Where::Archived {
        return (cell, id);
    }
    let anchor = cell.assign(&id, away, resume_op()).await;
    match there {
        Where::AssignedUnsent => {}
        Where::Restoring => away
            .restores
            .put(&key, 1, resume_op().uuid(), Stands::Restoring),
        Where::RestoreFailed => away
            .restores
            .put(&key, 1, resume_op().uuid(), Stands::Failed),
        _ => {
            away.restores
                .put(&key, 1, resume_op().uuid(), Stands::Running);
            away.restored(&id, &anchor);
        }
    }
    if matches!(there, Where::Moved | Where::HostGone) {
        cell.confirm(&id).await;
    }
    if there == Where::HostGone {
        away.records.lock().clear();
        cell.host_gone(1).await;
    }
    (cell, id)
}

/// What stands once the kill of `id` was answered with success.
async fn assert_over(cell: &Cell, id: &SandboxId, there: Where, why: &str) {
    for node in &cell.nodes {
        assert!(!node.runs(id), "{there:?} {why}: {} runs it", node.node_id);
    }
    let anchor = cell.anchor(id).await;
    if there == Where::Home {
        assert_eq!(anchor, Value::Null, "{why}");
    } else {
        assert_eq!(anchor["state"], "deleted", "{there:?} {why}: {anchor}");
        assert_eq!(anchor["reason"], "killed", "{there:?} {why}");
    }
}

#[tokio::test]
async fn a_kill_ends_a_sandbox_wherever_it_is() {
    for there in EVERYWHERE {
        let (cell, id) = cell_with(there).await;
        let killed = kill(&cell, &id, "k-1").await;
        assert_eq!(killed.status, StatusCode::OK, "{there:?}: {}", killed.body);
        assert_eq!(killed.body["state"], "killing", "{there:?}");
        assert_eq!(killed.body["sandbox_id"], id.to_string());
        assert_eq!(killed.body["template"], "base", "{there:?}");
        assert_eq!(killed.header("idempotency-replayed"), None, "{there:?}");
        assert_over(&cell, &id, there, "killed").await;
        // The same kill again is answered the same; another one finds the sandbox gone.
        let again = kill(&cell, &id, "k-1").await;
        assert_eq!(again.status, StatusCode::OK, "{there:?}: {}", again.body);
        assert_eq!(
            again.header("idempotency-replayed"),
            Some("true"),
            "{there:?}"
        );
        let other = kill(&cell, &id, "k-2").await;
        assert_eq!(other.status, StatusCode::GONE, "{there:?}: {}", other.body);
        assert_over(&cell, &id, there, "killed again").await;
    }
}

#[tokio::test]
async fn a_kill_of_a_sandbox_that_never_moved_calls_no_store() {
    let (cell, id) = cell_with(Where::Home).await;
    let calls = Calls::default();
    calls.watch(&cell, STORE, cell.store.clone(), |_| None);
    let killed = kill(&cell, &id, "k-1").await;
    assert_eq!(killed.status, StatusCode::OK, "{}", killed.body);
    let other = kill(&cell, &id, "k-2").await;
    assert_eq!(other.status, StatusCode::GONE, "{}", other.body);
    assert_eq!(calls.take(), [""; 0]);

    // So it is no worse while the store is away.
    let (cell, id) = cell_with(Where::Home).await;
    cell.transport.remove(STORE);
    let killed = kill(&cell, &id, "k-1").await;
    assert_eq!(killed.status, StatusCode::OK, "{}", killed.body);
    let other = kill(&cell, &id, "k-2").await;
    assert_eq!(other.status, StatusCode::GONE, "{}", other.body);
    assert_over(&cell, &id, Where::Home, "without the store").await;
}

#[tokio::test]
async fn a_kill_follows_a_run_that_moved_once() {
    let (cell, id) = cell_with(Where::Moved).await;
    let calls = Calls::default();
    calls.watch(&cell, STORE, cell.store.clone(), |_| None);
    for node in &cell.nodes {
        calls.watch(&cell, &node.origin, node.router(), |_| None);
    }
    let killed = kill(&cell, &id, "k-1").await;
    assert_eq!(killed.status, StatusCode::OK, "{}", killed.body);
    let once = [
        "nodea POST kill",
        "store GET anchors",
        "nodeb POST kill",
        "store PUT anchors",
    ];
    assert_eq!(calls.take(), once);
}

/// A host that was given up comes back with the run it had, and the sandbox runs elsewhere from
/// its replica: the kill that meets the old run is not over with it.
#[tokio::test]
async fn a_kill_that_ended_a_run_left_behind_ends_the_present_one_too() {
    let (cell, id) = cell_with(Where::Moved).await;
    let mut old = cell.nodes[0].record(&id);
    old.archive_in_flight = Some(true);
    cell.nodes[0].hold(old);
    assert!(cell.nodes.iter().all(|node| node.runs(&id)));
    let killed = kill(&cell, &id, "k-1").await;
    assert_eq!(killed.status, StatusCode::OK, "{}", killed.body);
    assert_over(&cell, &id, Where::Moved, "killed").await;
    assert_eq!(cell.anchor(&id).await["tenancy"], "1");
}

/// Only a sandbox that nobody knows has a create on its way.
#[tokio::test]
async fn a_kill_of_an_archived_sandbox_cancels_no_create() {
    let (cell, id) = cell_with(Where::Archived).await;
    let calls = Calls::default();
    for node in &cell.nodes {
        calls.watch(&cell, &node.origin, node.router(), |_| None);
    }
    let killed = kill(&cell, &id, "k-1").await;
    assert_eq!(killed.status, StatusCode::OK, "{}", killed.body);
    let made = calls.take();
    assert!(!made.iter().any(|c| c.contains("cancel")), "{made:?}");
    assert_over(&cell, &id, Where::Archived, "killed").await;
}

/// The crash table: each call of each kill loses its answer, or is the last that the replica
/// makes. The caller asks again, at another replica, and then the kill is whole.
#[tokio::test]
async fn whatever_call_goes_wrong_a_repeat_ends_the_sandbox() {
    for there in EVERYWHERE {
        let steps = {
            let (mut cell, id) = cell_with(there).await;
            let faulty = Faulty::new(&cell);
            cell.router = cell.replica(&faulty, "").await.router();
            faulty.take();
            let killed = kill(&cell, &id, "k-1").await;
            assert_eq!(killed.status, StatusCode::OK, "{there:?}: {}", killed.body);
            faulty.take()
        };
        assert!(!steps.is_empty());
        for at in 0..steps.len() {
            for fault in [Fault::AnswerLost, Fault::Stopped] {
                let why = format!("{fault:?} at {at} of {steps:?}");
                let (mut cell, id) = cell_with(there).await;
                let next = cell.router.clone();
                let faulty = Faulty::new(&cell);
                cell.router = cell.replica(&faulty, "").await.router();
                faulty.arm(at, fault);
                let first = faulty.drive(kill(&cell, &id, "k-1")).await;
                assert_eq!(first.is_none(), fault == Fault::Stopped, "{there:?} {why}");
                if let Some(first) = first {
                    if first.status == StatusCode::OK {
                        // The answer that was lost did not matter.
                        assert_over(&cell, &id, there, &why).await;
                    } else {
                        assert!(first.status.is_server_error(), "{why}: {}", first.body);
                        assert_eq!(first.body["retryable"], true, "{why}: {}", first.body);
                    }
                }
                cell.router = next;
                let again = kill(&cell, &id, "k-1").await;
                assert_eq!(
                    again.status,
                    StatusCode::OK,
                    "{there:?} {why}: {}",
                    again.body
                );
                assert_over(&cell, &id, there, &why).await;
            }
        }
    }
}

#[tokio::test]
async fn a_commit_or_a_restore_that_comes_after_the_kill_changes_nothing() {
    let (cell, id) = cell_with(Where::CommitOnItsWay).await;
    let commit = {
        let node = &cell.nodes[0];
        let record = node.records.lock()[&id.to_string()].clone();
        support::life::archive_commit(node, &record, &id, None)
    };
    kill(&cell, &id, "k-1").await;
    let path = "/internal/v1/archives/commits";
    let (_, answer) = cell.store_call(Method::POST, path, commit).await;
    assert_eq!(answer["outcome"], "deleted", "{answer}");
    assert_over(&cell, &id, Where::CommitOnItsWay, "the late commit").await;

    let (cell, id) = cell_with(Where::AssignedUnsent).await;
    kill(&cell, &id, "k-1").await;
    // The fence stands before the restore that was on its way.
    let stands = cell.nodes[1].restores.stands(&id.to_string(), 1);
    assert_eq!(stands, Some(Stands::Failed));
}

#[tokio::test]
async fn a_target_that_does_not_answer_leaves_the_anchor_as_it_is() {
    for there in [Where::Restoring, Where::Moved] {
        let (cell, id) = cell_with(there).await;
        let before = cell.anchor(&id).await;
        cell.transport.remove(&cell.nodes[1].origin);
        let refused = kill(&cell, &id, "k-1").await;
        assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE, "{there:?}");
        assert_eq!(refused.body["retryable"], true, "{}", refused.body);
        assert_eq!(cell.anchor(&id).await, before, "{there:?}");
        cell.transport
            .serve(&cell.nodes[1].origin, cell.nodes[1].router());
        assert_eq!(kill(&cell, &id, "k-1").await.status, StatusCode::OK);
        assert_over(&cell, &id, there, "back again").await;
    }
}

#[tokio::test]
async fn a_store_that_is_away_after_the_node_s_kill_is_no_success() {
    let (cell, id) = cell_with(Where::Moved).await;
    let calls = Calls::default();
    calls.watch(&cell, STORE, cell.store.clone(), |call| {
        call.contains("PUT")
            .then(|| refusing(StatusCode::SERVICE_UNAVAILABLE, "internal", true))
    });
    let refused = kill(&cell, &id, "k-1").await;
    assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(!cell.nodes[1].runs(&id));
    calls.watch(&cell, STORE, cell.store.clone(), |_| None);
    let again = kill(&cell, &id, "k-1").await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_over(&cell, &id, Where::Moved, "the store is back").await;
}

#[tokio::test]
async fn a_kill_gives_up_after_three_anchors() {
    let (cell, id) = cell_with(Where::Archived).await;
    let calls = Calls::default();
    calls.watch(&cell, STORE, cell.store.clone(), |call| {
        call.contains("PUT")
            .then(|| refusing(StatusCode::CONFLICT, "anchor_superseded", false))
    });
    let refused = kill(&cell, &id, "k-1").await;
    assert_eq!(
        refused.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        refused.body
    );
    assert_eq!(refused.body["code"], "owner_unavailable");
    let writes = calls.take().iter().filter(|c| c.contains("PUT")).count();
    assert_eq!(writes, 3);
}

/// A sandbox that a kill meets at its node and that its archive took away in between.
#[tokio::test]
async fn a_kill_that_an_archive_overtook_deletes_the_archive() {
    let (cell, id) = cell_with(Where::Home).await;
    // The node answered the hint a moment ago; its archive has committed since.
    cell.archive(&cell.nodes[0], &id, None).await;
    let killed = kill(&cell, &id, "k-1").await;
    assert_eq!(killed.status, StatusCode::OK, "{}", killed.body);
    assert_over(&cell, &id, Where::Archived, "overtaken").await;
}

/// The ID of an attempt whose create has not come to its node yet.
fn attempt(cell: &Cell) -> SandboxId {
    let made = OperationId::new_create();
    cell.nodes[0].attempt(cell.tenant(), made)
}

#[tokio::test]
async fn a_kill_before_its_create_arrives_refuses_the_create() {
    let cell = Cell::new().await;
    let id = attempt(&cell);
    let calls = Calls::default();
    calls.watch(&cell, STORE, cell.store.clone(), |_| None);
    for key in ["k-1", "k-2"] {
        let answer = kill(&cell, &id, key).await;
        assert_eq!(answer.status, StatusCode::NOT_FOUND, "{}", answer.body);
        assert_eq!(calls.take(), ["store GET anchors"]);
        let cancelled = cell.nodes[0].restores.cancelled.lock().clone();
        assert!(cancelled.contains(&id.to_string()));
    }

    // The create was faster.
    let id = attempt(&cell);
    let calls = Calls::default();
    let node = std::sync::Arc::clone(&cell.nodes[0]);
    calls.watch(&cell, &node.origin, node.router(), {
        let node = std::sync::Arc::clone(&node);
        move |call| {
            if call.ends_with("cancel-create") {
                node.hold(node.record(&id));
            }
            None
        }
    });
    let answer = kill(&cell, &id, "k-1").await;
    assert_eq!(answer.status, StatusCode::OK, "{}", answer.body);
    assert!(!node.runs(&id));
    assert_eq!(
        calls.take(),
        [
            "nodea GET sandboxes",
            "nodea POST cancel-create",
            "nodea POST kill"
        ]
    );
}

#[tokio::test]
async fn a_birth_node_that_does_not_answer_is_no_proof() {
    let cell = Cell::new().await;
    let id = attempt(&cell);
    let origin = &cell.nodes[0].origin;
    let calls = Calls::default();
    calls.watch(&cell, origin, cell.nodes[0].router(), |call| {
        call.ends_with("cancel-create")
            .then(|| refusing(StatusCode::SERVICE_UNAVAILABLE, "internal", true))
    });
    let refused = kill(&cell, &id, "k-1").await;
    assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE);
    cell.transport.remove(origin);
    let refused = kill(&cell, &id, "k-1").await;
    assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(refused.body["code"], "owner_unavailable");
}

#[tokio::test]
async fn a_node_s_word_ends_the_anchor_of_the_run_that_ended_there() {
    let kill = Uuid::from_bytes(u128::to_be_bytes(0x99));
    for (there, node, tenancy, killed, outcome, left) in [
        (Where::Moved, 1, "1", true, "settled", "deleted"),
        (Where::Moved, 1, "1", false, "settled", "deleted"),
        (Where::ArchivedUnheard, 0, "0", true, "settled", "deleted"),
        // Nobody killed the sandbox: its archive is what it is now.
        (Where::ArchivedUnheard, 0, "0", false, "settled", "archived"),
        (Where::CommitOnItsWay, 0, "0", true, "settled", "deleted"),
        (Where::CommitOnItsWay, 0, "0", false, "settled", ""),
        // A restore is settled first.
        (Where::Restoring, 1, "1", true, "pending", "active"),
        // Only the run's own node says that it ended.
        (Where::CommitOnItsWay, 1, "0", true, "settled", ""),
        (Where::Moved, 0, "1", true, "settled", "active"),
        (Where::Moved, 1, "0", true, "settled", "active"),
    ] {
        let what = format!("{there:?} at node {node}, tenancy {tenancy}, killed {killed}");
        let (cell, id) = cell_with(there).await;
        let report = json!({
            "sandbox_id": id.to_string(), "tenancy": tenancy,
            "kill_operation_id": killed.then_some(kill), "commit_may_land": tenancy == "0"
        });
        for _ in 0..2 {
            let answer = cell
                .call(
                    Method::POST,
                    "/internal/v1/runs:ended",
                    Some(&cell.nodes[node].identity_token),
                    Some(report.clone()),
                )
                .await;
            assert_eq!(answer.status, StatusCode::OK, "{what}: {}", answer.body);
            assert_eq!(answer.body["outcome"], outcome, "{what}");
            let anchor = cell.anchor(&id).await;
            assert_eq!(anchor["state"].as_str().unwrap_or(""), left, "{what}");
            if left == "deleted" {
                let (reason, operation) = match killed {
                    true => ("killed", json!(kill)),
                    false => ("expired", Value::Null),
                };
                assert_eq!(anchor["reason"], reason, "{what}");
                assert_eq!(anchor["operation_id"], operation, "{what}");
            }
        }
    }
}
