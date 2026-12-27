#![allow(clippy::unwrap_used, clippy::expect_used)]

//! What a call costs beside a database in another zone: its statements, each a round trip, and
//! never more of them for a call that names more.

mod support;

use agentrun_cp_store::backend::Tx;
use agentrun_cp_store::error::Result;
use agentrun_cp_store::logic::{
    Limits, anchors, archives, condemnations, nodes, operations, templates, tenures,
};
use agentrun_internal_api::models::{CondemnationRecordRequest, ReapLeaseClaim};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use support::*;

fn typed<T: DeserializeOwned>(body: Value) -> T {
    serde_json::from_value(body).unwrap()
}

/// The statements of one write that is taken.
fn cost<T: Send>(h: &Harness, call: impl Fn(&mut dyn Tx) -> Result<T> + Sync) -> u64 {
    h.write(|tx| {
        call(tx)?;
        Ok(tx.statements())
    })
    .unwrap()
}

#[tokio::test]
async fn a_call_of_a_sandbox_s_life_costs_a_bounded_number_of_statements() {
    let h = Harness::new();
    let (a, b) = (node("node-a", 1), node("node-b", 2));
    let mut costs: Vec<(&str, u64, u64)> = Vec::new();
    let record = |n: &_, tag: &str| typed(node_record(n, tag));
    let (first, second) = (record(&a, "tagaaaaa"), record(&b, "tagbbbbb"));
    let registered = cost(&h, |tx| nodes::register(tx, &first));
    h.write(|tx| nodes::register(tx, &second)).unwrap();
    costs.push(("a registration", registered, 7));

    let sb = sandbox("tagaaaaa", 1);
    let mut pause = operation_of("pause", op(1), TENANT, "k1", "p");
    pause["sandbox_id"] = json!(sb);
    let pause = typed(pause);
    let created = cost(&h, |tx| operations::create(tx, &pause, &Limits::default()));
    costs.push(("an operation", created, 5));

    let mut commit = Commit::new(&sb, 0, 1);
    (commit.operation, commit.pause) = (Some(op(1)), op(1));
    let archive = typed(commit.body(&a));
    let committed = cost(&h, |tx| archives::commit(tx, &archive));
    costs.push(("an archive", committed, 23));

    let resume = typed(json!({
        "command": "resume", "expect_artifact_id": commit.artifact_id(), "expect_tenancy": "0",
        "target": node_json(&b), "operation_id": op(2).to_string(),
        "lease_until": START_MS + 900_000
    }));
    costs.push(("a resume", cost(&h, |tx| anchors::put(tx, &sb, &resume)), 5));
    let confirm = typed(json!({
        "command": "confirm", "owner": node_json(&b), "tenancy": "1",
        "operation_id": op(2).to_string()
    }));
    costs.push((
        "a confirm",
        cost(&h, |tx| anchors::put(tx, &sb, &confirm)),
        13,
    ));
    let kill = typed(json!({
        "command": "delete",
        "expect": {"kind": "active", "owner": node_json(&b), "tenancy": "1"},
        "reason": "killed", "operation_id": op(3).to_string(), "source": null,
        "restore_spec": null, "expires_at": 0
    }));
    costs.push(("a kill", cost(&h, |tx| anchors::put(tx, &sb, &kill)), 5));

    let t = tenant(&h, "acme").await;
    let template = typed(registration(&t, "base", &template_artifact(&t, 1), "o1"));
    let registered = cost(&h, |tx| templates::register(tx, &template));
    costs.push(("a template", registered, 21));

    let over: Vec<_> = costs
        .iter()
        .filter(|(_, cost, bound)| cost > bound)
        .collect();
    assert!(over.is_empty(), "{over:?} of {costs:?}");
    println!("{costs:?}");
}

/// A round of the default size waits for some dozens of round trips and not for one of each
/// object.
#[tokio::test]
async fn a_collection_costs_statements_by_the_thousand_objects() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let claim = ReapLeaseClaim::new("c1".to_owned(), 300);
    let fence = h
        .write(|tx| tenures::claim(tx, "collector:o1", &claim))
        .unwrap()
        .fence;
    let run = |listed_at: i64, n: usize| {
        let names: Vec<String> = (0..n)
            .map(|i| digest(&format!("{listed_at}-{i}")))
            .collect();
        let keys: Vec<String> = names.iter().map(|name| format!("blobs/{name}")).collect();
        let candidates = names.iter().zip(&keys);
        let candidates: Vec<Value> = candidates
            .map(|(name, key)| json!({"key": key, "copies": [copy(name)]}))
            .collect();
        let record: CondemnationRecordRequest = typed(json!({
            "holder": "c1", "fence": fence, "mode": "enforce", "listed_at": listed_at,
            "candidates": candidates
        }));
        let (id, recorded) = h
            .write(|tx| {
                let c = condemnations::record(tx, "o1", &record)?;
                assert_eq!(c.candidates.len(), n);
                Ok((c.condemnation_id, tx.statements()))
            })
            .unwrap();
        let id = i64::try_from(id).unwrap();
        // The node claims every second one.
        let claimed: Vec<&String> = keys.iter().step_by(2).collect();
        let decision = typed(json!({
            "holder": "c1", "fence": fence, "acknowledged": [node_json(&a)], "claimed": claimed
        }));
        let decided = cost(&h, |tx| condemnations::decide(tx, "o1", id, &decision));
        let purge = typed(json!({"holder": "c1", "fence": fence, "deleted": true}));
        let purged = cost(&h, |tx| condemnations::purge(tx, "o1", id, &purge));
        [recorded, decided, purged]
    };
    let (few, many) = (run(1, 100), run(2, 10_000));
    for (few, many) in few.iter().zip(many) {
        assert!(
            many <= few + 60,
            "{few} statements for 100 objects, {many} for 10,000"
        );
    }
}
