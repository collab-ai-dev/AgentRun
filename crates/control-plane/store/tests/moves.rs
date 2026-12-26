//! Where a sandbox may run next, and what each step lets go: replica rounds, resumes, kills, and
//! the notices they owe.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use serde_json::{Value, json};
use support::cell::*;
use support::*;

const RELEASES: &str = "/internal/v1/replicas/releases";
const PENDING: &str = "/internal/v1/anchors/pending";
const PRUNE: &str = "/internal/v1/anchors/prune";

fn ready() -> (String, u64) {
    ("ready".to_owned(), 1)
}

fn let_go() -> (String, u64) {
    ("deleting".to_owned(), 0)
}

#[tokio::test]
async fn the_first_replica_round_anchors_a_sandbox_that_never_moved() {
    let cell = Cell::new().await;
    let sb = sandbox(TAG_A, 1);
    cell.clock.set(START_MS + 12_345);
    let (artifact, body) = round(&sb, 0, &cell.a, 1);
    assert_eq!(cell.replicate(body).await, "committed");
    let anchor = cell.anchor(&sb).await;
    assert_eq!(anchor["state"], "active");
    assert_eq!(anchor["owner"], node_json(&cell.a));
    assert_eq!(anchor["tenancy"], "0");
    assert_eq!(anchor["pending"], Value::Null);
    assert_eq!(anchor["replica"]["artifact_id"], json!(artifact));
    assert_eq!(anchor["replica"]["round"], 1);
    assert_eq!(anchor["replica"]["committed_at"], START_MS + 12_345);
    assert_eq!(cell.held(&artifact).await, ready());
    assert_eq!(cell.replicated(&cell.a).await, [sb]);
}

#[tokio::test]
async fn a_replica_round_lets_the_round_before_it_go() {
    let cell = Cell::new().await;
    let sb = sandbox(TAG_A, 1);
    let rounds: Vec<_> = (1..=3).map(|n| round(&sb, 0, &cell.a, n)).collect();
    for (_, body) in &rounds[1..] {
        assert_eq!(cell.replicate(body.clone()).await, "committed");
    }
    assert_eq!(cell.held(&rounds[1].0).await, let_go());
    assert_eq!(cell.held(&rounds[2].0).await, ready());
    // The owner made both and drops its own copy.
    assert_eq!(cell.owed().await, []);
    let held = cell.anchor(&sb).await;
    assert_eq!(cell.replicate(rounds[2].1.clone()).await, "committed");
    // A round that comes after a later one is no replica, and leaves no record.
    assert_eq!(cell.replicate(rounds[0].1.clone()).await, "stale");
    assert_eq!(cell.record(&rounds[0].0).await, Value::Null);
    assert_eq!(cell.anchor(&sb).await, held);
}

#[tokio::test]
async fn a_replica_a_stranger_sends_writes_nothing() {
    let cell = Cell::new().await;
    let sb = sandbox(TAG_A, 1);
    let (artifact, body) = round(&sb, 0, &cell.b, 1);
    assert_eq!(cell.replicate(body).await, "superseded");
    assert_eq!(cell.anchor(&sb).await, Value::Null);
    assert_eq!(cell.record(&artifact).await, Value::Null);
}

#[tokio::test]
async fn a_replica_restores_once_its_owner_s_incarnation_is_withdrawn() {
    let cell = Cell::new().await;
    let sb = sandbox(TAG_A, 1);
    let (artifact, body) = round(&sb, 0, &cell.a, 1);
    assert_eq!(cell.replicate(body).await, "committed");
    let restore = resume_replica(&artifact, &cell.a, &cell.b, 5);
    cell.command(&sb, restore.clone())
        .await
        .refused(409, "anchor_superseded");
    let newer = node("node-a", 11);
    register(&cell, &newer, TAG_A).await;
    let answer = cell.command(&sb, restore).await;
    let restoring = &answer.expect(200)["anchor"];
    assert_eq!(restoring["tenancy"], "1");
    assert_eq!(restoring["owner"], node_json(&cell.b));
    assert_eq!(restoring["replica"], Value::Null);
    assert_eq!(restoring["pending"]["artifact_id"], json!(artifact));
    assert_eq!(restoring["pending"]["source"], node_json(&cell.a));
    // The only checkpoint of the sandbox: what it is held for changes, and it is held throughout.
    assert_eq!(cell.held(&artifact).await, ready());
    for incarnation in [&cell.a, &newer] {
        assert!(cell.replicated(incarnation).await.is_empty());
    }
    let (late, body) = round(&sb, 0, &cell.a, 2);
    assert_eq!(cell.replicate(body).await, "superseded");
    assert_eq!(cell.record(&late).await, Value::Null);
    let (early, body) = round(&sb, 1, &cell.b, 1);
    assert_eq!(cell.replicate(body).await, "pending");
    assert_eq!(cell.record(&early).await, Value::Null);
    let answer = cell.command(&sb, settle("revert", &cell.b, 1, 5)).await;
    let archive = &answer.expect(200)["anchor"];
    assert_eq!(archive["state"], "archived");
    assert_eq!(archive["artifact_id"], json!(artifact));
    assert_eq!(archive["source"], node_json(&cell.a));
    assert_eq!(cell.held(&artifact).await, ready());
}

