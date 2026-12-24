//! How many calls a request on a sandbox makes, and to whom: the node a hint names gets the verb
//! at once, and only its own word that it does not hold the run sends the verb anywhere else.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_identity::SandboxId;
use axum::http::{Method, StatusCode};
use axum::response::{Html, IntoResponse};
use serde_json::{Value, json};
use support::acts::{Act, Acts};
use support::life::{Calls, restore_spec};
use support::*;

/// A cell whose calls are noted, with a sandbox on `nodes[on]` that this replica's view names.
async fn cell_with_a_sandbox(on: usize) -> (Cell, Calls, SandboxId) {
    let cell = Cell::new().await;
    cell.placer.push(Script::Ready { on });
    let id = cell.create().await;
    let calls = Calls::default();
    for node in &cell.nodes {
        calls.watch(&cell, &node.origin, node.router(), |_| None);
    }
    calls.watch(&cell, STORE, cell.store.clone(), |_| None);
    (cell, calls, id)
}

async fn verb(cell: &Cell, id: &SandboxId, method: Method, what: &str, body: Value) -> Reply {
    let path = format!("/v1/sandboxes/{id}{what}");
    let key = format!("{method}{what}{body}");
    let headers = [("idempotency-key", key.as_str())];
    let body = (!body.is_null()).then_some(body);
    cell.call_with(method, &path, Some(TENANT_TOKEN), body, &headers)
        .await
}

/// An anchor that names `node` as the owner of the run at tenancy 1.
fn anchored(node: &FakeNode, id: &SandboxId) -> Value {
    json!({
        "state": "active", "sandbox_id": id, "tenant_id": id.tenant(), "tenancy": "1",
        "owner": {"node_id": node.node_id, "instance_uid": node.instance},
        "restore_spec": restore_spec(&node.record(id)), "pending": null, "expires_at": 0, "updated_at": 5,
    })
}

#[tokio::test]
async fn a_verb_with_a_good_hint_is_one_call() {
    let (cell, calls, id) = cell_with_a_sandbox(0).await;
    for (method, what, body, sent) in [
        (Method::GET, "", Value::Null, vec!["nodea GET sandboxes"]),
        (
            Method::POST,
            ":touch",
            Value::Null,
            vec!["nodea POST touch"],
        ),
        (
            Method::PATCH,
            "",
            json!({"labels": {"a": "b"}}),
            vec!["nodea PATCH sandboxes"],
        ),
        (
            Method::PATCH,
            "",
            json!({"lifecycle": {"ttl_secs": 60}}),
            vec!["nodea PATCH sandboxes"],
        ),
        // These bodies are built from the owner's record.
        (
            Method::POST,
            ":resize",
            json!({"vcpus": 1}),
            vec!["nodea GET sandboxes", "nodea POST resize"],
        ),
        (
            Method::POST,
            ":pause",
            json!({"retention": "node_local"}),
            vec!["nodea POST pause"],
        ),
        (
            Method::POST,
            ":resume",
            json!({}),
            vec!["nodea POST resume"],
        ),
        // The rates of new vCPUs follow from the record.
        (
            Method::POST,
            ":resume",
            json!({"vcpus": 1}),
            vec!["nodea GET sandboxes", "nodea POST resume"],
        ),
        (Method::DELETE, "", Value::Null, vec!["nodea POST kill"]),
    ] {
        let path = format!("/v1/sandboxes/{id}{what}");
        let key = format!("{method}{what}{body}");
        let body = (!body.is_null()).then_some(body);
        let headers = [("idempotency-key", key.as_str())];
        let reply = cell
            .call_with(method, &path, Some(TENANT_TOKEN), body, &headers)
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{key}: {}", reply.body);
        assert_eq!(calls.take(), sent, "{key}");
    }
}

