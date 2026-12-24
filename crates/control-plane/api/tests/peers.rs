//! Peers that go wrong: a node or a store that hangs, loses its answer, cuts it short or lets a
//! proxy speak for it. The caller reads a retryable refusal by the contract, nothing the peer
//! said, and a repeat of the request finds what was done.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use agentrun_cp_api::nodes::{FAST, RESIZE_BUDGET, VM_WORK, pause_deadline};
use agentrun_identity::SandboxId;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use support::acts::{Act, Acts, MARKER};
use support::*;

/// A way to go wrong that leaves the caller without an answer to his request.
fn acts() -> [Act; 8] {
    [
        Act::Page(StatusCode::BAD_GATEWAY),
        Act::Page(StatusCode::NOT_FOUND),
        Act::Page(StatusCode::OK),
        Act::Drop,
        Act::EffectThenDrop,
        Act::EffectThenCut,
        Act::EffectThenFlood,
        Act::Hang,
    ]
}

/// A verb of a sandbox, the call at its owner that carries it out, and what it leaves there.
struct Verb {
    method: Method,
    tail: &'static str,
    body: Value,
    call: &'static str,
    left: fn(&FakeNode, &SandboxId) -> bool,
    /// How long a node has for it.
    within: Duration,
}

fn state(node: &FakeNode, id: &SandboxId) -> String {
    let records = node.records.lock();
    let state = serde_json::to_value(records[&id.to_string()].state).unwrap();
    state.as_str().unwrap().to_owned()
}

fn verbs() -> [Verb; 6] {
    let verb = |method, tail, body, call, within, left| Verb {
        method,
        tail,
        body,
        call,
        left,
        within,
    };
    [
        verb(
            Method::POST,
            ":touch",
            Value::Null,
            "nodea POST touch",
            VM_WORK,
            |node, id| node.records.lock()[&id.to_string()].expires_at == 1_003,
        ),
        verb(
            Method::PATCH,
            "",
            json!({"labels": {"a": "b"}}),
            "nodea PATCH sandboxes",
            FAST,
            |node, id| node.records.lock()[&id.to_string()].labels.len() == 1,
        ),
        verb(
            Method::POST,
            ":resize",
            json!({"vcpus": 1}),
            "nodea POST resize",
            RESIZE_BUDGET + FAST,
            |node, id| node.records.lock()[&id.to_string()].resources.vcpus == 1,
        ),
        verb(
            Method::POST,
            ":pause",
            json!({"retention": "node_local"}),
            "nodea POST pause",
            pause_deadline(None),
            |node, id| state(node, id) == "paused_local_ready",
        ),
        verb(
            Method::POST,
            ":resume",
            json!({}),
            "nodea POST resume",
            VM_WORK,
            |node, id| state(node, id) == "running",
        ),
        verb(
            Method::DELETE,
            "",
            Value::Null,
            "nodea POST kill",
            VM_WORK,
            |node, id| state(node, id) == "terminal_local",
        ),
    ]
}

/// A caller reads a refusal to come back after, and none of the peer's words.
fn assert_come_back(reply: &Reply, what: &str) {
    assert_eq!(
        reply.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{what}: {}",
        reply.body
    );
    assert_eq!(reply.body["retryable"], true, "{what}: {}", reply.body);
    assert!(
        !reply.body.to_string().contains(MARKER),
        "{what}: {}",
        reply.body
    );
}

