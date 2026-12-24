//! What a startup build is asked of which node, and what a read of a version says of the nodes it
//! covers.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;

use agentrun_scheduling::{MEMORY, NodeSnapshot, NodeTraits, ResourceVector};
use http::{Method, StatusCode};
use serde_json::{Value, json};
use support::*;

async fn build(cell: &Cell, body: Value, k: &'static str) -> Reply {
    let path = format!("/v1/templates/{}/python/startup", cell.tenant());
    cell.call_with(Method::POST, &path, Some(TENANT_TOKEN), Some(body), &key(k))
        .await
}

/// What the worker of the build `reply` answered sends, and to which node.
async fn plan(cell: &Cell, reply: &Reply) -> (String, Value) {
    let operation = reply.body["operation_id"].as_str().unwrap();
    let path = format!("/internal/v1/operations/{operation}");
    let stored = store_admin(&cell.store, Method::GET, &path, Value::Null).await;
    let plan = &stored["coordinator_plan"];
    (
        plan["target_node"]["node_id"].as_str().unwrap().to_owned(),
        plan["template_prepare_request"].clone(),
    )
}

/// Changes what the node at `at` states.
fn restate(cell: &Cell, at: usize, change: impl FnOnce(&mut NodeSnapshot, &mut NodeTraits)) {
    let mut facts = cell.placer.facts.lock();
    let mut fact = (*facts[at]).clone();
    let mut traits = (*fact.traits).clone();
    change(&mut fact, &mut traits);
    fact.traits = Arc::new(traits);
    facts[at] = Arc::new(fact);
}

fn full(fact: &mut NodeSnapshot, _: &mut NodeTraits) {
    fact.free = ResourceVector::of(&[(MEMORY, 1 << 20)]).unwrap();
}

/// A node class of the test cell, whose nodes all run the CPU template `t2`.
fn class(cpu_template: &str) -> Value {
    json!({"restore_format": {"family": "simulated", "revision": 1}, "cpu_template": cpu_template})
}

#[tokio::test]
async fn a_repeat_in_a_full_cell_answers_the_operation() {
    let cell = Cell::new().await;
    register_template(&cell.store, cell.tenant(), "python", 1).await;
    let accepted = build(&cell, json!({"vcpus": 1}), "b-1").await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
    let (node, request) = plan(&cell, &accepted).await;
    assert_eq!(node, "nodea");
    // The node refuses to build for another class than the one it was chosen for.
    assert_eq!(request["class"], class("t2"));

    restate(&cell, 0, full);
    restate(&cell, 1, full);
    let other = build(&cell, json!({"vcpus": 1}), "b-2").await;
    assert_eq!(
        other.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        other.body
    );
    assert_eq!(other.body["retryable"], true);
    let again = build(&cell, json!({"vcpus": 1}), "b-1").await;
    assert_eq!(again.status, StatusCode::ACCEPTED, "{}", again.body);
    assert_eq!(again.header("idempotency-replayed"), Some("true"));
    assert_eq!(again.body["operation_id"], accepted.body["operation_id"]);
    let changed = build(&cell, json!({"vcpus": 1, "hydrate": false}), "b-1").await;
    assert_eq!(changed.status, StatusCode::CONFLICT, "{}", changed.body);
    assert_eq!(changed.body["code"], "idempotency_conflict");
}

#[tokio::test]
async fn a_class_with_no_live_node_is_a_conflict_and_leaves_no_operation() {
    let cell = Cell::new().await;
    register_template(&cell.store, cell.tenant(), "python", 1).await;
    let refused = build(&cell, json!({"node_class": class("t9")}), "c-1").await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{}", refused.body);
    let message = refused.body["message"].as_str().unwrap();
    assert!(
        message.contains("simulated revision 1") && message.contains("t9"),
        "{message}"
    );
    // The key made nothing: it takes a request that can be served.
    let accepted = build(&cell, json!({"node_class": class("t2")}), "c-1").await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
}

#[tokio::test]
async fn a_read_of_a_version_says_which_nodes_it_covers() {
    let cell = Cell::new().await;
    let owner = cell.tenant();
    register_template(&cell.store, owner, "python", 1).await;
    let read = async |path: String| {
        let reply = cell
            .call(Method::GET, &path, Some(TENANT_TOKEN), None)
            .await;
        assert_eq!(reply.status, StatusCode::OK, "{}", reply.body);
        reply.body
    };
    let uncovered = json!([{"class": class("t2"), "nodes": 2, "covered": false}]);
    let one = format!("/v1/templates/{owner}/python");
    assert_eq!(read(one.clone()).await["coverage"], uncovered);
    let versions = read(format!("{one}/versions")).await;
    assert_eq!(versions["versions"][0]["coverage"], uncovered);
    let list = read("/v1/templates".to_owned()).await;
    assert_eq!(list["templates"][0]["latest"]["coverage"], uncovered);
    assert_eq!(list["templates"][0]["latest"]["published"], false);

    // A node that takes no creates is no node of the cell for now.
    restate(&cell, 1, |fact, _| fact.placeable = false);
    assert_eq!(read(one.clone()).await["coverage"][0]["nodes"], 1);
    // A replica that hears no node says nothing of nodes.
    cell.placer.facts.lock().clear();
    assert!(read(one).await.get("coverage").is_none());
}

/// What the owner may not run he may not prepare, and a version with no start is prepared at the
/// cell's default size.
#[tokio::test]
async fn a_build_has_the_size_asked_or_the_default_within_its_owner_s_plan() {
    let small = "sandbox_vcpus_max = 2\nsandbox_mem_mib_max = 2048";
    let cell = Cell::with(store_router(), small).await;
    let globex = cell.server.tenants()["globex"];
    register_template(&cell.store, globex, "python", 1).await;
    let path = format!("/v1/templates/{globex}/python/startup");
    let build = async |token: &str, body: Value, k: &'static str| {
        cell.call_with(Method::POST, &path, Some(token), Some(body), &key(k))
            .await
    };
    for body in [json!({"vcpus": 3}), json!({"mem_mib": 2_049})] {
        let refused = build(OTHER_TOKEN, body, "s-1").await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);
    }
    // Nor does another tenant build it. The refusals left no operation: the key takes a request.
    let foreign = build(TENANT_TOKEN, json!({}), "s-1").await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND, "{}", foreign.body);
    let accepted = build(OTHER_TOKEN, json!({}), "s-1").await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{}", accepted.body);
    let (_, request) = plan(&cell, &accepted).await;
    assert_eq!(
        (
            &request["resources"]["vcpus"],
            &request["resources"]["mem_mib"]
        ),
        (&json!(2), &json!(2_048))
    );
}
