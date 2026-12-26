//! An operation from its plan to its end: which plans are taken, what a reader of the pending ones
//! sees, and what may still change.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use axum::http::Method;
use serde_json::{Value, json};
use support::cell::*;
use support::*;

const OPERATIONS: &str = "/internal/v1/operations";

/// Every operation that has not ended, as its ID and its revision.
async fn pending(cell: &Cell) -> Vec<(String, u64)> {
    let page = cell.get(&format!("{OPERATIONS}/pending"), ADMIN).await;
    let page = page.expect(200);
    let events = page["events"].as_array().unwrap();
    let horizon = page["current_revision"].as_u64().unwrap();
    let of = |event: &Value| {
        assert!(event["global_revision"].as_u64().unwrap() <= horizon);
        let operation = &event["operation"];
        let id = operation["operation_id"].as_str().unwrap().to_owned();
        (id, operation["revision"].as_u64().unwrap())
    };
    events.iter().map(of).collect()
}

/// Writes what `change` says to an operation, as the holder of its lease.
async fn step(cell: &Cell, n: u128, change: Value) -> Reply {
    let view = cell.operation_now(op(n)).await;
    let path = format!("{OPERATIONS}/{}", op(n));
    let lease = json!({"holder": "w1", "ttl_secs": 300});
    let lease = cell.post(&format!("{path}/lease"), ADMIN, lease).await;
    let mut body = json!({
        "expected_revision": view["revision"], "holder": "w1",
        "lease_fence": lease.expect(200)["fence"], "status": "running", "phase": view["phase"],
        "artifact_progress": null, "sandbox_progress": null, "children": view["children"],
        "result": null, "error": null
    });
    for (key, value) in change.as_object().unwrap() {
        body[key] = value.clone();
    }
    let body = Some(body);
    cell.call(Method::PATCH, &path, Some(ADMIN), body).await
}

async fn fail(cell: &Cell, n: u128, message: &str) -> Reply {
    let error = json!({
        "code": "internal", "message": message, "retryable": false,
        "request_id": op(77).to_string()
    });
    let path = format!("{OPERATIONS}/{}/failure", op(n));
    cell.post(&path, ADMIN, json!({"error": error})).await
}

fn child(slot: u32, state: &str, nodes: &[Value]) -> Value {
    let error = json!({
        "code": "capacity_unavailable", "message": "no node had room", "retryable": true,
        "request_id": op(77).to_string()
    });
    json!({
        "slot": slot, "state": state, "sandbox_id": null, "node_operation_id": null,
        "nodes": nodes, "labels": {}, "remote_memory": ["device"], "rootfs": ["served"],
        "error": if state == "rejected" { error } else { Value::Null },
        "archive_target": "object_storage"
    })
}

fn fork(n: u128, children: Vec<Value>) -> Value {
    let mut create = create_operation(op(n), TENANT, &format!("fork-{n}"), "f");
    create["children"] = json!(children);
    create
}

#[tokio::test]
async fn the_pending_list_names_an_operation_once_as_it_stands() {
    let cell = Cell::new().await;
    cell.post(OPERATIONS, API, fork(1, Vec::new()))
        .await
        .expect(201);
    assert_eq!(pending(&cell).await, [(op(1).to_string(), 1)]);
    let answer = step(&cell, 1, json!({"phase": "checkpointing"})).await;
    assert_eq!(answer.expect(200)["revision"], 2);
    assert_eq!(pending(&cell).await, [(op(1).to_string(), 2)]);
}

#[tokio::test]
async fn an_operation_waits_on_the_pending_list_until_it_ends() {
    let cell = Cell::new().await;
    for n in 1..=11 {
        cell.post(OPERATIONS, API, fork(n, Vec::new()))
            .await
            .expect(201);
        if n > 1 {
            fail(&cell, n, "gone").await.expect(200);
        }
        cell.clock.advance(60_000);
    }
    assert_eq!(pending(&cell).await, [(op(1).to_string(), 1)]);
    fail(&cell, 1, "gone").await.expect(200);
    assert_eq!(pending(&cell).await, []);
}

#[tokio::test]
async fn an_operation_fails_once_and_keeps_its_first_reason() {
    let cell = Cell::new().await;
    cell.post(OPERATIONS, API, fork(1, Vec::new()))
        .await
        .expect(201);
    let failed = fail(&cell, 1, "the first").await.expect(200).clone();
    assert_eq!(failed["status"], "failed");
    assert_eq!(failed["revision"], 2);
    assert_eq!(failed["error"]["message"], "the first");
    cell.clock.advance(1_000);
    assert_eq!(
        fail(&cell, 1, "the second").await.expect(200),
        &failed,
        "it has ended"
    );
    assert_eq!(cell.operation_now(op(1)).await, failed);
    fail(&cell, 9, "nobody's").await.refused(404, "not_found");
}

#[tokio::test]
async fn a_pause_carries_its_sandbox_and_its_deadline_and_no_plan() {
    let cell = Cell::new().await;
    let pause = operation_of("pause", op(1), TENANT, "k", "p");
    let fork = fork(1, Vec::new());
    let with = |field: &str, value: Value| {
        let mut create = pause.clone();
        create[field] = value;
        create
    };
    for (what, create) in [
        ("no deadline", with("deadline", Value::Null)),
        (
            "another milestone",
            with("requested_completion", json!("artifact_ready")),
        ),
        (
            "a staged artifact",
            with("artifact_stage", fork["artifact_stage"].clone()),
        ),
        (
            "a fork's plan",
            with("coordinator_plan", fork["coordinator_plan"].clone()),
        ),
    ] {
        let answer = cell.post(OPERATIONS, API, create).await;
        assert_eq!(answer.status.as_u16(), 400, "{what}: {:#}", answer.body);
        cell.get(&format!("{OPERATIONS}/{}", op(1)), API)
            .await
            .refused(404, "not_found");
    }
    let made = cell.post(OPERATIONS, API, pause.clone()).await;
    let made = made.expect(201).clone();
    // The client asks again later: the pause it asked for is the first one, with its deadline.
    let later = with("deadline", json!(START_MS + 600_000));
    let again = cell.post(OPERATIONS, API, later).await;
    assert_eq!(again.expect(200), &made);
    assert_eq!(made["deadline"], START_MS + 60_000);
}