#[tokio::test]
async fn only_the_owner_s_release_removes_the_anchor_its_replica_made() {
    let cell = Cell::new().await;
    let sb = sandbox(TAG_A, 1);
    let (artifact, body) = round(&sb, 0, &cell.a, 1);
    assert_eq!(cell.replicate(body).await, "committed");
    let held = cell.anchor(&sb).await;
    let release = async |caller: &agentrun_internal_api::models::NodeInstanceKey| {
        let body = json!({
            "caller": node_json(caller), "release": {"sandbox_id": sb, "tenancy": "0"}
        });
        outcome(&cell.post(RELEASES, API, body).await)
    };
    assert_eq!(release(&cell.b).await, "superseded");
    assert_eq!(cell.anchor(&sb).await, held);
    assert_eq!(cell.held(&artifact).await, ready());
    for _ in 0..2 {
        assert_eq!(release(&cell.a).await, "released");
        assert_eq!(cell.anchor(&sb).await, Value::Null);
        assert_eq!(cell.held(&artifact).await, let_go());
        assert!(cell.replicated(&cell.a).await.is_empty());
    }
}

#[tokio::test]
async fn an_archive_is_held_until_its_restore_is_confirmed() {
    let cell = Cell::new().await;
    let sb = sandbox(TAG_A, 1);
    let commit = cell.archived(&sb, 0, &cell.a).await;
    let id = commit.artifact_id();
    let now = START_MS + 21_999;
    cell.clock.set(now);
    let first = resume(&id, 0, &cell.b, 5);
    let answer = cell.command(&sb, first.clone()).await;
    let pending = answer.expect(200)["anchor"].clone();
    assert_eq!(pending["tenancy"], "1");
    assert_eq!(pending["pending"]["assigned_at"], now);
    assert_eq!(cell.held(&id).await, ready());
    // How long a restore may take counts from when it was given: a repeat gives no new time.
    cell.clock.advance(18_000);
    let answer = cell.command(&sb, first).await;
    assert_eq!(answer.expect(200)["anchor"], pending);
    assert_eq!(answer.body["replaced"], Value::Null);
    assert_eq!(cell.anchor(&sb).await, pending);
    cell.command(&sb, resume(&id, 0, &cell.c, 6))
        .await
        .refused(409, "anchor_superseded");

    let answer = cell.command(&sb, settle("revert", &cell.b, 1, 5)).await;
    let reverted = &answer.expect(200)["anchor"];
    assert_eq!(reverted["state"], "archived");
    assert_eq!(reverted["tenancy"], "1");
    assert_eq!(reverted["reverted_owner"], node_json(&cell.b));
    assert_eq!(cell.held(&id).await, ready());
    assert!(cell.pending().await.is_empty());

    let answer = cell.command(&sb, resume(&id, 1, &cell.a, 7)).await;
    assert_eq!(answer.expect(200)["anchor"]["tenancy"], "2");
    assert_eq!(cell.pending().await, std::slice::from_ref(&sb));
    assert_eq!(cell.held(&id).await, ready());
    let confirm = settle("confirm", &cell.a, 2, 7);
    cell.command(&sb, confirm).await.expect(200);
    assert_eq!(cell.held(&id).await, let_go());
    assert!(cell.pending().await.is_empty());
    let kill = killed(active(&cell.a, 2), 8);
    cell.command(&sb, kill).await.expect(200);
    cell.command(&sb, resume(&id, 2, &cell.b, 9))
        .await
        .refused(410, "gone");
}