/// No look at a node is bounded more tightly than what follows it.
#[tokio::test]
async fn a_node_that_is_far_away_serves_every_verb() {
    let (cell, calls, id) = cell_with_a_sandbox(0).await;
    let far = axum::middleware::from_fn(
        |request: axum::extract::Request, next: axum::middleware::Next| async move {
            tokio::time::sleep(Duration::from_millis(250)).await;
            next.run(request).await
        },
    );
    let node = &cell.nodes[0];
    calls.watch(&cell, &node.origin, node.router().layer(far), |_| None);
    for (method, what, body) in [
        (Method::GET, "", Value::Null),
        (Method::POST, ":touch", Value::Null),
        (Method::PATCH, "", json!({"lifecycle": {"ttl_secs": 60}})),
        (Method::POST, ":resize", json!({"vcpus": 1})),
        (Method::POST, ":pause", json!({"retention": "node_local"})),
        (Method::POST, ":resume", json!({})),
        (Method::POST, ":resume", json!({"vcpus": 1})),
        (Method::DELETE, "", Value::Null),
    ] {
        let reply = verb(&cell, &id, method, what, body.clone()).await;
        assert_eq!(
            reply.status,
            StatusCode::OK,
            "{what} {body}: {}",
            reply.body
        );
    }
}

#[tokio::test]
async fn a_node_that_disowns_the_run_is_not_asked_again() {
    // The node is the hinted one and the one the sandbox's tag names.
    let (cell, calls, id) = cell_with_a_sandbox(1).await;
    cell.nodes[1].records.lock().clear();
    let reply = verb(
        &cell,
        &id,
        Method::POST,
        ":pause",
        json!({"retention": "node_local"}),
    )
    .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.body);
    assert_eq!(calls.take(), ["nodeb POST pause", "store GET anchors"]);
}

#[tokio::test]
async fn a_verb_follows_a_run_that_moved_once() {
    for (what, sent) in [
        ("pause", vec!["nodeb POST pause"]),
        ("resume", vec!["nodeb POST resume"]),
    ] {
        let (cell, calls, id) = cell_with_a_sandbox(1).await;
        cell.nodes[1].records.lock().clear();
        let mut moved = cell.nodes[0].record(&id);
        moved.tenancy = "1".to_owned();
        cell.nodes[0].hold(moved);
        let anchor = anchored(&cell.nodes[0], &id);
        calls.watch(&cell, STORE, cell.store.clone(), move |call| {
            (call == "store GET anchors").then(|| axum::Json(anchor.clone()).into_response())
        });
        let reply = match what {
            "pause" => {
                verb(
                    &cell,
                    &id,
                    Method::POST,
                    ":pause",
                    json!({"retention": "node_local"}),
                )
                .await
            }
            _ => verb(&cell, &id, Method::POST, ":resume", json!({})).await,
        };
        assert_eq!(reply.status, StatusCode::OK, "{what}: {}", reply.body);
        let mut want = sent;
        let call = format!("nodea POST {what}");
        want.extend(["store GET anchors", "nodea GET sandboxes", call.as_str()]);
        assert_eq!(calls.take(), want, "{what}");
        // The next one finds it at once.
        let touched = verb(&cell, &id, Method::POST, ":touch", Value::Null).await;
        assert_eq!(touched.status, StatusCode::OK, "{}", touched.body);
        assert_eq!(calls.take(), ["nodea POST touch"]);
    }
}

/// The node refuses the resume of a guest whose restore is under way there, and the restore may
/// end before the anchor is read, which then names a node that runs the sandbox.
#[tokio::test]
async fn a_resume_refused_for_a_state_that_is_over_is_sent_once_more() {
    for refusals in [1, 2] {
        let (cell, calls, id) = cell_with_a_sandbox(0).await;
        let anchor = anchored(&cell.nodes[0], &id);
        calls.watch(&cell, STORE, cell.store.clone(), move |call| {
            (call == "store GET anchors").then(|| axum::Json(anchor.clone()).into_response())
        });
        let left = AtomicUsize::new(refusals);
        let origin = cell.nodes[0].origin.clone();
        calls.watch(&cell, &origin, cell.nodes[0].router(), move |call| {
            let refused = call.ends_with("resume")
                && left
                    .fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                    .is_ok();
            refused.then(|| refusal(StatusCode::CONFLICT, "lifecycle_conflict"))
        });
        let reply = verb(&cell, &id, Method::POST, ":resume", json!({})).await;
        let want = match refusals {
            1 => StatusCode::OK,
            _ => StatusCode::CONFLICT,
        };
        assert_eq!(reply.status, want, "{}", reply.body);
        let resumes = calls
            .take()
            .iter()
            .filter(|c| c.ends_with("resume"))
            .count();
        assert_eq!(resumes, 2);
    }
}

