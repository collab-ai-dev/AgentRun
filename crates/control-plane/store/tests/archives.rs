//! The archive commit and its abandon: what a commit binds, what a repeat is answered, and what a
//! refused one leaves behind.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_cp_store::logic::network;
use agentrun_cp_store::schema::Table;
use agentrun_internal_api::boundary;
use serde_json::{Value, json};
use support::cell::*;
use support::*;

const COMMITS: &str = "/internal/v1/archives/commits";
const ABANDONMENTS: &str = "/internal/v1/archives/abandonments";

/// The most an attempt's deadline may lie ahead: a day, and what two clocks may differ by.
const HORIZON_MS: i64 = 86_400_000 + 600_000;

fn attempts(h: &Harness) -> i64 {
    h.read(|tx| tx.count(Table::ArchiveAttempts, &[])).unwrap()
}

/// Nothing of `commit` is stored: no anchor, no checkpoint and no settled attempt.
async fn nothing_of(cell: &Cell, commit: &Commit, what: &str) {
    assert_eq!(cell.anchor(&commit.sandbox_id).await, Value::Null, "{what}");
    let record = cell.record(&commit.artifact_id()).await;
    assert_eq!(record, Value::Null, "{what}");
    assert_eq!(attempts(cell), 0, "{what}");
}

#[tokio::test]
async fn a_commit_binds_its_checkpoint_to_the_pause_that_made_it() {
    let cell = Cell::new().await;
    let sb = sandbox(TAG_A, 1);
    cell.operation("pause", op(1), &sb).await;
    let mut commit = Commit::new(&sb, 0, 1);
    (commit.operation, commit.pause) = (Some(op(1)), op(1));
    assert_eq!(cell.commit(commit.body(&cell.a)).await, "committed");
    let record = cell.record(&commit.artifact_id()).await;
    assert_eq!(record["state"], "ready");
    assert_eq!(record["kind"], "snapshot");
    assert_eq!(record["refcount"], 1);
    assert_eq!(record["origin"], node_json(&cell.a));
    let bound = json!({
        "sandbox_id": sb, "tenancy": "0", "operation_id": op(1).to_string()
    });
    assert_eq!(record["recovery"], bound);
    // A collector that lists the origin takes none of its objects.
    let names = [
        digest(&format!("{sb}-0")),
        digest(&format!("object-{sb}-0")),
    ];
    assert_eq!(cell.reached("o1", &names).await, names);
    let anchor = cell.anchor(&sb).await;
    assert_eq!(anchor["state"], "archived");
    assert_eq!(anchor["tenancy"], "0");
    assert_eq!(anchor["source"], node_json(&cell.a));
    let pause = cell.operation_now(op(1)).await;
    assert_eq!(pause["status"], "completed");
    assert_eq!(pause["sandbox_progress"], "archive_committed");
}

#[tokio::test]
async fn an_archive_a_stranger_sends_writes_nothing() {
    let cell = Cell::new().await;
    let commit = Commit::new(&sandbox(TAG_A, 1), 0, 1);
    assert_eq!(cell.commit(commit.body(&cell.b)).await, "superseded");
    nothing_of(&cell, &commit, "another node's archive").await;
}

#[tokio::test]
async fn a_commit_sent_again_is_answered_whatever_happened_since() {
    let cell = Cell::new().await;
    let sb = sandbox(TAG_A, 1);
    let commit = cell.archived(&sb, 0, &cell.a).await;
    let archive = cell.anchor(&sb).await;
    cell.clock.set(commit.commit_not_after + 1);
    // Its answer was lost, and its node asks again after the deadline, also as a new attempt.
    let mut late = commit;
    assert_eq!(cell.commit(late.body(&cell.a)).await, "committed");
    late.attempt = op(70);
    assert_eq!(cell.commit(late.body(&cell.a)).await, "committed");
    assert_eq!(cell.anchor(&sb).await, archive);
    // By now the sandbox runs on another node. An answer that says anything else would make the
    // first node start it a second time.
    let id = late.artifact_id();
    let mut resumed = resume(&id, 0, &cell.b, 5);
    resumed["lease_until"] = json!(cell.clock_ms() + 60_000);
    cell.command(&sb, resumed).await.expect(200);
    cell.command(&sb, settle("confirm", &cell.b, 1, 5))
        .await
        .expect(200);
    assert_eq!(cell.held(&id).await, ("deleting".to_owned(), 0));
    let running = cell.anchor(&sb).await;
    assert_eq!(running["tenancy"], "1");
    assert_eq!(running["owner"], node_json(&cell.b));
    for attempt in [op(70), op(71)] {
        late.attempt = attempt;
        assert_eq!(cell.commit(late.body(&cell.a)).await, "committed");
        assert_eq!(cell.anchor(&sb).await, running);
        assert_eq!(cell.held(&id).await, ("deleting".to_owned(), 0));
    }
}

