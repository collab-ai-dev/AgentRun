//! What a pause becomes, and the life of an archived pause's operation: it is written only for a
//! sandbox that a node runs, a repeat finds it, and a final refusal ends it.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::{OperationId, SandboxId};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use support::contract::{filled, operations, sample, sample_body};
use support::life::{Calls, Fault, Faulty, now_ms, refusing};
use support::restores::Next;
use support::*;

/// A third tenant, with this archive policy.
fn tenant_with(policy: &str) -> String {
    format!(
        "[[tenants]]\nname = \"initech\"\ntoken_file = \"/s/initech\"\nauth_epoch = 1\n{policy}\n"
    )
}
const TOKEN: &str = "initech-token-0123456789";
/// What a tenant gets that states nothing: each pause is archived at once.
const AT_ONCE: &str = "";
const LATER: &str = "archive_after_secs = 600";
const NEVER: &str = "archive_target = \"none\"";

async fn cell_of(policy: &str) -> (Cell, SandboxId) {
    let cell = Cell::with_secrets(store_router(), &tenant_with(policy), |secrets| {
        secrets.put("/s/initech", TOKEN);
    })
    .await;
    let body = json!({"source": {"kind": "boot", "template": "base"}});
    let made = cell
        .call(Method::POST, "/v1/sandboxes", Some(TOKEN), Some(body))
        .await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let id = made.body["sandbox_id"].as_str().unwrap().parse().unwrap();
    (cell, id)
}

async fn pause(cell: &Cell, id: &SandboxId, key: &str, body: Value) -> Reply {
    let path = format!("/v1/sandboxes/{id}:pause");
    let headers = [("idempotency-key", key)];
    cell.call_with(Method::POST, &path, Some(TOKEN), Some(body), &headers)
        .await
}

fn archived() -> Value {
    json!({"retention": "archived"})
}

#[tokio::test]
async fn the_tenant_s_policy_and_the_request_make_the_plan() {
    let accepted = StatusCode::ACCEPTED;
    for (policy, request, status, sent) in [
        (AT_ONCE, json!({}), accepted, ("archived", Value::Null)),
        (AT_ONCE, archived(), accepted, ("archived", Value::Null)),
        (LATER, archived(), accepted, ("archived", Value::Null)),
        (LATER, json!({}), StatusCode::OK, ("node_local", json!(600))),
        (
            LATER,
            json!({"archive_after_secs": 5}),
            StatusCode::OK,
            ("node_local", json!(5)),
        ),
        (
            AT_ONCE,
            json!({"archive_after_secs": 5}),
            StatusCode::OK,
            ("node_local", json!(5)),
        ),
        (
            AT_ONCE,
            json!({"retention": "node_local"}),
            StatusCode::OK,
            ("node_local", Value::Null),
        ),
        (
            LATER,
            json!({"retention": "node_local"}),
            StatusCode::OK,
            ("node_local", Value::Null),
        ),
        (
            NEVER,
            json!({}),
            StatusCode::OK,
            ("node_local", Value::Null),
        ),
    ] {
        let (cell, id) = cell_of(policy).await;
        let reply = pause(&cell, &id, "p-1", request.clone()).await;
        assert_eq!(reply.status, status, "{policy} {request}: {}", reply.body);
        let (verb, body) = cell.nodes[0].verbs.lock().last().cloned().unwrap();
        assert_eq!(verb, "pause");
        assert_eq!(body["retention"], sent.0, "{policy} {request}");
        assert_eq!(body["archive_after_secs"], sent.1, "{policy} {request}");
        // Said in either case: a node takes one that is not for the object storage.
        let target = if policy == NEVER {
            "none"
        } else {
            "object_storage"
        };
        assert_eq!(body["archive_target"], target, "{policy} {request}");
        let written = cell.pause_operations(&id, &["p-1"]).await.len();
        assert_eq!(written, usize::from(status == accepted));
    }
    let (cell, id) = cell_of(NEVER).await;
    for request in [archived(), json!({"archive_after_secs": 5})] {
        let refused = pause(&cell, &id, "p-1", request).await;
        assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
        assert_eq!(refused.body["code"], "lifecycle_conflict");
    }
    assert!(cell.nodes[0].verbs.lock().is_empty());
    assert!(cell.pause_operations(&id, &["p-1"]).await.is_empty());
    let (cell, id) = cell_of(LATER).await;
    let both = json!({"archive_after_secs": 5, "retention": "node_local"});
    let refused = pause(&cell, &id, "p-1", both).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    assert_eq!(refused.body["code"], "unsupported_combination");
    assert!(cell.nodes[0].verbs.lock().is_empty());
}

