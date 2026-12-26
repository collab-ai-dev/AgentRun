#![allow(clippy::unwrap_used, clippy::expect_used)]

//! What an operator's retirement of a lost host does to the sandboxes that the store holds at it:
//! which end, which wait, and who may say so.

mod support;

use agentrun_cp_store::backend::{Cond, Lock, Select, Value as Sql};
use agentrun_cp_store::schema::Table;
use agentrun_internal_api::models::{NodeInstanceKey, RetiredRunsSettled, SandboxAnchor};
use serde_json::{Value, json};
use support::*;

const TENURE: &str = "/internal/v1/reap-leases/cell";
const RETIRED: &str = "/internal/v1/registry/retired";

fn at(node: &NodeInstanceKey) -> String {
    let (id, instance) = (&node.node_id, node.instance_uid);
    format!("/internal/v1/registry/nodes/{id}/incarnations/{instance}")
}

async fn anchor(h: &Harness, sandbox_id: &str) -> SandboxAnchor {
    let path = format!("/internal/v1/anchors/{sandbox_id}");
    let read = h.get(&path, API).await;
    serde_json::from_value(read.expect(200).clone()).unwrap()
}

async fn put(h: &Harness, sandbox_id: &str, command: Value) {
    let path = format!("/internal/v1/anchors/{sandbox_id}");
    h.put(&path, API, command).await.expect(200);
}

/// Archives `sandbox_id` at `node`.
async fn archived(h: &Harness, sandbox_id: &str, node: &NodeInstanceKey, n: u128) -> Commit {
    let commit = Commit::new(sandbox_id, 0, n);
    let commits = "/internal/v1/archives/commits";
    let answer = h.post(commits, API, commit.body(node)).await;
    assert_eq!(answer.expect(200)["outcome"], "committed");
    commit
}

/// A sandbox that was archived elsewhere and is resumed at `node`, confirmed or not.
async fn moved(h: &Harness, n: u128, node: &NodeInstanceKey, confirmed: bool) -> String {
    let (id, from) = (sandbox("tagbbbbb", n), support::node("node-b", 2));
    let commit = archived(h, &id, &from, n).await;
    let resume = json!({
        "command": "resume", "expect_artifact_id": commit.artifact_id(), "expect_tenancy": "0",
        "target": node_json(node), "operation_id": op(n).to_string(),
        "lease_until": START_MS + 60_000
    });
    put(h, &id, resume).await;
    if confirmed {
        let confirm = json!({
            "command": "confirm", "owner": node_json(node), "tenancy": "1",
            "operation_id": op(n).to_string()
        });
        put(h, &id, confirm).await;
    }
    id
}

/// A sandbox that `node`, which made it, protects by a replica; and the replica's artifact.
async fn replicated(h: &Harness, n: u128, node: &NodeInstanceKey) -> (String, String) {
    let id = sandbox("tagaaaaa", n);
    let operation = round_operation(&id, 0, 1);
    let artifact = checkpoint_id(&id, 0, operation);
    let commit = json!({"caller": node_json(node), "commit": {
        "sandbox_id": id, "tenancy": "0", "round": 1,
        "artifact": archive_artifact(&artifact, operation, &format!("replica-{n}")),
        "resume_mode": "memory_restore", "restore_spec": restore_spec(),
        "expires_at": START_MS + 3_600_000
    }});
    let answer = h.post("/internal/v1/replicas/commits", API, commit).await;
    assert_eq!(answer.expect(200)["outcome"], "committed");
    (id, artifact)
}

struct Lost {
    h: Harness,
    a: NodeInstanceKey,
    fence: Value,
}

/// `node-a` and `node-b`, and the tenure of the cell.
async fn cell() -> Lost {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    register(&h, &node("node-b", 2), "tagbbbbb").await;
    let claim = json!({"holder": "worker-1", "lease_ttl_secs": 300});
    let lease = h.put(TENURE, ADMIN, claim).await;
    let fence = lease.expect(200)["fence"].clone();
    Lost { h, a, fence }
}

