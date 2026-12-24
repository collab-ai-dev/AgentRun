//! What a node's commit may touch: the operation it names is its own, or nothing is written.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use serde_json::{Value, json};
use support::*;

const COMMITS: &str = "/internal/v1/archives/commits";
const HANDOFFS: &str = "/internal/v1/archives/handoffs";

async fn operation(h: &Harness, id: agentrun_identity::Uuid) -> Value {
    h.get(&format!("/internal/v1/operations/{id}"), API)
        .await
        .expect(200)
        .clone()
}

/// The sandbox's anchor, null where it has none.
async fn anchor(h: &Harness, sandbox_id: &str) -> Value {
    let answer = h
        .get(&format!("/internal/v1/anchors/{sandbox_id}"), API)
        .await;
    match answer.status.as_u16() {
        404 => Value::Null,
        _ => answer.expect(200).clone(),
    }
}

#[tokio::test]
async fn a_commit_ends_only_the_pause_of_its_own_sandbox() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let sb = sandbox("tagaaaaa", 1);
    // Another tenant's fork, another sandbox's pause, and a fork of the sandbox itself.
    let fork = create_operation(op(1), "tenant02", "fork", "f");
    let mut pause = create_operation(op(2), TENANT, "pause", "p");
    pause["kind"] = json!("pause");
    pause["sandbox_id"] = json!(sandbox("tagaaaaa", 2));
    let mut own_fork = create_operation(op(3), TENANT, "own", "o");
    own_fork["sandbox_id"] = json!(sb);
    for create in [fork, pause, own_fork] {
        h.post("/internal/v1/operations", API, create)
            .await
            .expect(201);
    }
    let before = anchor(&h, &sb).await;
    for other in [op(1), op(2), op(3)] {
        let mut commit = Commit::new(&sb, 0, 1);
        commit.operation = Some(other);
        // The repeat of a refused commit is refused the same way.
        for _ in 0..2 {
            h.post(COMMITS, API, commit.body(&a))
                .await
                .refused(400, "invalid_request");
        }
        assert_eq!(operation(&h, other).await["status"], "accepted");
        assert_eq!(anchor(&h, &sb).await, before);
    }
    // An operation that ended long ago and was dropped does not hold the sandbox's data back.
    let mut commit = Commit::new(&sb, 0, 1);
    commit.operation = Some(op(9));
    let answer = h.post(COMMITS, API, commit.body(&a)).await;
    assert_eq!(answer.expect(200)["outcome"], "committed");
    assert_eq!(anchor(&h, &sb).await["state"], "archived");
}

#[tokio::test]
async fn a_handoff_moves_its_sandbox_only_where_its_migration_says() {
    let h = Harness::new();
    let (a, b, c) = (node("node-a", 1), node("node-b", 2), node("node-c", 3));
    register(&h, &a, "tagaaaaa").await;
    register(&h, &b, "tagbbbbb").await;
    register(&h, &c, "tagccccc").await;
    let sb = sandbox("tagaaaaa", 1);
    let other = sandbox("tagaaaaa", 2);
    for (n, sandbox_id) in [(40, &sb), (41, &other)] {
        h.post(
            "/internal/v1/operations",
            API,
            create_migration(op(n), sandbox_id, &b),
        )
        .await
        .expect(201);
    }
    let commit = Commit::new(&sb, 0, 1);
    let own = handoff_body(&commit, &a, &b, op(40));
    let changed = |path: &str, value: Value| {
        let mut body = own.clone();
        *body["request"].pointer_mut(path).unwrap() = value;
        body
    };
    let refused = [
        ("another target", handoff_body(&commit, &a, &c, op(40))),
        ("another sandbox", handoff_body(&commit, &a, &b, op(41))),
        (
            "a commit's own operation",
            changed("/commit/operation_id", json!(op(40).to_string())),
        ),
        (
            "a window within the lease",
            changed("/handoff/retry_window_secs", json!(120)),
        ),
        (
            "a stranger as a holder",
            changed("/peers/holders", json!([node_json(&a), node_json(&c)])),
        ),
    ];
    let before = anchor(&h, &sb).await;
    for (what, body) in refused {
        let answer = h.post(HANDOFFS, API, body).await;
        assert_eq!(answer.status.as_u16(), 400, "{what}: {:#}", answer.body);
        assert_eq!(anchor(&h, &sb).await, before, "{what}");
        assert_eq!(operation(&h, op(40)).await["status"], "accepted", "{what}");
    }
    let answer = h.post(HANDOFFS, API, own).await;
    assert_eq!(answer.expect(200)["outcome"], "committed");
}