/// The policy is every sandbox's, so it asks nothing of a guest that no archive can hold; a request
/// that asks for the archive is refused.
#[tokio::test]
async fn a_guest_that_takes_no_archive_rests_on_its_node_whatever_the_policy() {
    for (system, archives) in [("android", false), ("windows", true), ("macos", false)] {
        let (cell, id) = cell_of(AT_ONCE).await;
        let node = &cell.nodes[0];
        let mut states = node.registration();
        states["capabilities"] = json!(["backend.simulated", format!("guest.{system}")]);
        let path = "/internal/v1/nodes/register";
        let token = Some(&*node.identity_token);
        let made = cell.call(Method::POST, path, token, Some(states)).await;
        assert_eq!(made.status, StatusCode::OK, "{}", made.body);
        cell.server.refresh_nodes().await.unwrap();
        if archives {
            let accepted = pause(&cell, &id, "p-1", json!({})).await;
            assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
            let (_, body) = node.verbs.lock().last().cloned().unwrap();
            assert_eq!(body["retention"], "archived", "{system}");
            continue;
        }

        let refused = pause(&cell, &id, "p-1", archived()).await;
        assert_eq!(
            refused.status,
            StatusCode::BAD_REQUEST,
            "{system}: {}",
            refused.body
        );
        assert_eq!(refused.body["code"], "unsupported_combination");
        let message = refused.body["message"].as_str().unwrap();
        assert!(
            message.contains("pause it with retention node_local"),
            "{message}"
        );
        assert!(node.verbs.lock().is_empty());

        let paused = pause(&cell, &id, "p-2", json!({})).await;
        assert_eq!(paused.status, StatusCode::OK, "{system}: {}", paused.body);
        let (verb, body) = node.verbs.lock().last().cloned().unwrap();
        assert_eq!(verb, "pause");
        assert_eq!(body["retention"], "node_local", "{system}");
        assert_eq!(body["archive_after_secs"], Value::Null, "{system}");
        let operations = cell.pause_operations(&id, &["p-1", "p-2"]).await;
        assert!(operations.is_empty(), "{system}");
    }
}

/// A node pauses an idle or an expired sandbox by itself, and asks nobody then.
#[tokio::test]
async fn a_create_carries_when_its_node_s_own_pauses_are_archived() {
    for (policy, target, delay) in [
        (AT_ONCE, "object_storage", json!(0)),
        (LATER, "object_storage", json!(600)),
        (NEVER, "none", Value::Null),
    ] {
        let (cell, _) = cell_of(policy).await;
        let request = cell.placer.requests.lock().last().unwrap().clone();
        let workload: Value = serde_json::from_slice(&request.workload).unwrap();
        assert_eq!(workload["archive_target"], target, "{policy}");
        assert_eq!(workload["archive_after_secs"], delay, "{policy}");
    }
}

/// Nothing else ends an operation whose node never archives.
#[tokio::test]
async fn an_archived_pause_has_an_hour_and_a_repeat_asks_the_node_again() {
    let (cell, id) = cell_of(AT_ONCE).await;
    let before = now_ms();
    for _ in 0..2 {
        let reply = pause(&cell, &id, "p-1", archived()).await;
        assert_eq!(reply.status, StatusCode::ACCEPTED, "{}", reply.body);
    }
    let operations = cell.pause_operations(&id, &["p-1"]).await;
    let operation = &operations[0];
    let deadline = operation["deadline"].as_i64().unwrap() - 3_600_000;
    assert!((before..=now_ms()).contains(&deadline), "{operation}");
    for none in ["coordinator_plan", "artifact_stage"] {
        assert_eq!(operation[none], Value::Null, "{none}");
    }
    let verbs = cell.nodes[0].verbs.lock().clone();
    assert_eq!(verbs.len(), 2);
    let sent = |at: usize| verbs[at].1["mutation"]["operation_id"].clone();
    assert_eq!(sent(0), sent(1));
    assert_eq!(sent(0), operation["operation_id"]);
}

