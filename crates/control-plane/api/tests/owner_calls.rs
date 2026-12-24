//! How many calls a request on a sandbox makes, and to whom: the node a hint names gets the verb
//! at once, and only its own word that it does not hold the run sends the verb anywhere else.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;

use agentrun_identity::SandboxId;
use axum::extract::Request;
use axum::http::{Method, StatusCode};
use axum::middleware::Next;
use axum::response::{Html, IntoResponse, Response};
use parking_lot::Mutex;
use serde_json::{Value, json};
use support::*;

/// The calls of the cell's peers, each as `peer METHOD what`.
#[derive(Clone, Default)]
struct Calls(Arc<Mutex<Vec<String>>>);

/// What a peer answers instead of its own answer.
type Instead = Arc<dyn Fn(&str) -> Option<Response> + Send + Sync>;

impl Calls {
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock())
    }

    /// Serves `origin` with `router`, noting its calls; `instead` may answer one.
    fn watch(
        &self,
        cell: &Cell,
        origin: &str,
        router: axum::Router,
        instead: impl Fn(&str) -> Option<Response> + Send + Sync + 'static,
    ) {
        let name = origin.trim_start_matches("http://").to_owned();
        let (calls, instead) = (self.clone(), Arc::new(instead) as Instead);
        let layer = axum::middleware::from_fn(move |request: Request, next: Next| {
            let (calls, instead, name) = (calls.clone(), Arc::clone(&instead), name.clone());
            async move {
                let path = request.uri().path();
                let last = path.rsplit('/').next().unwrap_or_default();
                let what = match last.rsplit_once(':') {
                    Some((_, verb)) => verb,
                    None if last.starts_with("ar1-") => path.split('/').nth(3).unwrap(),
                    None => last,
                };
                let call = format!("{name} {} {what}", request.method());
                calls.0.lock().push(call.clone());
                match instead(&call) {
                    Some(answer) => answer,
                    None => next.run(request).await,
                }
            }
        });
        cell.transport.serve(origin, router.layer(layer));
    }
}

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
    let key = format!("{method}{what}");
    let headers = [("idempotency-key", key.as_str())];
    let body = (!body.is_null()).then_some(body);
    cell.call_with(method, &path, Some(TENANT_TOKEN), body, &headers)
        .await
}

/// An anchor that names `node` as the owner of the run at tenancy 1.
fn anchored(node: &FakeNode, id: &SandboxId) -> Value {
    let record = serde_json::to_value(node.record(id)).unwrap();
    let mut spec = json!({"created_at": 1});
    for field in [
        "template_ref",
        "tools_image",
        "backend",
        "cpu_template",
        "resources",
        "class",
        "limits",
        "labels",
        "effective_lifecycle",
        "effective_network",
    ] {
        spec[field] = record[field].clone();
    }
    json!({
        "state": "active", "sandbox_id": id, "tenant_id": id.tenant(), "tenancy": "1",
        "owner": {"node_id": node.node_id, "instance_uid": node.instance},
        "restore_spec": spec, "pending": null, "expires_at": 0, "updated_at": 5,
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
        // These bodies are built from the owner's record.
        (
            Method::PATCH,
            "",
            json!({"lifecycle": {"ttl_secs": 60}}),
            vec!["nodea GET sandboxes", "nodea PATCH sandboxes"],
        ),
        (
            Method::POST,
            ":resize",
            json!({"vcpus": 1}),
            vec!["nodea GET sandboxes", "nodea POST resize"],
        ),
        (Method::POST, ":pause", json!({}), vec!["nodea POST pause"]),
        (
            Method::POST,
            ":resume",
            json!({}),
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

#[tokio::test]
async fn a_node_that_disowns_the_run_is_not_asked_again() {
    // The node is the hinted one and the one the sandbox's tag names.
    let (cell, calls, id) = cell_with_a_sandbox(1).await;
    cell.nodes[1].records.lock().clear();
    let reply = verb(&cell, &id, Method::POST, ":pause", json!({})).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.body);
    assert_eq!(calls.take(), ["nodeb POST pause", "store GET anchors"]);
}

#[tokio::test]
async fn a_verb_follows_a_run_that_moved_once() {
    for (what, sent) in [
        ("kill", vec!["nodeb POST kill"]),
        ("pause", vec!["nodeb POST pause"]),
        ("resume", vec!["nodeb GET sandboxes"]),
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
            "kill" => verb(&cell, &id, Method::DELETE, "", Value::Null).await,
            verb_ => verb(&cell, &id, Method::POST, &format!(":{verb_}"), json!({})).await,
        };
        assert_eq!(reply.status, StatusCode::OK, "{what}: {}", reply.body);
        let mut want = sent;
        let call = format!("nodea POST {what}");
        want.extend(["store GET anchors", "nodea GET sandboxes", call.as_str()]);
        assert_eq!(calls.take(), want, "{what}");
        // The next one finds it at once.
        let touched = verb(&cell, &id, Method::POST, ":touch", Value::Null).await;
        if what != "kill" {
            assert_eq!(touched.status, StatusCode::OK, "{}", touched.body);
            assert_eq!(calls.take(), ["nodea POST touch"]);
        }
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
    let reply = verb(&cell, &id, Method::POST, ":pause", json!({})).await;
    assert_eq!(reply.status, StatusCode::NOT_FOUND, "{}", reply.body);
    let pauses = calls.take().iter().filter(|c| c.ends_with("pause")).count();
    assert_eq!(pauses, 2);
}

#[tokio::test]
async fn a_node_that_received_nothing_leaves_the_verb_to_the_anchor_s_owner() {
    let (cell, calls, id) = cell_with_a_sandbox(1).await;
    cell.transport.remove(&cell.nodes[1].origin);
    let reply = verb(&cell, &id, Method::POST, ":pause", json!({})).await;
    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(reply.body["code"], "owner_unavailable");
    assert_eq!(calls.take(), ["store GET anchors"], "it is asked once");
    // Its sandboxes were recovered on another node, and this replica was not told.
    cell.nodes[0].hold(cell.nodes[0].record(&id));
    let anchor = anchored(&cell.nodes[0], &id);
    calls.watch(&cell, STORE, cell.store.clone(), move |call| {
        (call == "store GET anchors").then(|| axum::Json(anchor.clone()).into_response())
    });
    let reply = verb(&cell, &id, Method::POST, ":pause", json!({})).await;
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
        let reply = verb(&cell, &id, Method::POST, ":pause", json!({})).await;
        assert_eq!(
            reply.status,
            StatusCode::SERVICE_UNAVAILABLE,
            "{}",
            reply.body
        );
        assert_eq!(calls.take(), ["nodeb POST pause"]);
    }
}