#[tokio::test]
async fn a_commit_is_in_time_up_to_its_deadline_and_no_longer() {
    let cell = Cell::new().await;
    let mut commit = Commit::new(&sandbox(TAG_A, 1), 0, 1);
    commit.commit_not_after = START_MS - 1;
    assert_eq!(cell.commit(commit.body(&cell.a)).await, "expired");
    nothing_of(&cell, &commit, "a late archive").await;
    commit.commit_not_after = START_MS;
    assert_eq!(cell.commit(commit.body(&cell.a)).await, "committed");
}

/// What could never be committed is told that its time is over like any other, so its node gives
/// the attempt up.
#[tokio::test]
async fn a_late_commit_is_expired_whoever_sends_it() {
    let cell = Cell::new().await;
    let mut commit = Commit::new(&sandbox(TAG_A, 1), 0, 1);
    commit.commit_not_after = START_MS - 1;
    assert_eq!(cell.commit(commit.body(&cell.b)).await, "expired");
    commit.operation = Some(op(9));
    assert_eq!(cell.commit(commit.body(&cell.a)).await, "expired");
    nothing_of(&cell, &commit, "a late archive").await;
}

/// Whoever asked for the pause polls its operation, and nobody else would tell it.
#[tokio::test]
async fn a_pause_whose_archive_is_refused_for_good_says_why_it_failed() {
    let cell = Cell::new().await;
    for (n, tenancy, dead, answer, why) in [
        (1, 3, false, "superseded", "moved on"),
        (2, 0, true, "deleted", "deleted"),
    ] {
        let sb = sandbox(TAG_A, n);
        cell.operation("pause", op(n), &sb).await;
        if dead {
            let kill = killed(absent(), 100);
            cell.command(&sb, kill).await.expect(200);
        }
        let before = cell.anchor(&sb).await;
        let mut commit = Commit::new(&sb, tenancy, n);
        commit.operation = Some(op(n));
        for _ in 0..2 {
            assert_eq!(cell.commit(commit.body(&cell.a)).await, answer);
            assert_eq!(cell.anchor(&sb).await, before);
            assert_eq!(cell.record(&commit.artifact_id()).await, Value::Null);
            let pause = cell.operation_now(op(n)).await;
            assert_eq!(pause["status"], "failed");
            assert_eq!(pause["error"]["code"], "operation_superseded");
            let message = pause["error"]["message"].as_str().unwrap();
            assert!(message.contains(why), "{message}");
        }
    }
}

#[tokio::test]
async fn a_new_attempt_commits_what_an_older_one_gave_up() {
    let cell = Cell::new().await;
    let sb = sandbox(TAG_A, 1);
    let mut commit = Commit::new(&sb, 0, 1);
    assert_eq!(cell.abandon(&commit, &cell.a).await, "abandoned");
    assert_eq!(cell.commit(commit.body(&cell.a)).await, "abandoned");
    assert_eq!(cell.anchor(&sb).await, Value::Null);
    assert_eq!(cell.abandon(&commit, &cell.a).await, "abandoned");
    commit.attempt = op(70);
    assert_eq!(cell.commit(commit.body(&cell.a)).await, "committed");
    assert_eq!(cell.abandon(&commit, &cell.a).await, "committed");
    // A node that lost every answer asks under an attempt nobody saw: the checkpoint is there.
    commit.attempt = op(71);
    assert_eq!(cell.abandon(&commit, &cell.a).await, "committed");
    assert_eq!(cell.anchor(&sb).await["state"], "archived");
}