#[tokio::test]
async fn the_second_node_s_word_stands() {
    let (cell, calls, id) = cell_with_a_sandbox(1).await;
    cell.nodes[1].records.lock().clear();
    cell.nodes[0].hold(cell.nodes[0].record(&id));
    let anchor = anchored(&cell.nodes[0], &id);
    calls.watch(&cell, STORE, cell.store.clone(), move |call| {
        (call == "store GET anchors").then(|| axum::Json(anchor.clone()).into_response())
    });
    // It holds the run when it is asked, and not when the verb comes.
    let origin = cell.nodes[0].origin.clone();
    calls.watch(&cell, &origin, cell.nodes[0].router(), |call| {
        call.ends_with("pause")
            .then(|| refusal(StatusCode::NOT_FOUND, "not_found"))
    });
    let reply = verb(
        &cell,
        &id,
        Method::POST,
        ":pause",
        json!({"retention": "node_local"}),
    )
    .await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.body);
    let pauses = calls.take().iter().filter(|c| c.ends_with("pause")).count();
    assert_eq!(pauses, 2);
}

#[tokio::test]
async fn a_node_that_received_nothing_leaves_the_verb_to_the_anchor_s_owner() {
    let (cell, calls, id) = cell_with_a_sandbox(1).await;
    cell.transport.remove(&cell.nodes[1].origin);
    let reply = verb(
        &cell,
        &id,
        Method::POST,
        ":pause",
        json!({"retention": "node_local"}),
    )
    .await;
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.body["code"], "owner_unavailable");
    assert_eq!(calls.take(), ["store GET anchors"], "it is asked once");
    // Its sandboxes were recovered on another node, and this replica was not told.
    cell.nodes[0].hold(cell.nodes[0].record(&id));
    let anchor = anchored(&cell.nodes[0], &id);
    calls.watch(&cell, STORE, cell.store.clone(), move |call| {
        (call == "store GET anchors").then(|| axum::Json(anchor.clone()).into_response())
    });
    let reply = verb(
        &cell,
        &id,
        Method::POST,
        ":pause",
        json!({"retention": "node_local"}),
    )
    .await;
    assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
}

#[tokio::test]
async fn a_verb_whose_end_is_not_known_goes_to_no_other_node() {
    let (cell, calls, id) = cell_with_a_sandbox(1).await;
    cell.nodes[0].hold(cell.nodes[0].record(&id));
    let origin = cell.nodes[1].origin.clone();
    for answer in [
        // A proxy between the two, or another service at the address.
        |_: &str| Some((StatusCode::NOT_FOUND, Html("<h1>404</h1>")).into_response()),
        |_: &str| Some(StatusCode::BAD_GATEWAY.into_response()),
    ] {
        calls.watch(&cell, &origin, cell.nodes[1].router(), answer);
        let reply = verb(
            &cell,
            &id,
            Method::POST,
            ":pause",
            json!({"retention": "node_local"}),
        )
        .await;
        assert_eq!(
            reply.status,
            StatusCode::SERVICE_UNAVAILABLE,
            "{}",
            reply.body
        );
        assert_eq!(calls.take(), ["nodeb POST pause"]);
    }
}