#[tokio::test(start_paused = true)]
async fn a_verb_whose_node_goes_wrong_is_repeated_with_its_key_and_done_once() {
    for act in acts() {
        let cell = Cell::new().await;
        cell.placer.push(Script::Ready { on: 0 });
        let id = cell.create().await;
        let peers = Acts::over(&cell);
        // One sandbox goes through every verb.
        for verb in verbs() {
            let what = format!("{} {act:?}", verb.call);
            let path = format!("/v1/sandboxes/{id}{}", verb.tail);
            let key = verb.call.replace(' ', "-");
            let headers = [("idempotency-key", key.as_str())];
            let ask = || {
                let body = (!verb.body.is_null()).then(|| verb.body.clone());
                cell.call_with(
                    verb.method.clone(),
                    &path,
                    Some(TENANT_TOKEN),
                    body,
                    &headers,
                )
            };
            peers.next(verb.call, act.clone());
            let asked = tokio::time::Instant::now();
            let refused = ask().await;
            assert!(peers.played(), "{what}");
            assert_come_back(&refused, &what);
            // The verb's own time, and what the search for another owner takes after it.
            let bound = verb.within + Duration::from_secs(10);
            assert!(asked.elapsed() < bound, "{what}: {:?}", asked.elapsed());
            let done = ask().await;
            assert_eq!(done.status, StatusCode::OK, "{what}: {}", done.body);
            assert!((verb.left)(&cell.nodes[0], &id), "{what}: {}", done.body);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_node_s_own_refusal_to_wait_is_the_caller_s() {
    let cell = Cell::new().await;
    cell.placer.push(Script::Ready { on: 0 });
    let id = cell.create().await;
    let peers = Acts::over(&cell);
    for verb in verbs() {
        let refuse = Act::Refuse(StatusCode::SERVICE_UNAVAILABLE, "owner_unavailable", true);
        peers.next(verb.call, refuse);
        let path = format!("/v1/sandboxes/{id}{}", verb.tail);
        let body = (!verb.body.is_null()).then(|| verb.body.clone());
        let key = verb.call.replace(' ', "-");
        let headers = [("idempotency-key", key.as_str())];
        let reply = cell
            .call_with(
                verb.method.clone(),
                &path,
                Some(TENANT_TOKEN),
                body,
                &headers,
            )
            .await;
        assert_come_back(&reply, verb.call);
        // The refused resume needs a paused sandbox to be one.
        if verb.tail == ":pause" {
            let again = cell
                .call_with(
                    Method::POST,
                    &path,
                    Some(TENANT_TOKEN),
                    Some(verb.body.clone()),
                    &headers,
                )
                .await;
            assert_eq!(again.status, StatusCode::OK, "{}", again.body);
        }
    }
}

/// Only a peer that speaks the contract can say that something is absent.
#[tokio::test(start_paused = true)]
async fn a_page_that_says_not_found_is_no_absence() {
    let cell = Cell::new().await;
    cell.placer.push(Script::Ready { on: 0 });
    let id = cell.create().await;
    let peers = Acts::over(&cell);
    let tenant = cell.tenant().to_string();
    let snapshot = contract::sample("ArtifactId", &tenant);
    let operation = contract::sample("OperationId", &tenant);
    for (path, call) in [
        (format!("/v1/sandboxes/{id}"), "nodea GET sandboxes"),
        (format!("/v1/snapshots/{snapshot}"), "store GET artifacts"),
        (
            format!("/v1/operations/{operation}"),
            "store GET operations",
        ),
    ] {
        for act in acts() {
            peers.next(call, act.clone());
            let reply = cell
                .call(Method::GET, &path, Some(TENANT_TOKEN), None)
                .await;
            let what = format!("{path} {act:?}: {:?}", peers.take());
            assert!(peers.played(), "{what}");
            // A read may ask again; what it says of an answer it had is never an absence.
            if reply.status != StatusCode::OK {
                assert_come_back(&reply, &what);
            }
        }
    }
}

/// The list says that it is not whole when a node does not answer in its time.
#[tokio::test(start_paused = true)]
async fn a_list_waits_for_a_node_as_long_as_it_says_and_no_longer() {
    let cell = Cell::new().await;
    for on in [0, 1] {
        cell.placer.push(Script::Ready { on });
        cell.create().await;
    }
    let peers = Acts::over(&cell);
    for act in [Act::Hang, Act::Drop, Act::Page(StatusCode::OK)] {
        peers.next("nodea POST query", act.clone());
        let asked = tokio::time::Instant::now();
        let reply = cell
            .call(Method::GET, "/v1/sandboxes", Some(TENANT_TOKEN), None)
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
        assert_eq!(reply.body["unreached_nodes"], 1, "{act:?}: {}", reply.body);
        let listed = reply.body["sandboxes"].as_array().unwrap();
        assert_eq!(listed.len(), 1, "{act:?}: {}", reply.body);
        assert!(
            asked.elapsed() < Duration::from_secs(5),
            "{act:?}: {:?}",
            asked.elapsed()
        );
        assert!(!reply.body.to_string().contains(MARKER), "{}", reply.body);
    }
}

/// Of two kills the one that ended the sandbox is told so, whichever was sent first; the other reads
/// that it ended.
#[tokio::test]
async fn a_kill_that_overtakes_another_ends_the_sandbox_and_the_other_reads_that_it_ended() {
    let cell = Cell::new().await;
    cell.placer.push(Script::Ready { on: 0 });
    let id = cell.create().await;
    let peers = Acts::over(&cell);
    let gate = Arc::new(tokio::sync::Notify::new());
    peers.next("nodea POST kill", Act::Hold(Arc::clone(&gate)));
    let path = format!("/v1/sandboxes/{id}");
    let kill = |key: &'static str| {
        let (cell, path) = (&cell, &path);
        async move {
            let headers = [("idempotency-key", key)];
            cell.call_with(Method::DELETE, path, Some(TENANT_TOKEN), None, &headers)
                .await
        }
    };
    let (first, second) = tokio::join!(kill("k-1"), async {
        while peers.take().is_empty() {
            tokio::task::yield_now().await;
        }
        let second = kill("k-2").await;
        gate.notify_one();
        second
    });
    assert_eq!(second.status, StatusCode::OK, "{}", second.body);
    assert_eq!(first.status, StatusCode::GONE, "{}", first.body);
    assert_eq!(state(&cell.nodes[0], &id), "terminal_local");
}

/// What a running sandbox is asked for is between its caller, the replica and its node.
#[tokio::test]
async fn no_request_about_a_running_sandbox_calls_the_store() {
    let cell = Cell::new().await;
    let peers = Acts::over(&cell);
    cell.placer.push(Script::Ready { on: 0 });
    let id = cell.create().await;
    let of = |tail: &str| format!("/v1/sandboxes/{id}{tail}");
    for (method, path, body) in [
        (Method::GET, of(""), None),
        (Method::POST, of("/connect"), None),
        (Method::POST, of("/ingress"), Some(json!({"port": 80}))),
        (Method::POST, of(":touch"), None),
        (Method::PATCH, of(""), Some(json!({"labels": {"a": "b"}}))),
        (Method::POST, of(":resize"), Some(json!({"vcpus": 1}))),
        (
            Method::POST,
            of(":pause"),
            Some(json!({"retention": "node_local"})),
        ),
        (Method::POST, of(":resume"), Some(json!({}))),
        (Method::DELETE, of(""), None),
    ] {
        let what = format!("{method} {path}");
        let key = what.replace(' ', "-");
        let headers = [("idempotency-key", key.as_str())];
        let reply = cell
            .call_with(method, &path, Some(TENANT_TOKEN), body, &headers)
            .await;
        assert!(reply.status.is_success(), "{what}: {}", reply.body);
    }
    let mut calls = peers.take();
    // What the replica reads for itself, whoever asks it something.
    calls.retain(|call| {
        call.starts_with("store")
            && !["nodes", "tenants", "tools"]
                .iter()
                .any(|own| call.contains(own))
    });
    assert_eq!(calls, Vec::<String>::new());
}

/// Two sandboxes of a node, perhaps of two tenants: its answer about one is never read as the
/// other's, while it runs and after it ended.
#[tokio::test]
async fn a_document_of_another_sandbox_is_no_answer() {
    let cell = Cell::new().await;
    let (one, other) = (cell.create().await, cell.create().await);
    let peers = Acts::over(&cell);
    let read = async |id: &SandboxId| {
        let path = format!("/v1/sandboxes/{id}/diagnostics");
        cell.call(Method::GET, &path, Some(TENANT_TOKEN), None)
            .await
    };
    let of_other = read(&other).await;
    assert_eq!(of_other.status, StatusCode::OK, "{}", of_other.body);
    let call = "nodea GET diagnostics";
    assert!(peers.take().iter().any(|made| made == call));
    for ended in [false, true] {
        if ended {
            let path = format!("/v1/sandboxes/{one}");
            let headers = [("idempotency-key", "k")];
            let killed = cell
                .call_with(Method::DELETE, &path, Some(TENANT_TOKEN), None, &headers)
                .await;
            assert_eq!(killed.status, StatusCode::OK, "{}", killed.body);
        }
        peers.next(call, Act::Say(of_other.body.clone()));
        let reply = read(&one).await;
        assert_come_back(&reply, call);
        assert!(
            !reply.body.to_string().contains(&other.to_string()),
            "{}",
            reply.body
        );
        let right = read(&one).await;
        assert_eq!(right.status, StatusCode::OK, "{}", right.body);
        assert_eq!(right.body["sandbox_id"], one.to_string());
    }
    assert!(peers.played());
}