#[tokio::test]
async fn an_archived_pause_of_nothing_writes_nothing() {
    let (cell, id) = cell_of(AT_ONCE).await;
    let absent = SandboxId::from_uuid(
        id.tenant(),
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(9)),
        id.tag(),
    );
    let reply = pause(&cell, &absent, "p-1", archived()).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.body);
    assert!(cell.pause_operations(&absent, &["p-1"]).await.is_empty());

    // Another tenant's sandbox is none of the caller's, and costs the store nothing.
    let calls = Calls::default();
    calls.watch(&cell, STORE, cell.store.clone(), |_| None);
    let others = cell.create().await;
    calls.take();
    let reply = pause(&cell, &others, "p-1", archived()).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.body);
    assert_eq!(calls.take(), [""; 0]);

    // One that a pause has archived already.
    pause(&cell, &id, "p-1", archived()).await;
    let first = OperationId::mutation(id.tenant(), &id.to_string(), "p-1");
    cell.archive(&cell.nodes[0], &id, Some(first)).await;
    let reply = pause(&cell, &id, "p-2", archived()).await;
    assert_eq!(reply.status, StatusCode::CONFLICT, "{}", reply.body);
    assert_eq!(reply.body["code"], "explicit_resume_required");
    assert!(cell.pause_operations(&id, &["p-2"]).await.is_empty());
}

#[tokio::test]
async fn a_repeat_after_the_commit_is_answered_the_operation() {
    let (cell, id) = cell_of(AT_ONCE).await;
    pause(&cell, &id, "p-1", archived()).await;
    let operation = OperationId::mutation(id.tenant(), &id.to_string(), "p-1");
    cell.archive(&cell.nodes[0], &id, Some(operation)).await;
    let again = pause(&cell, &id, "p-1", archived()).await;
    assert_eq!(again.status, StatusCode::ACCEPTED, "{}", again.body);
    assert_eq!(again.body["operation_id"], operation.uuid().to_string());
    assert_eq!(again.body["state"], "succeeded");
    assert_eq!(again.header("idempotency-replayed"), Some("true"));
    let other = json!({"retention": "archived", "kind": "filesystem_only"});
    let other = pause(&cell, &id, "p-1", other).await;
    assert_eq!(other.body["code"], "idempotency_conflict", "{}", other.body);
}

#[tokio::test]
async fn a_final_refusal_ends_the_operation_and_no_other_does() {
    for (status, code, retryable) in [
        (StatusCode::CONFLICT, "lifecycle_conflict", false),
        (StatusCode::BAD_REQUEST, "unsupported_combination", false),
        (StatusCode::CONFLICT, "lifecycle_conflict", true),
        (StatusCode::SERVICE_UNAVAILABLE, "owner_unavailable", true),
    ] {
        let (cell, id) = cell_of(AT_ONCE).await;
        let calls = Calls::default();
        let origin = cell.nodes[0].origin.clone();
        calls.watch(&cell, &origin, cell.nodes[0].router(), move |call| {
            call.ends_with("pause")
                .then(|| refusing(status, code, retryable))
        });
        let refused = pause(&cell, &id, "p-1", archived()).await;
        assert_eq!(refused.status, status, "{}", refused.body);
        assert_eq!(refused.body["code"], code);
        let operations = cell.pause_operations(&id, &["p-1"]).await;
        if retryable {
            assert_eq!(operations[0]["status"], "accepted", "{code}");
            // The repeat sends the pause again, under the same operation.
            calls.watch(&cell, &origin, cell.nodes[0].router(), |_| None);
            let again = pause(&cell, &id, "p-1", archived()).await;
            assert_eq!(again.status, StatusCode::ACCEPTED, "{}", again.body);
        } else {
            assert_eq!(operations[0]["status"], "failed", "{code}");
            assert_eq!(operations[0]["error"]["code"], code);
            // Its reader is the tenant: the node's own words are for the log.
            let message = operations[0]["error"]["message"].as_str().unwrap();
            assert!(!message.is_empty() && !message.contains("the node refuses"));
        }
        assert!(operations[0]["deadline"].as_i64().unwrap() > 0);
    }
}

