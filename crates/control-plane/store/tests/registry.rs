//! The node registry: what a registration, its repeat and its refusal change, and what a watcher
//! reads of them.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_internal_api::models::NodeInstanceKey;
use serde_json::{Value, json};
use support::*;

const REGISTER: &str = "/internal/v1/registry/nodes";

/// The registry's state and the mark a watch starts from.
async fn snapshot(h: &Harness) -> (Vec<Value>, Value, u64) {
    let snapshot = h.get("/internal/v1/nodes/snapshot", API).await;
    let snapshot = snapshot.expect(200);
    (
        snapshot["nodes"].as_array().unwrap().clone(),
        snapshot["epoch"].clone(),
        snapshot["revision"].as_u64().unwrap(),
    )
}

/// The rows written after `after`, and the mark behind the last of them.
async fn watch(h: &Harness, epoch: &Value, after: u64) -> (Vec<Value>, u64) {
    let epoch = epoch.as_str().unwrap();
    let path = format!("/internal/v1/nodes/watch?epoch={epoch}&after={after}");
    let batch = h.get(&path, API).await;
    let batch = batch.expect(200);
    assert_eq!(batch["more"], false);
    let events = batch["events"].as_array().unwrap().clone();
    (events, batch["current_revision"].as_u64().unwrap())
}

async fn retire(h: &Harness, node: &NodeInstanceKey) -> Value {
    let path = format!(
        "{REGISTER}/{}/incarnations/{}",
        node.node_id, node.instance_uid
    );
    h.delete(&path, ADMIN).await.expect(200)["node"].clone()
}

#[tokio::test]
async fn a_node_is_read_back_as_it_registered() {
    let h = Harness::new();
    let mut record = node_record(&node("node-a", 1), "tagaaaaa");
    record["catalog"] = json!({"revision": 7, "descriptors": ["mem_mib", "cpu_millis", "gpu"]});
    record["allocatable"] = json!({"mem_mib": 1024, "cpu_millis": 8000, "gpu": 2});
    record["cpu"]["qualified_templates"] = json!(["t9", "t1", "t5"]);
    record["capabilities"] = json!(["fuse", "nested_virt"]);
    record["remote_memory"] = json!(["device"]);
    let answer = h.post(REGISTER, API, record.clone()).await;
    let stored = answer.expect(200).clone();
    record["updated_at"] = stored["updated_at"].clone();
    for (field, sent) in record.as_object().unwrap() {
        assert_eq!(&stored[field], sent, "{field}");
    }
    assert_eq!(snapshot(&h).await.0, [stored]);
}

#[tokio::test]
async fn a_retirement_is_told_once_and_is_final_for_its_incarnation() {
    let h = Harness::new();
    let (first, second) = (node("node-a", 1), node("node-a", 2));
    register(&h, &first, "tagaaaaa").await;
    let (_, epoch, mark) = snapshot(&h).await;
    let retired = retire(&h, &first).await;
    assert_eq!(retired["admitted"], false);
    let (events, mark) = watch(&h, &epoch, mark).await;
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["node"], retired);
    h.clock.advance(10_000);
    assert_eq!(retire(&h, &first).await, retired);
    assert!(watch(&h, &epoch, mark).await.0.is_empty());
    let back = node_record(&first, "tagaaaaa");
    h.post(REGISTER, API, back)
        .await
        .refused(409, "lifecycle_conflict");
    // The machine itself comes back under a new incarnation.
    let next = h.post(REGISTER, API, node_record(&second, "tagaaaaa"));
    assert_eq!(next.await.expect(200)["admitted"], true);
}

#[tokio::test]
async fn a_registration_that_is_refused_withdraws_nothing_and_binds_nothing() {
    let h = Harness::new();
    register(&h, &node("node-a", 1), "tagaaaaa").await;
    let (nodes, epoch, mark) = snapshot(&h).await;
    for (caller, tag, code) in [
        (node("node-a", 2), "tagbbbbb", "node_tag_conflict"),
        (node("node-c", 3), "tagaaaaa", "node_tag_taken"),
    ] {
        let answer = h.post(REGISTER, API, node_record(&caller, tag)).await;
        answer.refused(409, code);
        // Asking again changes nothing: the node draws another tag, or is told who it is.
        assert_eq!(answer.body["retryable"], false);
        assert_eq!(snapshot(&h).await.0, nodes);
        assert!(watch(&h, &epoch, mark).await.0.is_empty());
    }
    register(&h, &node("node-b", 4), "tagbbbbb").await;
    register(&h, &node("node-c", 3), "tagccccc").await;
}

#[tokio::test]
async fn a_node_written_twice_is_read_once_in_its_later_place() {
    let h = Harness::new();
    let (one, two) = (node("node-1", 1), node("node-2", 2));
    let (_, epoch, start) = snapshot(&h).await;
    register(&h, &one, "tagaaaaa").await;
    register(&h, &two, "tagbbbbb").await;
    let mut moved = node_record(&one, "tagaaaaa");
    moved["catalog"]["revision"] = json!(2);
    h.post(REGISTER, API, moved).await.expect(200);
    let (events, end) = watch(&h, &epoch, start).await;
    let seen = |events: &[Value]| -> Vec<(String, u64)> {
        let of = |e: &Value| {
            let node = &e["node"];
            let id = node["instance"]["node_id"].as_str().unwrap().to_owned();
            (id, node["catalog"]["revision"].as_u64().unwrap())
        };
        events.iter().map(of).collect()
    };
    let expected = [("node-2".to_owned(), 1), ("node-1".to_owned(), 2)];
    assert_eq!(seen(&events), expected);
    let stamps: Vec<_> = events
        .iter()
        .map(|e| e["revision"].as_u64().unwrap())
        .collect();
    assert!(stamps[0] < stamps[1], "{stamps:?}");
    let (later, _) = watch(&h, &epoch, stamps[0]).await;
    assert_eq!(seen(&later), expected[1..]);
    assert!(watch(&h, &epoch, end).await.0.is_empty());
}

/// Who watches is told of what changed, and a node that only says again what the registry holds
/// changed nothing.
#[tokio::test]
async fn a_registration_sent_again_is_no_news_and_a_moved_address_is() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let (_, epoch, mark) = snapshot(&h).await;
    h.clock.advance(5_000);
    register(&h, &a, "tagaaaaa").await;
    let (events, same) = watch(&h, &epoch, mark).await;
    assert!(events.is_empty());
    assert!(same >= mark);
    let mut moved = node_record(&a, "tagaaaaa");
    moved["control_address"] = json!("https://10.0.0.7:7001");
    h.post(REGISTER, API, moved).await.expect(200);
    let (events, after) = watch(&h, &epoch, same).await;
    assert_eq!(events.len(), 1);
    assert_eq!(
        events[0]["node"]["control_address"],
        "https://10.0.0.7:7001"
    );
    assert!(after > same);
}
