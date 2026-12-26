//! Which node may be emptied, and the list by which the running sweeps are found.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_internal_api::models::NodeInstanceKey;
use serde_json::{Value, json};
use support::*;

const EVACUATIONS: &str = "/internal/v1/node-evacuations";

async fn start(h: &Harness, node: &NodeInstanceKey) -> Reply {
    let body = json!({
        "node_id": node.node_id, "instance_uid": node.instance_uid.to_string(),
        "deadline_at": START_MS + 600_000, "on_timeout": "abort"
    });
    h.post(EVACUATIONS, API, body).await
}

/// The running evacuations of one page, and where the next one starts.
async fn page(h: &Harness, query: &str) -> (Vec<String>, Value) {
    let page = h.get(&format!("{EVACUATIONS}{query}"), ADMIN).await;
    let page = page.expect(200);
    let evacuations = page["evacuations"].as_array().unwrap().iter();
    let nodes = evacuations.map(|e| e["node_id"].as_str().unwrap().to_owned());
    (nodes.collect(), page["next"].clone())
}

#[tokio::test]
async fn an_evacuation_is_of_a_node_that_the_cell_admits() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let retire = format!(
        "/internal/v1/registry/nodes/{}/incarnations/{}",
        a.node_id, a.instance_uid
    );
    h.delete(&retire, ADMIN).await.expect(200);
    for node in [a, node("node-z", 9)] {
        start(&h, &node).await.refused(404, "not_found");
        let path = format!("{EVACUATIONS}/{}", node.node_id);
        h.get(&path, API).await.refused(404, "not_found");
        let cancel = h.post(&format!("{path}:cancel"), API, json!(null)).await;
        cancel.refused(404, "not_found");
    }
    assert!(page(&h, "").await.0.is_empty());
}

#[tokio::test]
async fn the_running_evacuations_are_read_a_page_at_a_time_in_the_order_of_their_nodes() {
    let h = Harness::new();
    for (n, name) in ["delta", "alpha", "charlie", "bravo"].iter().enumerate() {
        let node = node(name, n as u128 + 1);
        register(&h, &node, &format!("tag{n:05}")).await;
        start(&h, &node).await.expect(200);
    }
    let first = page(&h, "?limit=2").await;
    assert_eq!(
        first,
        (vec!["alpha".into(), "bravo".into()], json!("bravo"))
    );
    let (second, _) = page(&h, "?limit=2&after=bravo").await;
    assert_eq!(second, ["charlie", "delta"]);
    let (last, next) = page(&h, "?limit=2&after=delta").await;
    assert!(last.is_empty());
    assert_eq!(next, Value::Null);
    let cancel = format!("{EVACUATIONS}/bravo:cancel");
    h.post(&cancel, API, json!(null)).await.expect(200);
    assert_eq!(page(&h, "").await.0, ["alpha", "charlie", "delta"]);
}