/// The states an archived pause may leave behind, whatever call went wrong: no operation, one
/// that a repeat finishes, or one that its node commits.
#[tokio::test]
async fn whatever_call_goes_wrong_a_repeat_finishes_the_one_operation() {
    let steps = {
        let (cell, id) = cell_of(AT_ONCE).await;
        let faulty = Faulty::new(&cell);
        let mut cell = cell;
        cell.router = cell.replica(&faulty, &tenant_with(AT_ONCE)).await.router();
        faulty.take();
        let reply = pause(&cell, &id, "p-1", archived()).await;
        assert_eq!(reply.status, StatusCode::ACCEPTED, "{}", reply.body);
        faulty.take()
    };
    assert_eq!(
        steps,
        [
            "store GET operations",
            "nodea GET sandboxes",
            "store POST operations",
            "nodea POST pause",
        ]
    );
    for at in 0..steps.len() {
        for fault in [Fault::AnswerLost, Fault::Stopped] {
            let (mut cell, id) = cell_of(AT_ONCE).await;
            let next = cell.router.clone();
            let faulty = Faulty::new(&cell);
            cell.router = cell.replica(&faulty, &tenant_with(AT_ONCE)).await.router();
            faulty.arm(at, fault);
            let first = faulty.drive(pause(&cell, &id, "p-1", archived())).await;
            assert_eq!(first.is_none(), fault == Fault::Stopped);
            if let Some(first) = first {
                assert!(first.status.is_server_error(), "{at}: {}", first.body);
                assert_eq!(first.body["retryable"], true, "{at}: {}", first.body);
            }
            let left = cell.pause_operations(&id, &["p-1"]).await;
            assert_eq!(left.len(), usize::from(at >= 2), "{at} {fault:?}");
            for operation in &left {
                assert_eq!(operation["status"], "accepted", "{at} {fault:?}");
            }
            // Another replica takes the repeat.
            cell.router = next;
            let again = pause(&cell, &id, "p-1", archived()).await;
            assert_eq!(again.status, StatusCode::ACCEPTED, "{at}: {}", again.body);
            let row = cell.nodes[0].records.lock()[&id.to_string()].clone();
            assert_eq!(row.pause_kind.unwrap().to_string(), "memory");
            let operation = OperationId::mutation(id.tenant(), &id.to_string(), "p-1");
            let anchor = cell.archive(&cell.nodes[0], &id, Some(operation)).await;
            assert_eq!(anchor["state"], "archived");
            let ended = cell.pause_operations(&id, &["p-1"]).await;
            assert_eq!(ended[0]["status"], "completed", "{at} {fault:?}");
        }
    }
}

#[tokio::test]
async fn the_node_s_own_archive_does_not_leave_a_pause_open() {
    let (cell, id) = cell_of(AT_ONCE).await;
    let calls = Calls::default();
    let origin = cell.nodes[0].origin.clone();
    // The node commits an archive of its own, and says so in place of taking the pause.
    calls.watch(&cell, &origin, cell.nodes[0].router(), |call| {
        call.ends_with("pause")
            .then(|| refusing(StatusCode::SERVICE_UNAVAILABLE, "archive_settling", true))
    });
    let refused = pause(&cell, &id, "p-1", archived()).await;
    assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE);
    calls.watch(&cell, &origin, cell.nodes[0].router(), |_| None);
    cell.archive(&cell.nodes[0], &id, None).await;
    let again = pause(&cell, &id, "p-1", archived()).await;
    assert_eq!(
        again.body["code"], "explicit_resume_required",
        "{}",
        again.body
    );
    let operations = cell.pause_operations(&id, &["p-1"]).await;
    assert_eq!(operations[0]["status"], "failed");
}