impl Lost {
    async fn retire(&self, node: &NodeInstanceKey) -> Value {
        let path = format!("{}?confirm=true", at(node));
        self.h.delete(&path, ADMIN).await.expect(200).clone()
    }

    async fn settle(&self, node: &NodeInstanceKey, after: Option<&str>) -> Reply {
        let mut body = json!({"cell_id": "cell", "fence": self.fence});
        if let Some(after) = after {
            body["after"] = json!(after);
        }
        let path = format!("{}:settle", at(node));
        self.h.post(&path, ADMIN, body).await
    }

    async fn settled(&self) -> RetiredRunsSettled {
        let answer = self.settle(&self.a, None).await;
        serde_json::from_value(answer.expect(200).clone()).unwrap()
    }

    async fn unsettled(&self) -> Value {
        let read = self.h.get(RETIRED, ADMIN).await;
        read.expect(200)["incarnations"].clone()
    }
}

#[tokio::test]
async fn a_retirement_ends_what_nothing_is_left_of_and_nothing_else() {
    let cell = cell().await;
    let (h, a) = (&cell.h, &cell.a);
    let paused = sandbox("tagaaaaa", 1);
    archived(h, &paused, a, 1).await;
    let (protected, replica) = replicated(h, 2, a).await;
    let arriving = moved(h, 3, a, false).await;
    let alone = moved(h, 4, a, true).await;
    let counts = |answer: &Value| ["ends", "restores", "pending"].map(|k| answer[k].clone());

    // The operator is told first, and nothing is written.
    let refused = h.delete(&at(a), ADMIN).await;
    refused.refused(409, "lifecycle_conflict");
    let message = refused.body["message"].as_str().unwrap();
    assert!(message.contains("1 sandboxes end"), "{message}");
    assert!(message.contains("confirm=true"), "{message}");
    assert_eq!(cell.unsettled().await, json!([]));
    cell.settle(a, None)
        .await
        .refused(409, "lifecycle_conflict");

    let answer = cell.retire(a).await;
    assert_eq!(answer["node"]["admitted"], false);
    assert_eq!(counts(&answer), [1, 1, 1].map(|n| json!(n)));
    assert_eq!(cell.unsettled().await, json!([node_json(a)]));
    let first = cell.settled().await;
    assert_eq!((first.ended, first.waiting, first.next), (1, 2, None));
    assert!(!first.settled);
    let SandboxAnchor::DeletedAnchor(tombstone) = anchor(h, &alone).await else {
        panic!("a tombstone");
    };
    assert_eq!(tombstone.reason.to_string(), "host_lost");
    assert_eq!(
        (tombstone.tenancy.as_str(), tombstone.source.as_ref()),
        ("1", Some(a))
    );
    assert!(
        tombstone.restore_spec.is_some(),
        "a kill is still answered from it"
    );
    let [paused, protected, arriving] = [paused, protected, arriving].map(|id| (id.clone(), id));
    assert!(matches!(
        anchor(h, &paused.0).await,
        SandboxAnchor::ArchivedAnchor(_)
    ));
    for id in [&protected.0, &arriving.0] {
        assert!(
            matches!(anchor(h, id).await, SandboxAnchor::ActiveAnchor(_)),
            "{id}"
        );
    }
    // Asked again it is as it was: a worker that died in between loses nothing.
    let again = cell.settled().await;
    assert_eq!((again.ended, again.waiting, again.settled), (0, 2, false));

    // The restore there is taken back, and the replica's objects turn out to be lost for good.
    let revert = json!({
        "command": "revert", "owner": node_json(a), "tenancy": "1", "operation_id": op(3).to_string()
    });
    put(h, &arriving.0, revert).await;
    h.write(|tx| {
        let key = [Sql::text(&replica)];
        let mut row = tx.get(Table::Artifacts, &key, Lock::Update)?.unwrap();
        row.set("state", Sql::text("purged"))?;
        tx.update(&row).map(drop)
    })
    .unwrap();
    let last = cell.settled().await;
    assert_eq!((last.ended, last.waiting, last.settled), (1, 0, true));
    assert!(matches!(
        anchor(h, &protected.0).await,
        SandboxAnchor::DeletedAnchor(_)
    ));
    assert_eq!(cell.unsettled().await, json!([]));
    assert_eq!(counts(&cell.retire(a).await), [0, 0, 0].map(|n| json!(n)));
}