#[tokio::test]
async fn a_fork_s_plan_numbers_its_children_and_says_who_may_take_each() {
    let cell = Cell::new().await;
    let on = [node_json(&cell.b)];
    let placed = |slot| child(slot, "pending", &on);
    for (what, children) in [
        ("a child nobody may take", vec![child(0, "pending", &[])]),
        ("a slot twice", vec![placed(0), placed(0)]),
        ("a gap", vec![placed(0), placed(1), placed(3)]),
    ] {
        let answer = cell.post(OPERATIONS, API, fork(1, children)).await;
        assert_eq!(answer.status.as_u16(), 400, "{what}: {:#}", answer.body);
        assert_eq!(answer.body["code"], "invalid_request", "{what}");
    }
    let refused_at_once = vec![placed(0), child(1, "rejected", &[])];
    for (n, children) in [(1, refused_at_once), (2, (0..100).map(placed).collect())] {
        let answer = cell.post(OPERATIONS, API, fork(n, children.clone())).await;
        answer.expect(201);
        let kept = cell.operation_now(op(n)).await["children"].clone();
        assert_eq!(kept.as_array().unwrap().len(), children.len());
        for (kept, sent) in kept.as_array().unwrap().iter().zip(&children) {
            for field in ["slot", "state", "nodes", "error"] {
                assert_eq!(kept[field], sent[field], "{field}");
            }
        }
    }
}

/// The node of a child that nobody heard of may still admit it, and nothing would count it.
#[tokio::test]
async fn a_fork_ends_with_an_unknown_child_only_once_its_cancel_is_owed() {
    let cell = Cell::new().await;
    let on = [node_json(&cell.a)];
    let children = vec![child(0, "pending", &on), child(1, "pending", &on)];
    cell.post(OPERATIONS, API, fork(1, children))
        .await
        .expect(201);
    let mut children = cell.operation_now(op(1)).await["children"].clone();
    children[0]["state"] = json!("ready");
    children[1]["state"] = json!("indeterminate");
    let ended = |children: &Value| json!({"status": "completed", "children": children});
    step(&cell, 1, ended(&children))
        .await
        .refused(409, "lifecycle_conflict");
    children[1]["error"] = json!({
        "code": "attempt_cancelled", "message": "its cancel is owed", "retryable": true,
        "request_id": op(77).to_string()
    });
    let answer = step(&cell, 1, ended(&children)).await;
    assert_eq!(answer.expect(200)["status"], "completed");
}

/// Its child runs, whatever became of the copy of its parent. A snapshot is that copy alone.
#[tokio::test]
async fn a_fork_whose_checkpoint_was_not_published_ends_by_its_children() {
    let cell = Cell::new().await;
    let on = [node_json(&cell.a)];
    let progress = |state: &str| json!({"state": state, "manifest_digest": null, "ready_revision": null, "error": null});
    for (n, children) in [(1, vec![child(0, "pending", &on)]), (2, Vec::new())] {
        let mut create = fork(n, children);
        create["requested_completion"] = json!("children_terminal_and_artifact_ready");
        cell.post(OPERATIONS, API, create).await.expect(201);
        let mut children = cell.operation_now(op(n)).await["children"].clone();
        for child in children.as_array_mut().unwrap() {
            child["state"] = json!("ready");
        }
        let ended = |state: &str| {
            json!({
                "status": "completed", "children": children, "artifact_progress": progress(state)
            })
        };
        // The coordinator says that it is ready, and it is not.
        for state in ["publishing", "ready"] {
            step(&cell, n, ended(state))
                .await
                .refused(409, "lifecycle_conflict");
        }
        let answer = step(&cell, n, ended("publication_failed")).await;
        if n == 1 {
            assert_eq!(answer.expect(200)["status"], "completed");
        } else {
            answer.refused(409, "lifecycle_conflict");
        }
    }
}

/// Its first node refused it, after the fork had recorded under which ID it was asked for there.
#[tokio::test]
async fn a_child_goes_on_to_its_next_node_under_another_id() {
    let cell = Cell::new().await;
    let on = [node_json(&cell.a), node_json(&cell.b)];
    cell.post(OPERATIONS, API, fork(1, vec![child(0, "pending", &on)]))
        .await
        .expect(201);
    let mut children = cell.operation_now(op(1)).await["children"].clone();
    children[0]["sandbox_id"] = json!(sandbox("tagaaaaa", 1));
    children[0]["node_operation_id"] = json!(op(1).to_string());
    step(&cell, 1, json!({"children": children}))
        .await
        .expect(200);
    children[0]["sandbox_id"] = json!(sandbox("tagbbbbb", 2));
    step(&cell, 1, json!({"children": children}))
        .await
        .refused(400, "invalid_request");
    children[0]["nodes"] = json!([on[1]]);
    let answer = step(&cell, 1, json!({"children": children})).await;
    assert_eq!(answer.expect(200)["children"], children);
}