#[tokio::test]
async fn a_node_that_does_not_hold_the_sandbox_cannot_fail_its_pause() {
    let (cell, id) = cell_of(LATER).await;
    let started = pause(&cell, &id, "k1", archived()).await;
    assert_eq!(started.status, StatusCode::ACCEPTED, "{}", started.body);
    let operation = started.body["operation_id"].as_str().unwrap();
    let status = async || {
        let operations = cell.pause_operations(&id, &["k1"]).await;
        operations[0]["status"].clone()
    };
    let fail = async |node: &FakeNode| {
        let body = json!({
            "operation_id": operation, "sandbox_id": id.to_string(),
            "failure": "publication_failed", "outcome": null, "message": "m",
        });
        let path = "/internal/v1/archives:fail";
        cell.call(Method::POST, path, Some(&node.identity_token), Some(body))
            .await
    };
    let holds = |node: &&Arc<FakeNode>| id.to_string().contains(&node.tag);
    let owner = cell.nodes.iter().find(holds).unwrap();
    let stranger = cell.nodes.iter().find(|node| !holds(node)).unwrap();
    assert_eq!(status().await, "accepted");
    let refused = fail(stranger).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
    assert_eq!(status().await, "accepted");
    let taken = fail(owner).await;
    assert_eq!(taken.status, StatusCode::NO_CONTENT, "{}", taken.body);
    assert_eq!(status().await, "failed");
}

/// The sandbox was born there, and went away.
#[tokio::test]
async fn a_node_that_the_sandbox_left_cannot_fail_its_pause() {
    for runs_elsewhere in [false, true] {
        let (cell, id) = cell_of(LATER).await;
        let started = pause(&cell, &id, "k1", archived()).await;
        assert_eq!(started.status, StatusCode::ACCEPTED, "{}", started.body);
        let [home, away] = [&cell.nodes[0], &cell.nodes[1]];
        cell.archive(home, &id, None).await;
        if runs_elsewhere {
            let anchor = cell.assign(&id, away, OperationId::new_create()).await;
            away.restored(&id, &anchor);
            cell.confirm(&id).await;
        }
        let body = json!({
            "operation_id": started.body["operation_id"], "sandbox_id": id.to_string(),
            "failure": "publication_failed", "outcome": null, "message": "m",
        });
        let (path, token) = ("/internal/v1/archives:fail", Some(&*home.identity_token));
        let refused = cell.call(Method::POST, path, token, Some(body)).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
        let operations = cell.pause_operations(&id, &["k1"]).await;
        assert_eq!(operations[0]["status"], "accepted", "{runs_elsewhere}");
    }
}