/// The servers that a sandbox asks for its names are part of its network: what is sent for its
/// next run, or for the run it has, names the same ones.
#[tokio::test]
async fn a_sandbox_keeps_its_dns_servers_over_a_policy_update_and_a_restore() {
    let (cell, _, id) = cell_with_a_sandbox(0).await;
    let dns =
        json!({"servers": [{"address": "192.0.2.53"}, {"address": "2001:db8::53", "port": 5353}]});
    let servers = |dns: &Option<agentrun_internal_api::models::NetworkDns>| {
        let mut sent = serde_json::to_value(dns).unwrap();
        for server in sent["servers"].as_array_mut().unwrap() {
            server
                .as_object_mut()
                .unwrap()
                .retain(|_, value| !value.is_null());
        }
        sent
    };
    cell.nodes[0]
        .records
        .lock()
        .get_mut(&id.to_string())
        .unwrap()
        .effective_network
        .dns = serde_json::from_value(dns.clone()).unwrap();
    let update = json!({"expected_revision": 1, "policy": {"restrictions": []}});
    let updated = verb(&cell, &id, Method::PUT, "/network-policy", update).await;
    assert_eq!(updated.status, StatusCode::OK, "{}", updated.body);
    let sent = cell.nodes[0].policy_updates.lock()[0].network.dns.clone();
    assert_eq!(servers(&sent), dns);

    cell.archive(&cell.nodes[0], &id, None).await;
    let resumed = verb(&cell, &id, Method::POST, ":resume", json!({})).await;
    assert_eq!(resumed.status, StatusCode::OK, "{}", resumed.body);
    let sent = cell.nodes.iter().find_map(|node| {
        let sent = node.restores.sent.lock();
        sent.first().map(|request| request.restore_spec.clone())
    });
    assert_eq!(servers(&sent.unwrap().effective_network.dns), dns);
}

/// A sandbox's counters and the dumps of its guest's sentries are its tenant's: one call to its
/// node reads them, and what the node says of another sandbox goes to nobody.
#[tokio::test]
async fn the_usage_and_the_dumps_of_a_sandbox_are_read_from_its_node_by_its_tenant_alone() {
    let (cell, _, id) = cell_with_a_sandbox(0).await;
    let peers = Acts::over(&cell);
    let other = SandboxId::new(cell.tenant(), 9, cell.nodes[0].key_tag());
    let usage = |of: &SandboxId| {
        json!({"sandbox_id": of, "execution_id": cell.nodes[0].record(&id).execution_id,
            "sampled_at_ms": 5, "host": {"cpu_usec": 70, "memory_bytes": 4_096}})
    };
    let dumps = |of: &SandboxId| json!({"sandbox_id": of, "sentries": []});
    let dump = "/diagnostics/sentry-dumps";
    for (method, what, sent, mine, foreign) in [
        (
            Method::GET,
            "/usage",
            Value::Null,
            usage(&id),
            usage(&other),
        ),
        (Method::POST, dump, json!({}), dumps(&id), dumps(&other)),
    ] {
        let path = format!("/v1/sandboxes/{id}{what}");
        let call = format!("nodea {method} {}", what.rsplit('/').next().unwrap());
        let ask = async |token: &str| {
            let body = (!sent.is_null()).then(|| sent.clone());
            cell.call(method.clone(), &path, Some(token), body).await
        };
        peers.next(&call, Act::Say(mine.clone()));
        let read = ask(TENANT_TOKEN).await;
        assert_eq!(read.status, StatusCode::OK, "{what}: {}", read.body);
        assert_eq!(read.body, mine, "{what}");
        assert_eq!(peers.take(), [call.as_str()], "{what}");

        let stranger = ask(OTHER_TOKEN).await;
        assert_eq!(stranger.status, StatusCode::NOT_FOUND, "{}", stranger.body);
        assert!(!peers.take().contains(&call), "{what}: its node was asked");

        peers.next(&call, Act::Say(foreign));
        let read = ask(TENANT_TOKEN).await;
        assert_eq!(read.status, StatusCode::SERVICE_UNAVAILABLE, "{what}");
        assert!(!read.body.to_string().contains(&other.to_string()));
        assert!(peers.played(), "{what}");
        peers.take();
    }
}