/// The node that archived a sandbox keeps the disk it archived. It is told to drop that copy once
/// the sandbox runs elsewhere, and never while the sandbox runs from it.
#[tokio::test]
async fn a_node_is_told_to_drop_its_copy_unless_the_sandbox_runs_from_it() {
    let cell = Cell::new().await;
    for (n, target, owed) in [(1, &cell.b, true), (2, &cell.a, false)] {
        let sb = sandbox(TAG_A, n);
        let id = cell.archived(&sb, 0, &cell.a).await.artifact_id();
        assert_eq!(cell.owed().await, []);
        let command = resume(&id, 0, target, 10 + n);
        cell.command(&sb, command).await.expect(200);
        assert_eq!(cell.owed().await, [], "the restore still reads it");
        let command = settle("confirm", target, 1, 10 + n);
        cell.command(&sb, command).await.expect(200);
        let told = (id, "node-a".to_owned());
        let expected = if owed { vec![told] } else { Vec::new() };
        assert_eq!(cell.owed().await, expected, "{target:?}");
        cell.write(|tx| tx.delete_where(agentrun_cp_store::schema::Table::NodeNotices, &[]))
            .unwrap();
    }
}

#[tokio::test]
async fn a_kill_of_an_archived_sandbox_is_owed_to_its_node_until_it_answers() {
    let cell = Cell::new().await;
    let sb = sandbox(TAG_A, 1);
    let commit = cell.archived(&sb, 0, &cell.a).await;
    cell.clock.set(START_MS + 77);
    let kill = killed(archived(&commit), 3);
    for _ in 0..2 {
        cell.command(&sb, kill.clone()).await.expect(200);
    }
    let page = cell.get("/internal/v1/node-notices", ADMIN).await;
    let notices = page.expect(200)["notices"].as_array().unwrap().clone();
    assert_eq!(notices.len(), 1);
    let release = json!({
        "kind": "release_kept_copy", "subject": commit.artifact_id(), "node_id": "node-a",
        "instance_uid": null, "tenant_id": TENANT
    });
    assert_eq!(notices[0]["notice"], release);
    assert_eq!(notices[0]["created_at"], START_MS + 77);
    let answer = format!(
        "/internal/v1/node-notices/{}?kind=release_kept_copy&subject={}&node_id=node-a",
        notices[0]["notice_id"],
        commit.artifact_id()
    );
    for _ in 0..2 {
        cell.delete(&answer, ADMIN).await.expect(204);
        assert_eq!(cell.owed().await, []);
    }
}

#[tokio::test]
async fn anchors_are_read_a_page_at_a_time_in_the_order_of_their_ids() {
    let cell = Cell::new().await;
    let page = async |path: String, after: Option<&str>| {
        let after = after.map_or(String::new(), |after| format!("&after={after}"));
        let token = if path.contains("archived") {
            API
        } else {
            ADMIN
        };
        let answer = cell.get(&format!("{path}limit=2{after}"), token).await;
        let page = answer.expect(200);
        (sandboxes(page), page["next"].clone())
    };
    // Three of each kind, written in no order.
    let of = |first: u128| [2, 0, 1].map(|n| sandbox(TAG_A, first + n));
    let (pending, archives, replicas) = (of(10), of(20), of(30));
    for (n, sb) in (10..).zip(&pending) {
        let id = cell.archived(sb, 0, &cell.a).await.artifact_id();
        let command = resume(&id, 0, &cell.b, n);
        cell.command(sb, command).await.expect(200);
    }
    for sb in &archives {
        cell.archived(sb, 0, &cell.a).await;
    }
    for sb in &replicas {
        let (_, body) = round(sb, 0, &cell.a, 1);
        assert_eq!(cell.replicate(body).await, "committed");
    }
    let owner = format!("node_id=node-a&instance_uid={}", cell.a.instance_uid);
    for (path, mut expected) in [
        (format!("{PENDING}?"), pending),
        (
            format!("/internal/v1/anchors/archived?tenant_id={TENANT}&"),
            archives,
        ),
        (
            format!("/internal/v1/anchors/replicated?{owner}&"),
            replicas,
        ),
    ] {
        expected.sort();
        let (first, next) = page(path.clone(), None).await;
        assert_eq!(first, expected[..2], "{path}");
        assert_eq!(next, json!(expected[1]), "{path}");
        let (second, next) = page(path.clone(), Some(&expected[1])).await;
        assert_eq!((second.as_slice(), next), (&expected[2..], Value::Null));
        let (none, next) = page(path.clone(), Some(&expected[2])).await;
        assert_eq!((none, next), (Vec::new(), Value::Null), "{path}");
    }
}