/// Who calls is known by its token, and what it holds by the store: a replica that started from
/// its files, and has read no node since, can take a report as well as any other.
#[tokio::test]
async fn a_replica_that_has_read_no_node_yet_takes_a_node_s_report() {
    let (cell, id) = cell_of(LATER).await;
    let started = pause(&cell, &id, "k1", archived()).await;
    cell.server.keep_boot_snapshot().await.unwrap();
    cell.transport.remove(STORE);
    let way = Faulty::new(&cell);
    let replica = cell.replica(&way, &tenant_with(LATER)).await.router();
    let report = |node: &FakeNode| {
        let body = json!({
            "operation_id": started.body["operation_id"], "sandbox_id": id.to_string(),
            "failure": "publication_failed", "outcome": null, "message": "m",
        });
        let (replica, token) = (replica.clone(), node.identity_token.clone());
        async move {
            let path = "/internal/v1/archives:fail";
            call_at(&replica, Method::POST, path, Some(&token), Some(body), &[]).await
        }
    };
    // Nobody can say who holds the sandbox: the node is to report again.
    let away = report(&cell.nodes[0]).await;
    assert_eq!(away.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(away.body["retryable"], true, "{}", away.body);

    cell.transport.serve(STORE, cell.store.clone());
    let refused = report(&cell.nodes[1]).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
    let taken = report(&cell.nodes[0]).await;
    assert_eq!(taken.status, StatusCode::NO_CONTENT, "{}", taken.body);
    let operations = cell.pause_operations(&id, &["k1"]).await;
    assert_eq!(operations[0]["status"], "failed");
    // A node that did not hear the answer reports it once more.
    let again = report(&cell.nodes[0]).await;
    assert_eq!(again.status, StatusCode::NO_CONTENT, "{}", again.body);
    assert_eq!(cell.pause_operations(&id, &["k1"]).await, operations);
}

/// A report names the pause that it ends: one of another sandbox, a fork, or an operation that
/// nobody knows stays as it is.
#[tokio::test]
async fn a_node_ends_no_operation_but_the_pause_of_the_sandbox_it_names() {
    let (cell, id) = cell_of(LATER).await;
    let started = pause(&cell, &id, "k1", archived()).await;
    assert_eq!(started.status, StatusCode::ACCEPTED, "{}", started.body);
    let paused = started.body["operation_id"].clone();
    let holds = |node: &&Arc<FakeNode>| id.to_string().contains(&node.tag);
    let owner = cell.nodes.iter().find(holds).unwrap();
    let other = owner.attempt(id.tenant(), OperationId::new_create());
    let runs = cell.create().await;
    let path = format!("/v1/sandboxes/{runs}:fork");
    let headers = [("idempotency-key", "f1")];
    let body = Some(json!({"count": 1}));
    let forked = cell
        .call_with(Method::POST, &path, Some(TENANT_TOKEN), body, &headers)
        .await;
    assert_eq!(forked.status, StatusCode::ACCEPTED, "{}", forked.body);
    for (operation, sandbox) in [
        (json!(agentrun_identity::Uuid::now_v7()), id),
        (paused, other),
        (forked.body["operation_id"].clone(), runs),
    ] {
        let read = format!("/internal/v1/operations/{}", operation.as_str().unwrap());
        let stands = async || {
            let (status, view) = cell.store_call(Method::GET, &read, Value::Null).await;
            (status, view["status"].clone(), view["error"].clone())
        };
        let before = stands().await;
        let body = json!({
            "operation_id": operation, "sandbox_id": sandbox.to_string(),
            "failure": "publication_failed", "outcome": null, "message": "m",
        });
        let path = "/internal/v1/archives:fail";
        let refused = cell
            .call(Method::POST, path, Some(&owner.identity_token), Some(body))
            .await;
        assert_eq!(refused.status, StatusCode::NOT_FOUND, "{}", refused.body);
        assert_eq!(stands().await, before);
    }
}

/// A new application has its own readiness to wait for, up to half an hour; anything else that a
/// node does to a VM is over in 180 s or lost.
#[tokio::test(start_paused = true)]
async fn a_resume_that_restarts_the_application_waits_for_it() {
    let took = Duration::from_secs(190);
    let restart = json!({"restart_application": true});
    let resume = async |cell: &Cell, id: &SandboxId, k: &'static str, body: &Value| {
        let path = format!("/v1/sandboxes/{id}:resume");
        let began = tokio::time::Instant::now();
        let reply = cell
            .call_with(
                Method::POST,
                &path,
                Some(TOKEN),
                Some(body.clone()),
                &key(k),
            )
            .await;
        (reply, began.elapsed())
    };
    // On its own node.
    let (cell, id) = cell_of(NEVER).await;
    let node = &cell.nodes[0];
    let slow = axum::middleware::from_fn(
        move |request: axum::extract::Request, next: axum::middleware::Next| async move {
            if request.uri().path().ends_with(":resume") {
                tokio::time::sleep(took).await;
            }
            next.run(request).await
        },
    );
    cell.transport
        .serve(node.origin.clone(), node.router().layer(slow));
    pause(&cell, &id, "p-1", json!({})).await;
    let (reply, waited) = resume(&cell, &id, "r-1", &restart).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert!(waited >= took, "{waited:?}");
    pause(&cell, &id, "p-2", json!({})).await;
    let (reply, waited) = resume(&cell, &id, "r-2", &json!({})).await;
    assert!(!reply.status.is_success(), "{}", reply.body);
    assert_eq!(waited, Duration::from_secs(180));

    // From its archive.
    let (cell, id) = cell_of(AT_ONCE).await;
    cell.archive(&cell.nodes[0], &id, None).await;
    for node in &cell.nodes {
        node.restores.next.lock().push_back(Next::Slow(took));
    }
    let (reply, waited) = resume(&cell, &id, "r-1", &restart).await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
    assert!(waited >= took, "{waited:?}");
}