/// Its guests are gone too, and its node says so of each.
#[tokio::test]
async fn an_incarnation_that_its_node_replaced_ends_nothing() {
    let cell = cell().await;
    let id = moved(&cell.h, 1, &cell.a, true).await;
    register(&cell.h, &node("node-a", 9), "tagaaaaa").await;
    let refused = cell.settle(&cell.a, None).await;
    refused.refused(409, "lifecycle_conflict");
    assert_eq!(cell.unsettled().await, json!([]));
    assert!(matches!(
        anchor(&cell.h, &id).await,
        SandboxAnchor::ActiveAnchor(_)
    ));
    let nobody = node("node-a", 77);
    cell.settle(&nobody, None).await.refused(404, "not_found");
}

#[tokio::test]
async fn only_the_tenure_s_holder_ends_the_sandboxes_of_a_lost_host() {
    let mut cell = cell().await;
    moved(&cell.h, 1, &cell.a, true).await;
    cell.retire(&cell.a.clone()).await;
    let fence = cell.fence.as_u64().unwrap();
    cell.fence = json!(fence + 1);
    let refused = cell.settle(&cell.a, None).await;
    refused.refused(409, "lifecycle_conflict");
    cell.fence = json!(fence);
    cell.h.clock.advance(300_000);
    let refused = cell.settle(&cell.a, None).await;
    refused.refused(409, "lifecycle_conflict");
}

/// A page is one transaction, and the pages together come to each anchor once, though what waits
/// stands between those that end.
#[tokio::test]
async fn the_pages_of_a_lost_host_come_to_every_sandbox() {
    let cell = cell().await;
    for n in 0..150 {
        moved(&cell.h, 100 + n, &cell.a, n % 3 != 0).await;
    }
    cell.retire(&cell.a).await;
    let (mut after, mut pages): (Option<String>, Vec<_>) = (None, Vec::new());
    loop {
        let answer = cell.settle(&cell.a, after.as_deref()).await;
        let page: RetiredRunsSettled = serde_json::from_value(answer.expect(200).clone()).unwrap();
        pages.push(page.ended + page.waiting);
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    assert_eq!(pages, [64, 64, 22]);
    let owner = Cond::Eq("owner_node", Sql::text("node-a"));
    let left = Select::from(Table::Anchors).when(owner);
    let left = cell.h.read(|tx| tx.pluck(&left, "pending")).unwrap();
    assert_eq!(left, vec![Sql::Int(1); 50], "each that was not confirmed");
}

/// A kept copy on a host that is gone is released by nobody.
#[tokio::test]
async fn what_ends_owes_nothing_to_a_node_that_is_gone() {
    let cell = cell().await;
    let (h, a) = (&cell.h, &cell.a);
    let paused = sandbox("tagaaaaa", 1);
    let commit = archived(h, &paused, a, 1).await;
    let owed = async || {
        let page = h.get("/internal/v1/node-notices", ADMIN).await;
        page.expect(200)["notices"].as_array().unwrap().len()
    };
    let expect = json!({"kind": "archived", "artifact_id": commit.artifact_id(), "tenancy": "0"});
    let kill = json!({
        "command": "delete", "expect": expect, "reason": "killed",
        "operation_id": op(9).to_string(), "source": null, "restore_spec": null, "expires_at": 0
    });
    cell.retire(a).await;
    put(h, &paused, kill.clone()).await;
    assert_eq!(owed().await, 0);
    // The same of a node that is there.
    let (b, other) = (node("node-b", 2), sandbox("tagbbbbb", 2));
    let commit = archived(h, &other, &b, 2).await;
    let mut kill = kill;
    kill["expect"]["artifact_id"] = json!(commit.artifact_id());
    put(h, &other, kill).await;
    assert_eq!(owed().await, 1);
}