#[tokio::test]
async fn only_archived_sandboxes_count_and_only_named_ones_are_answered() {
    let cell = Cell::new().await;
    let archives: Vec<_> = (1..=3).map(|n| sandbox(TAG_A, n)).collect();
    for sb in &archives {
        cell.archived(sb, 0, &cell.a).await;
    }
    let of_other = |n: u128| sandbox(TAG_A, n).replace(TENANT, "tenant02");
    let (ended, running) = (of_other(4), of_other(5));
    let kill = killed(absent(), 1);
    cell.command(&ended, kill).await.expect(200);
    let (_, body) = round(&running, 0, &cell.a, 1);
    assert_eq!(cell.replicate(body).await, "committed");
    let counts = cell.get("/internal/v1/anchors/archived-counts", ADMIN);
    assert_eq!(
        counts.await.expect(200)["tenants"],
        json!([{"tenant_id": TENANT, "archived": 3}])
    );
    let states = async |ids: Vec<String>| {
        let path = "/internal/v1/anchors/states";
        let body = json!({"sandbox_ids": ids});
        cell.post(path, ADMIN, body).await
    };
    let named = vec![archives[0].clone(), ended.clone(), running, of_other(6)];
    assert_eq!(
        states(named).await.expect(200),
        &json!({"archived": [archives[0]], "ended": [ended]})
    );
    let many = |n: u128| (0..n).map(|n| sandbox(TAG_A, 1_000 + n)).collect();
    states(many(1_024)).await.expect(200);
    states(many(1_025)).await.refused(400, "invalid_request");
}

#[tokio::test]
async fn a_prune_drops_the_oldest_tombstones_first_and_keeps_the_young() {
    const DAY_MS: i64 = 86_400_000;
    let cell = Cell::new().await;
    let sandboxes: Vec<_> = (1..=4).map(|n| sandbox(TAG_A, n)).collect();
    // Written out of the order of their IDs.
    for (n, at) in [(2, 0), (0, 1_000), (1, 2_000), (3, DAY_MS)] {
        cell.clock.set(START_MS + at);
        let kill = killed(absent(), 10 + n as u128);
        cell.command(&sandboxes[n], kill).await.expect(200);
    }
    cell.clock.set(START_MS + DAY_MS + 10_000);
    let prune = |retention: i64| json!({"retention_secs": retention, "limit": 2});
    let left = async || {
        let mut left = Vec::new();
        for (n, sb) in sandboxes.iter().enumerate() {
            if cell.anchor(sb).await != Value::Null {
                left.push(n);
            }
        }
        left
    };
    cell.post(PRUNE, ADMIN, prune(3_600))
        .await
        .refused(400, "invalid_request");
    for (dropped, expected) in [(2, vec![1, 3]), (1, vec![3]), (0, vec![3])] {
        let answer = cell.post(PRUNE, ADMIN, prune(86_400)).await;
        assert_eq!(answer.expect(200)["pruned"], dropped);
        assert_eq!(left().await, expected);
    }
}

/// A caller asks again, gives up or reads the anchor by the code alone.
#[tokio::test]
async fn a_kill_says_whether_there_was_anything_to_kill() {
    let cell = Cell::new().await;
    let [gone, other] = [1, 2].map(|n| sandbox(TAG_A, n));
    let first = cell.command(&gone, killed(absent(), 1)).await;
    let first = first.expect(200).clone();
    assert_eq!(first["replaced"], Value::Null);
    assert_eq!(cell.anchor(&gone).await["state"], "deleted");
    let never_had = archived(&Commit::new(&other, 0, 9));
    for (sandbox, expect, status, code) in [
        (&gone, absent(), 410, "gone"),
        (&other, never_had, 409, "anchor_superseded"),
    ] {
        let refused = cell.command(sandbox, killed(expect, 2)).await;
        refused.refused(status, code);
        assert_eq!(refused.body["retryable"], false, "{code}");
    }
    assert_eq!(cell.anchor(&other).await, Value::Null);
}