/// Whatever is asked of an archived sandbox but its record, its end and its start: the same code
/// says that a resume comes first.
#[tokio::test]
async fn every_verb_of_an_archived_sandbox_answers_that_it_has_to_be_resumed() {
    let (cell, id) = cell_of(AT_ONCE).await;
    pause(&cell, &id, "p-1", archived()).await;
    let first = OperationId::mutation(id.tenant(), &id.to_string(), "p-1");
    cell.archive(&cell.nodes[0], &id, Some(first)).await;
    // The node finds a verb's sandbox among those it runs.
    cell.nodes[0].records.lock().remove(&id.to_string());
    let tenant = id.tenant().to_string();
    let sample = sample("SandboxId", &tenant);
    let mut told = 0;
    for operation in operations("public") {
        if !operation.path.starts_with("/v1/sandboxes/{id}") {
            continue;
        }
        let expected = match &*operation.id {
            // The samples of a run are what its node keeps, whatever became of it.
            "getSandbox" | "deleteSandbox" | "resumeSandbox" | "getSandboxDiagnostics" => continue,
            // A version outlives its sandbox: the node that took it is asked, and then the record.
            "amendDiskVersion" | "deleteDiskVersion" => continue,
            // A ticket is signed with no word of the owner.
            "issueConnectTicket" | "issueIngressTicket" | "issuePortTicket" => {
                (StatusCode::OK, Value::Null)
            }
            // The snapshot and the toolkit that the sample body names are looked for first.
            "rollbackSandbox" | "createSandboxExport" => {
                (StatusCode::NOT_FOUND, json!("not_found"))
            }
            _ => (StatusCode::CONFLICT, json!("explicit_resume_required")),
        };
        told += usize::from(expected.0 == StatusCode::CONFLICT);
        let path = filled(&operation, &tenant, None).replace(&sample, &id.to_string());
        let body = sample_body(&operation.id, &tenant);
        let reply = cell
            .call_with(
                operation.method.clone(),
                &path,
                Some(TOKEN),
                body,
                &key("v-1"),
            )
            .await;
        let answered = (reply.status, reply.body["code"].clone());
        assert_eq!(answered, expected, "{}: {}", operation.id, reply.body);
    }
    assert!(told > 12, "{told}");
}

/// A pause writes the sandbox's memory out: one that is paused all the time costs its node and
/// the tenant's other sandboxes nothing but the refusal.
#[tokio::test]
async fn a_sandbox_paused_too_often_goes_on_and_another_may_be_paused() {
    let limits = "[tenants.rate_limits]\npause_per_sandbox = { limit = 1, period_secs = 60 }";
    let (cell, id) = cell_of(&format!("{NEVER}\n{limits}")).await;
    let first = pause(&cell, &id, "p-1", json!({})).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    let path = format!("/v1/sandboxes/{id}:resume");
    let resumed = cell
        .call_with(
            Method::POST,
            &path,
            Some(TOKEN),
            Some(json!({})),
            &[("idempotency-key", "r-1")],
        )
        .await;
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);

    let second = pause(&cell, &id, "p-2", json!({})).await;
    assert_eq!(second.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(second.body["code"], "rate_limited", "{}", second.body);
    assert_eq!(second.header("retry-after"), Some("60"));
    assert_eq!(second.header("ratelimit-remaining"), Some("0"));
    let state = || cell.nodes[0].record(&id).state;
    assert_eq!(
        state(),
        agentrun_internal_api::models::NodeSandboxLifecycle::Running
    );
    let body = json!({"source": {"kind": "boot", "template": "base"}});
    let other = cell
        .call(Method::POST, "/v1/sandboxes", Some(TOKEN), Some(body))
        .await;
    let other = other.body["sandbox_id"].as_str().unwrap().parse().unwrap();
    let paused = pause(&cell, &other, "p-1", json!({})).await;
    assert_eq!(paused.status, StatusCode::OK, "{}", paused.body);
}