#[tokio::test]
async fn a_settled_attempt_keeps_its_deadline_and_its_node() {
    let cell = Cell::new().await;
    let sb = sandbox(TAG_A, 1);
    let mut commit = Commit::new(&sb, 0, 1);
    assert_eq!(cell.abandon(&commit, &cell.a).await, "abandoned");
    let by_another = commit.abandon(&cell.b);
    cell.post(ABANDONMENTS, API, by_another)
        .await
        .refused(403, "forbidden");
    commit.commit_not_after += 3_600_000;
    for (path, body) in [
        (COMMITS, commit.body(&cell.a)),
        (ABANDONMENTS, commit.abandon(&cell.a)),
    ] {
        cell.post(path, API, body)
            .await
            .refused(409, "lifecycle_conflict");
    }
    assert_eq!(cell.anchor(&sb).await, Value::Null);
}

#[tokio::test]
async fn a_commit_binds_only_its_own_recovery_checkpoint() {
    let cell = Cell::new().await;
    let commit = Commit::new(&sandbox(TAG_A, 1), 0, 1);
    let sibling = Commit::new(&sandbox(TAG_A, 2), 0, 1);
    let artifact = |change: &dyn Fn(&mut Value)| {
        let mut body = commit.body(&cell.a);
        change(&mut body["commit"]["artifact"]);
        body
    };
    let some_id = template_artifact(TENANT, 7);
    for (what, body) in [
        (
            "an artifact of its tenant's",
            artifact(&|a| *a = archive_artifact(&some_id, commit.pause, "x")),
        ),
        (
            "a sibling's checkpoint",
            artifact(&|a| *a = archive_artifact(&sibling.artifact_id(), sibling.pause, "x")),
        ),
        (
            "another pause",
            artifact(&|a| a["pause_operation_id"] = json!(op(9).to_string())),
        ),
        (
            "a disk",
            artifact(&|a| with_manifest(a, |m| m["kind"] = json!("rootfs"))),
        ),
        (
            "a checkpoint made of another",
            artifact(&|a| {
                let parent = digest("parent").replace("sha256:", "");
                with_manifest(a, |m| m["parent"] = json!(parent));
            }),
        ),
    ] {
        let answer = cell.post(COMMITS, API, body).await;
        assert_eq!(answer.status.as_u16(), 400, "{what}: {:#}", answer.body);
        assert_eq!(answer.body["code"], "invalid_request", "{what}");
        nothing_of(&cell, &commit, what).await;
        nothing_of(&cell, &sibling, what).await;
    }
    assert_eq!(cell.commit(commit.body(&cell.a)).await, "committed");
}

#[tokio::test]
async fn a_commit_takes_no_artifact_that_is_there_already() {
    let cell = Cell::new().await;
    let sb = sandbox(TAG_A, 1);
    let commit = Commit::new(&sb, 0, 1);
    let staged = stage(&commit.artifact_id(), op(3), "snapshot");
    cell.post("/internal/v1/artifacts", ADMIN, staged)
        .await
        .expect(201);
    cell.post(COMMITS, API, commit.body(&cell.a))
        .await
        .refused(409, "lifecycle_conflict");
    assert_eq!(cell.anchor(&sb).await, Value::Null);
    assert_eq!(cell.record(&commit.artifact_id()).await["state"], "staging");
}

#[tokio::test]
async fn a_checkpoint_bound_to_another_run_settles_no_attempt() {
    let cell = Cell::new().await;
    let sb = sandbox(TAG_A, 1);
    let mut commit = cell.archived(&sb, 0, &cell.a).await;
    let id = commit.artifact_id();
    let bound = cell.record(&id).await["recovery"].clone();
    let changed = |field: &str, value: Value| {
        let mut binding = bound.clone();
        binding[field] = value;
        binding
    };
    commit.attempt = op(70);
    for binding in [
        changed("tenancy", json!("5")),
        changed("sandbox_id", json!(sandbox(TAG_A, 2))),
        Value::Null,
    ] {
        cell.damage(&id, |record| {
            record.recovery = serde_json::from_value(binding.clone()).unwrap();
        });
        for (path, body) in [
            (COMMITS, commit.body(&cell.a)),
            (ABANDONMENTS, commit.abandon(&cell.a)),
        ] {
            let answer = cell.post(path, API, body).await;
            assert_eq!(answer.status.as_u16(), 409, "{binding}: {:#}", answer.body);
        }
        assert_eq!(attempts(&cell), 1, "{binding}");
    }
    cell.damage(&id, |record| {
        record.recovery = serde_json::from_value(bound.clone()).unwrap();
    });
    assert_eq!(cell.commit(commit.body(&cell.a)).await, "committed");
}

#[tokio::test]
async fn an_attempt_is_settled_at_most_a_day_ahead() {
    let cell = Cell::new().await;
    let mut commit = Commit::new(&sandbox(TAG_A, 1), 0, 1);
    commit.commit_not_after = START_MS + HORIZON_MS + 1;
    for (path, body) in [
        (COMMITS, commit.body(&cell.a)),
        (ABANDONMENTS, commit.abandon(&cell.a)),
    ] {
        cell.post(path, API, body)
            .await
            .refused(400, "invalid_request");
    }
    nothing_of(&cell, &commit, "an attempt that would never go").await;
    commit.commit_not_after = START_MS + HORIZON_MS;
    assert_eq!(cell.commit(commit.body(&cell.a)).await, "committed");
    let mut given_up = Commit::new(&sandbox(TAG_A, 2), 0, 2);
    given_up.commit_not_after = START_MS + HORIZON_MS;
    assert_eq!(cell.abandon(&given_up, &cell.a).await, "abandoned");
}

#[tokio::test]
async fn a_tenant_deletes_its_snapshot_and_not_a_checkpoint_that_an_anchor_holds() {
    let cell = Cell::new().await;
    let commit = cell.archived(&sandbox(TAG_A, 1), 0, &cell.a).await;
    let snapshot = ready_startup(&cell, TENANT, 1).await;
    let delete = async |id: &str| {
        let path = format!("/internal/v1/artifacts/{id}?tenant_id={TENANT}");
        cell.delete(&path, API).await
    };
    let id = commit.artifact_id();
    delete(&id).await.refused(409, "lifecycle_conflict");
    assert_eq!(cell.held(&id).await, ("ready".to_owned(), 1));
    delete(&snapshot).await.expect(200);
    assert_eq!(cell.held(&snapshot).await.0, "deleting");
}

/// A resume on another node binds the policy by its digest alone.
#[tokio::test]
async fn an_inline_policy_is_kept_for_its_tenant_by_the_commit_that_needs_it() {
    let cell = Cell::new().await;
    let other = tenant(&cell, "globex").await;
    let [runs, sent] = ["10.0.0.0/8", "192.168.0.0/16"].map(policy_document);
    let digest_of = |document: &Value| {
        network::digest_of(&boundary::from_value(document.clone()).unwrap()).unwrap()
    };
    let read = async |tenant: &str, document: &Value| {
        let digest = digest_of(document);
        let path = format!("/internal/v1/tenants/{tenant}/network-policy-objects/{digest}");
        cell.get(&path, API).await
    };
    let commit = Commit::new(&sandbox(TAG_A, 1), 0, 1);
    let mut body = commit.body(&cell.a);
    let policy = &mut body["commit"]["restore_spec"]["effective_network"]["policy"];
    policy["inline_digest"] = json!(digest_of(&runs));
    // What was written of a commit that is refused goes with it.
    body["commit"]["network_policy_content"] = sent.clone();
    let path = "/internal/v1/archives/commits";
    let refused = cell.post(path, API, body.clone()).await;
    refused.refused(400, "invalid_request");
    for document in [&runs, &sent] {
        read(TENANT, document).await.refused(404, "not_found");
    }
    body["commit"]["network_policy_content"] = runs.clone();
    assert_eq!(cell.commit(body).await, "committed");
    assert_eq!(read(TENANT, &runs).await.expect(200), &runs);
    read(&other, &runs).await.refused(404, "not_found");
    let named = cell.read(|tx| tx.count(Table::NetworkPolicyVersions, &[]));
    assert_eq!(named.unwrap(), 0, "it has no name");
}
