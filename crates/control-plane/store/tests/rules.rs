#![allow(clippy::unwrap_used, clippy::expect_used)]

//! What the store checks itself, whoever asks: a caller that is wrong, or that acts on what it read
//! too long ago, changes nothing it may not.

mod support;

use agentrun_cp_store::anchor::{self, Command};
use agentrun_cp_store::backend::{Cond, Lock, Value as Cell};
use agentrun_cp_store::logic::{
    anchors, artifacts, evacuations, network, nodes, notices, operations, retention,
};
use agentrun_cp_store::schema::Table;
use agentrun_cp_store::{Refusal, StoreError, logic};
use agentrun_identity::ArtifactPurpose;
use agentrun_internal_api::boundary;
use agentrun_internal_api::models::{
    AnchorCommand, AnchorPruneRequest, EvacuationProgress, NodeBootRegistered, NodeInstanceKey,
    NodeNoticeKind, NodeNoticeRequest, NodePublishStartup, NodeStart, NodeTemplatePrepareRequest,
    OperationCreateRequest, OperationKind, PublishedStartupPlan, RequestedCompletion, ResumeMode,
    TemplatePublishPlan,
};
use serde_json::{Value, json};
use support::*;

const OPERATIONS: &str = "/internal/v1/operations";

async fn archived(h: &Harness, commit: &Commit, owner: &NodeInstanceKey) -> Value {
    let reply = h
        .post("/internal/v1/archives/commits", API, commit.body(owner))
        .await;
    reply.expect(200)["outcome"].clone()
}

async fn operation(h: &Harness, id: agentrun_identity::Uuid) -> Value {
    h.get(&format!("{OPERATIONS}/{id}"), API)
        .await
        .expect(200)
        .clone()
}

fn put(h: &Harness, sandbox_id: &str, command: Value) -> Result<(), String> {
    let command: AnchorCommand = boundary::from_value(command).unwrap();
    h.write(|tx| anchors::put(tx, sandbox_id, &command))
        .map(drop)
        .map_err(|e| e.to_string())
}

// ---- a lost node's evidence

#[tokio::test]
async fn a_lost_node_s_evidence_deletes_its_own_expired_sandbox_alone() {
    let h = Harness::new();
    let (a, b) = (node("node-a", 1), node("node-b", 2));
    register(&h, &a, "tagaaaaa").await;
    register(&h, &b, "tagbbbbb").await;
    let lease = json!({"holder": "w", "lease_ttl_secs": 300});
    h.put("/internal/v1/reap-leases/cell", ADMIN, lease)
        .await
        .expect(200);
    let contact = |n: &NodeInstanceKey| {
        let key = logic::node_key(n);
        h.read(|tx| tx.get(Table::Nodes, &key, Lock::None))
            .unwrap()
            .unwrap()
            .int("last_contact_at")
            .unwrap()
    };
    let reap = |of: &NodeInstanceKey, expect: Value, reason: &str, expires_at: i64| {
        json!({
            "command": "delete", "expect": expect, "reason": reason,
            "operation_id": op(3).to_string(), "source": null, "restore_spec": null,
            "expires_at": expires_at,
            "node_fence": {
                "instance": node_json(of),
                "probe": {"probed_at": START_MS, "outcome": "unreachable"},
                "last_contact_at": contact(of), "cell_id": "cell", "reap_fence": 1
            }
        })
    };
    let absent = || json!({"kind": "absent"});
    let own = sandbox("tagaaaaa", 1);
    for (what, sandbox_id, command) in [
        (
            "another node's",
            sandbox("tagbbbbb", 1),
            reap(&a, absent(), "expired", START_MS),
        ),
        (
            "early",
            own.clone(),
            reap(&a, absent(), "expired", START_MS + 1_000),
        ),
        (
            "without a deadline",
            own.clone(),
            reap(&a, absent(), "expired", i64::MAX),
        ),
        (
            "a kill",
            own.clone(),
            reap(&a, absent(), "killed", START_MS),
        ),
    ] {
        put(&h, &sandbox_id, command).expect_err(what);
        let left = h.read(|tx| anchors::load(tx, &sandbox_id, Lock::None));
        assert!(left.unwrap().is_none(), "{what}");
    }
    put(&h, &own, reap(&a, absent(), "expired", START_MS - 1)).unwrap();

    // One that moved to b: a's evidence is about a run that is no more, and the deadline is the
    // anchor's.
    let moved = sandbox("tagaaaaa", 2);
    let commit = Commit::new(&moved, 0, 2);
    archived(&h, &commit, &a).await;
    let resume = json!({
        "command": "resume", "expect_artifact_id": commit.artifact_id(), "expect_tenancy": "0",
        "target": node_json(&b), "operation_id": op(9).to_string(),
        "lease_until": START_MS + 60_000
    });
    put(&h, &moved, resume).unwrap();
    let held =
        |of: &NodeInstanceKey| json!({"kind": "active", "owner": node_json(of), "tenancy": "1"});
    put(&h, &moved, reap(&a, held(&b), "expired", START_MS)).expect_err("another node's");
    put(&h, &moved, reap(&b, held(&b), "expired", START_MS)).expect_err("early by the anchor");
}

// ---- what an anchor may hold

#[tokio::test]
async fn an_anchor_holds_only_a_ready_checkpoint_of_its_own_sandbox() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let of = Commit::new(&sandbox("tagaaaaa", 1), 0, 1);
    archived(&h, &of, &a).await;
    let id = of.artifact_id();
    let whole = h
        .read(|tx| artifacts::load(tx, &id, Lock::None, false))
        .unwrap()
        .unwrap();
    // Another sandbox's archive would name it, and so would the same sandbox's once it is broken.
    let archive = |sb: &str, tenancy: i64, artifact: &artifacts::Artifact| {
        let command = Command::Archive(anchor::Archive {
            caller: a.clone(),
            tenancy,
            artifact_id: id.clone(),
            manifest_digest: whole.record.manifest_digest.clone().unwrap(),
            resume_mode: ResumeMode::MemoryRestore,
            restore_spec: boundary::from_value(restore_spec()).unwrap(),
            expires_at: START_MS + 1_000,
        });
        h.write(|tx| {
            artifacts::save(tx, &mut artifact.clone(), false)?;
            tx.delete_where(Table::ArtifactRefs, &[])?;
            tx.delete_where(Table::Anchors, &[])?;
            let caller = anchors::Caller { node: Some(&a) };
            anchors::execute_on(tx, sb, None, &command, caller).map(|done| assert!(done.is_ok()))
        })
    };
    let own = of.sandbox_id.as_str();
    archive(own, 0, &whole).unwrap();
    let broken = |change: &dyn Fn(&mut artifacts::Artifact)| {
        let mut artifact = whole.clone();
        change(&mut artifact);
        artifact
    };
    let cases = [
        broken(&|x| x.state = "deleting".to_owned()),
        broken(&|x| x.record.tenant_id = "tenant02".to_owned()),
        broken(&|x| x.record.recovery = None),
        broken(&|x| x.record.manifest_digest = Some(digest("other"))),
        broken(&|x| x.record.recovery.as_mut().unwrap().tenancy = "1".to_owned()),
    ];
    for artifact in &cases {
        let refused = archive(own, 0, artifact).unwrap_err();
        assert_eq!(refused.refusal(), Some(Refusal::LifecycleConflict));
    }
    archive(&sandbox("tagaaaaa", 2), 0, &whole).unwrap_err();
}

// ---- a node that is gone

#[tokio::test]
async fn a_retired_node_takes_the_notices_owed_to_it_along() {
    let h = Harness::new();
    let (old, new, other) = (node("node-a", 1), node("node-a", 2), node("node-b", 3));
    register(&h, &old, "tagaaaaa").await;
    register(&h, &other, "tagbbbbb").await;
    let children = [sandbox("tagaaaaa", 1), sandbox("tagaaaaa", 2)];
    let last = template_artifact(TENANT, 1_000);
    let release = |subject: String, node_id: &str| NodeNoticeRequest {
        kind: NodeNoticeKind::ReleaseKeptCopy,
        subject,
        node_id: node_id.to_owned(),
        instance_uid: None,
        tenant_id: TENANT.to_owned(),
    };
    let cancel = |subject: &str, of: &NodeInstanceKey| NodeNoticeRequest {
        kind: NodeNoticeKind::CancelForkChild,
        instance_uid: Some(of.instance_uid),
        ..release(subject.to_owned(), &of.node_id)
    };
    h.write(|tx| {
        for n in 0..300 {
            notices::owe(tx, &release(template_artifact(TENANT, n), "node-a"))?;
        }
        notices::owe(tx, &cancel(&children[0], &old))?;
        notices::owe(tx, &cancel(&children[1], &new))?;
        notices::owe(tx, &release(last.clone(), "node-b"))
    })
    .unwrap();
    let owed = || -> Vec<String> {
        let page = h.read(|tx| notices::page(tx, 0, 1_000)).unwrap();
        page.notices.into_iter().map(|n| n.notice.subject).collect()
    };
    // The new incarnation replaced the old one; retiring the old takes the old one's cancel alone.
    register(&h, &new, "tagaaaaa").await;
    h.write(|tx| nodes::retire(tx, "node-a", &old.instance_uid.to_string()))
        .unwrap();
    let left = owed();
    assert_eq!(left.len(), 302);
    assert!(!left.contains(&children[0]));
    h.write(|tx| nodes::retire(tx, "node-a", &new.instance_uid.to_string()))
        .unwrap();
    assert_eq!(owed(), [last]);
}

// ---- the policy a checkpoint names

fn inline(commit: &Commit, owner: &NodeInstanceKey, named: &str, sent: Option<Value>) -> Value {
    let mut body = commit.body(owner);
    let network = &mut body["commit"]["restore_spec"]["effective_network"];
    network["policy"]["inline_digest"] = json!(named);
    if let Some(sent) = sent {
        body["commit"]["network_policy_content"] = sent;
    }
    body
}

fn policy_digest(document: &Value) -> String {
    network::digest_of(&boundary::from_value(document.clone()).unwrap()).unwrap()
}

#[tokio::test]
async fn an_archive_is_committed_only_with_the_policy_it_runs_under() {
    const COMMITS: &str = "/internal/v1/archives/commits";
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let (one, two) = (
        policy_document("10.0.0.0/8"),
        policy_document("192.168.0.0/16"),
    );
    let digest = policy_digest(&one);
    let first = Commit::new(&sandbox("tagaaaaa", 1), 0, 1);
    for sent in [None, Some(two)] {
        h.post(COMMITS, API, inline(&first, &a, &digest, sent))
            .await
            .refused(400, "invalid_request");
        assert_eq!(h.read(|tx| tx.count(Table::Anchors, &[])).unwrap(), 0);
    }
    h.post(COMMITS, API, inline(&first, &a, &digest, Some(one)))
        .await
        .expect(200);
    // The cell holds it from now on, and another sandbox's commit need not bring it.
    let second = Commit::new(&sandbox("tagaaaaa", 2), 0, 2);
    h.post(COMMITS, API, inline(&second, &a, &digest, None))
        .await
        .expect(200);
}

#[tokio::test]
async fn a_policy_that_nothing_names_any_more_is_forgotten() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    tenant(&h, "one").await;
    let kept = policy_document("10.0.0.0/8");
    let commit = Commit::new(&sandbox("tagaaaaa", 1), 0, 1);
    let named = policy_digest(&kept);
    h.post(
        "/internal/v1/archives/commits",
        API,
        inline(&commit, &a, &named, Some(kept)),
    )
    .await
    .expect(200);
    h.write(|tx| {
        for n in 0..300 {
            let document = policy_document(&format!("10.{}.{}.0/24", n / 250, n % 250));
            network::retain_content(tx, TENANT, &boundary::from_value(document).unwrap())?;
        }
        Ok(())
    })
    .unwrap();
    let count = || {
        h.read(|tx| tx.count(Table::NetworkPolicyContents, &[]))
            .unwrap()
    };
    let prune = || {
        let request = AnchorPruneRequest {
            retention_secs: 86_400,
            limit: 256,
        };
        h.write(|tx| retention::prune(tx, &request)).unwrap().more
    };
    prune();
    assert_eq!(count(), 301);
    h.clock.advance(network::CONTENT_RETENTION_MS + 1);
    let mut passes = 0;
    while prune() {
        passes += 1;
        assert!(passes < 8);
    }
    assert_eq!(count(), 1, "the one an anchor names stays");
}

// ---- a handoff

/// A sandbox of `a` whose handoff to `b` committed and failed there.
async fn failed_once(h: &Harness, nodes: &[NodeInstanceKey], sb: &str) {
    for (n, tag) in nodes.iter().zip(["tagaaaaa", "tagbbbbb", "tagccccc"]) {
        register(h, n, tag).await;
    }
    let create = create_migration(op(40), sb, &nodes[1]);
    h.post(OPERATIONS, API, create).await.expect(201);
    let commit = Commit::new(sb, 0, 1);
    let body = handoff_body(&commit, &nodes[0], &nodes[1], op(40));
    h.post("/internal/v1/archives/handoffs", API, body)
        .await
        .expect(200);
    revert(h, sb, &nodes[1], 1, op(50)).await;
}

async fn revert(
    h: &Harness,
    sb: &str,
    owner: &NodeInstanceKey,
    tenancy: u64,
    operation: agentrun_identity::Uuid,
) {
    let body = json!({
        "command": "revert", "owner": node_json(owner), "tenancy": tenancy.to_string(),
        "operation_id": operation.to_string()
    });
    h.put(&format!("/internal/v1/anchors/{sb}"), API, body)
        .await
        .expect(200);
}

async fn assign(
    h: &Harness,
    sb: &str,
    to: &NodeInstanceKey,
    tenancy: u64,
    n: u128,
    closed: bool,
) -> Reply {
    let mut body = json!({
        "expect_tenancy": tenancy.to_string(), "target": node_json(to),
        "operation_id": op(n).to_string(), "lease_until": START_MS + 120_000
    });
    if closed {
        body["source_closed"] = json!(true);
    }
    h.post(&format!("/internal/v1/handoffs/{sb}:assign"), API, body)
        .await
}

#[tokio::test]
async fn a_sandbox_that_fell_back_to_its_source_did_not_move() {
    for (mode, outcome) in [
        ("running", "running_on_source"),
        ("paused", "paused_on_source"),
    ] {
        let h = Harness::new();
        let nodes = [node("node-a", 1), node("node-b", 2), node("node-c", 3)];
        let sb = sandbox("tagaaaaa", 1);
        failed_once(&h, &nodes, &sb).await;
        // Its source restarted since: the files are there, and it is still the source.
        let again = node("node-a", 9);
        register(&h, &again, "tagaaaaa").await;
        assign(&h, &sb, &again, 1, 51, false).await.expect(200);
        let confirm = json!({
            "owner": node_json(&again), "tenancy": "2", "operation_id": op(51).to_string(),
            "mode": mode, "execution_id": null, "activated_at_ms": START_MS, "after_commit_ms": 20
        });
        h.post(&format!("/internal/v1/handoffs/{sb}:confirm"), API, confirm)
            .await
            .expect(200);
        let view = operation(&h, op(40)).await;
        assert_eq!(view["status"], "failed");
        assert_eq!(view["result"]["reason"], "target_failed");
        assert_eq!(view["result"]["outcome"], outcome);
        assert!(view["result"]["target_node_id"].is_null());
        assert_eq!(view["error"]["retryable"], true);
    }
}

#[tokio::test]
async fn a_handoff_gives_each_node_one_attempt_and_its_source_the_last() {
    let h = Harness::new();
    let nodes = [node("node-a", 1), node("node-b", 2), node("node-c", 3)];
    let sb = sandbox("tagaaaaa", 1);
    failed_once(&h, &nodes, &sb).await;
    let refused = |reply: Reply| reply.refused(409, "lifecycle_conflict");
    refused(assign(&h, &sb, &nodes[1], 1, 51, false).await);
    refused(assign(&h, &sb, &nodes[2], 1, 50, false).await);
    assign(&h, &sb, &nodes[2], 1, 51, false).await.expect(200);
    revert(&h, &sb, &nodes[2], 2, op(51)).await;
    // One attempt is left, and the source is there.
    let fourth = node("node-d", 4);
    register(&h, &fourth, "tagddddd").await;
    refused(assign(&h, &sb, &fourth, 2, 52, false).await);
    assign(&h, &sb, &fourth, 2, 52, true).await.expect(200);
}

/// How often the anchors hold `artifact_id`, as its row counts it.
fn references(h: &Harness, artifact_id: &str) -> u64 {
    let row = h.read(|tx| artifacts::load(tx, artifact_id, Lock::None, false));
    row.unwrap().unwrap().record.refcount
}

fn attempts(h: &Harness, sandbox_id: &str) -> Value {
    let row = h.read(|tx| tx.get(Table::Handoffs, &[Cell::text(sandbox_id)], Lock::None));
    let body = row.unwrap().unwrap().text("body").unwrap().to_owned();
    serde_json::from_str::<Value>(&body).unwrap()["attempts"].clone()
}

fn stored_anchor(h: &Harness, sandbox_id: &str) -> Value {
    let anchor = h.read(|tx| anchors::load(tx, sandbox_id, Lock::None));
    serde_json::to_value(anchor.unwrap()).unwrap()
}

#[tokio::test]
async fn a_handoff_commit_sent_again_after_its_target_failed_takes_no_attempt() {
    let h = Harness::new();
    let nodes = [node("node-a", 1), node("node-b", 2), node("node-c", 3)];
    let sb = sandbox("tagaaaaa", 1);
    failed_once(&h, &nodes, &sb).await;
    let (anchor, made) = (stored_anchor(&h, &sb), attempts(&h, &sb));
    assert_eq!(anchor["state"], "archived");
    assert_eq!(made.as_array().unwrap().len(), 1);
    // The source never saw the answer to its commit; who settled the target asks twice as well.
    let commit = handoff_body(&Commit::new(&sb, 0, 1), &nodes[0], &nodes[1], op(40));
    let path = "/internal/v1/archives/handoffs";
    let again = h.post(path, API, commit.clone()).await;
    assert_eq!(again.expect(200)["outcome"], "committed");
    revert(&h, &sb, &nodes[1], 1, op(50)).await;
    // Another target, or another deadline under the same attempt, is another commit.
    let other = handoff_body(&Commit::new(&sb, 0, 1), &nodes[0], &nodes[2], op(40));
    h.post(path, API, other)
        .await
        .refused(400, "invalid_request");
    let mut later = commit;
    later["request"]["commit"]["commit_not_after"] = json!(START_MS + 1_700_000);
    h.post(path, API, later)
        .await
        .refused(409, "lifecycle_conflict");
    assert_eq!(stored_anchor(&h, &sb), anchor);
    assert_eq!(attempts(&h, &sb), made);
}

#[tokio::test]
async fn only_the_very_assignment_settles_a_handoff() {
    let h = Harness::new();
    let nodes = [node("node-a", 1), node("node-b", 2), node("node-c", 3)];
    let sb = sandbox("tagaaaaa", 1);
    failed_once(&h, &nodes, &sb).await;
    let confirm = async |owner: &NodeInstanceKey, tenancy: &str, operation| {
        let body = json!({
            "owner": node_json(owner), "tenancy": tenancy, "operation_id": op(operation).to_string(),
            "mode": "running", "execution_id": null, "activated_at_ms": START_MS,
            "after_commit_ms": null
        });
        h.post(&format!("/internal/v1/handoffs/{sb}:confirm"), API, body)
            .await
    };
    // The target that was passed over comes back, before and after the next one is named.
    let refused = |reply: Reply| reply.refused(409, "anchor_superseded");
    refused(confirm(&nodes[1], "1", 50).await);
    assign(&h, &sb, &nodes[2], 1, 51, false).await.expect(200);
    let (assigned, open) = (stored_anchor(&h, &sb), operation(&h, op(40)).await);
    refused(confirm(&nodes[1], "1", 50).await);
    refused(confirm(&nodes[1], "2", 51).await);
    refused(confirm(&nodes[2], "1", 51).await);
    refused(confirm(&nodes[2], "2", 50).await);
    assert_eq!(stored_anchor(&h, &sb), assigned);
    assert_eq!(operation(&h, op(40)).await, open);
    confirm(&nodes[2], "2", 51).await.expect(200);
    let settled = stored_anchor(&h, &sb);
    // A settler that is late takes nothing back from a sandbox that runs.
    let late = json!({
        "command": "revert", "owner": node_json(&nodes[2]), "tenancy": "2",
        "operation_id": op(51).to_string()
    });
    h.put(&format!("/internal/v1/anchors/{sb}"), API, late)
        .await
        .refused(409, "anchor_superseded");
    assert_eq!(stored_anchor(&h, &sb), settled);
    let view = operation(&h, op(40)).await;
    assert_eq!(view["result"]["outcome"], "running_on_target");
}

#[tokio::test]
async fn a_delete_of_a_sandbox_that_moves_ends_its_migration_once() {
    let h = Harness::new();
    let nodes = [node("node-a", 1), node("node-b", 2), node("node-c", 3)];
    let sb = sandbox("tagaaaaa", 1);
    failed_once(&h, &nodes, &sb).await;
    assign(&h, &sb, &nodes[2], 1, 51, false).await.expect(200);
    let kill = json!({
        "command": "delete",
        "expect": {
            "kind": "pending", "owner": node_json(&nodes[2]), "tenancy": "2",
            "operation_id": op(51).to_string()
        },
        "reason": "killed", "operation_id": op(3).to_string(), "source": null,
        "restore_spec": null, "expires_at": 0
    });
    let path = format!("/internal/v1/anchors/{sb}");
    h.put(&path, API, kill.clone()).await.expect(200);
    let (anchor, ended) = (stored_anchor(&h, &sb), operation(&h, op(40)).await);
    assert_eq!(anchor["state"], "deleted");
    assert_eq!(ended["status"], "failed");
    assert_eq!(ended["result"]["reason"], "sandbox_ended");
    assert_eq!(ended["result"]["outcome"], "ended");
    assert_eq!(h.read(|tx| tx.count(Table::Handoffs, &[])).unwrap(), 0);
    h.put(&path, API, kill).await.expect(200);
    // Whoever still drives the handoff is told that there is no sandbox.
    let confirm = json!({
        "owner": node_json(&nodes[2]), "tenancy": "2", "operation_id": op(51).to_string(),
        "mode": "running", "execution_id": null, "activated_at_ms": START_MS,
        "after_commit_ms": null
    });
    h.post(&format!("/internal/v1/handoffs/{sb}:confirm"), API, confirm)
        .await
        .refused(410, "gone");
    assign(&h, &sb, &nodes[0], 2, 52, false)
        .await
        .refused(410, "gone");
    let revert = json!({
        "command": "revert", "owner": node_json(&nodes[2]), "tenancy": "2",
        "operation_id": op(51).to_string()
    });
    h.put(&path, API, revert).await.refused(410, "gone");
    assert_eq!(stored_anchor(&h, &sb), anchor);
    assert_eq!(operation(&h, op(40)).await, ended);
}

// ---- an operation

async fn step(h: &Harness, id: agentrun_identity::Uuid, change: &Value) -> Reply {
    let view = operation(h, id).await;
    let lease = json!({"holder": "w", "ttl_secs": 300});
    h.post(&format!("{OPERATIONS}/{id}/lease"), ADMIN, lease)
        .await
        .expect(200);
    let mut body = json!({
        "expected_revision": view["revision"], "holder": "w", "lease_fence": 1,
        "status": "running", "phase": view["phase"],
        "artifact_progress": view["artifact_progress"],
        "sandbox_progress": view["sandbox_progress"], "children": view["children"],
        "result": null, "error": null
    });
    for (key, value) in change.as_object().unwrap() {
        body[key] = value.clone();
    }
    let path = format!("{OPERATIONS}/{id}");
    h.call(axum::http::Method::PATCH, &path, Some(ADMIN), Some(body))
        .await
}

#[tokio::test]
async fn an_operation_goes_forward_and_ends_only_where_its_work_is_done() {
    let h = Harness::new();
    let mut create = create_operation(op(1), TENANT, "k", "a");
    create["requested_completion"] = json!("children_terminal_and_artifact_ready");
    h.post(OPERATIONS, API, create).await.expect(201);
    step(&h, op(1), &json!({"phase": "distributing"}))
        .await
        .expect(200);
    step(&h, op(1), &json!({"phase": "checkpointing"}))
        .await
        .refused(409, "lifecycle_conflict");
    // The coordinator says that the artifact is ready, and it is not.
    let ready =
        json!({"state": "ready", "manifest_digest": null, "ready_revision": null, "error": null});
    step(
        &h,
        op(1),
        &json!({"status": "completed", "artifact_progress": ready}),
    )
    .await
    .refused(409, "lifecycle_conflict");
    step(&h, op(1), &json!({"status": "failed"}))
        .await
        .refused(400, "invalid_request");

    // One that nobody can carry out is not made.
    let mut create = create_operation(op(2), TENANT, "k2", "a");
    create["coordinator_plan"] = json!(null);
    h.post(OPERATIONS, API, create)
        .await
        .refused(400, "invalid_request");
}

#[tokio::test]
async fn an_operation_that_fails_leaves_nothing_staged() {
    let h = Harness::new();
    let failure = json!({"error": {
        "code": "capacity_unavailable", "message": "no node", "retryable": true,
        "request_id": op(9).to_string()
    }});
    for (n, kind, purpose, state) in [
        (1, "fork", ArtifactPurpose::ForkSource, "purged"),
        (2, "toolkit_build", ArtifactPurpose::Toolkit, "staging"),
    ] {
        let create = operation_of(kind, op(n), TENANT, kind, "a");
        h.post(OPERATIONS, API, create).await.expect(201);
        h.post(
            &format!("{OPERATIONS}/{}/failure", op(n)),
            ADMIN,
            failure.clone(),
        )
        .await
        .expect(200);
        let id = staged_id(op(n), TENANT, purpose);
        let left = h.read(|tx| artifacts::load(tx, &id, Lock::None, false));
        let left = left.unwrap().unwrap();
        assert_eq!(left.state, state, "{kind}");
        if kind == "toolkit_build" {
            // It stays in its tenant's list, with what went wrong.
            assert_eq!(left.record.toolkit.unwrap().error.unwrap(), "no node");
        }
    }
}

#[tokio::test]
async fn a_pause_whose_archive_is_refused_for_good_has_failed() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let pause = async |n: u128, sb: &str| {
        let mut create = operation_of("pause", op(n), TENANT, &format!("k{n}"), "a");
        create["sandbox_id"] = json!(sb);
        h.post(OPERATIONS, API, create).await.expect(201);
    };
    // Committed, and the answer lost: the repeat comes under another attempt.
    let sb = sandbox("tagaaaaa", 1);
    pause(1, &sb).await;
    let mut commit = Commit::new(&sb, 0, 1);
    archived(&h, &commit, &a).await;
    commit.operation = Some(op(1));
    commit.attempt = op(700);
    assert_eq!(archived(&h, &commit, &a).await, "committed");
    assert_eq!(operation(&h, op(1)).await["status"], "completed");
    let settled = [Cond::Eq("outcome", Cell::text("committed"))];
    let attempts = h.read(|tx| tx.count(Table::ArchiveAttempts, &settled));
    assert_eq!(attempts.unwrap(), 2);

    let sb = sandbox("tagaaaaa", 2);
    pause(2, &sb).await;
    let mut late = Commit::new(&sb, 0, 2);
    late.operation = Some(op(2));
    late.commit_not_after = START_MS - 1;
    assert_eq!(archived(&h, &late, &a).await, "expired");
    assert_eq!(operation(&h, op(2)).await["status"], "failed");
}

// ---- toolkits

#[tokio::test]
async fn failed_builds_do_not_pile_up() {
    let h = Harness::new();
    let long = "x".repeat(4_000);
    for n in 1..=20u128 {
        toolkit_build(&h, n).await;
        let failure = json!({"error": {
            "code": "artifact_unavailable", "message": long, "retryable": false,
            "request_id": op(n).to_string()
        }});
        h.post(&format!("{OPERATIONS}/{}/failure", op(n)), ADMIN, failure)
            .await
            .expect(200);
        h.clock.advance(1_000);
    }
    let list = h.get("/internal/v1/toolkits", API).await;
    let list = list.expect(200)["toolkits"].as_array().unwrap().clone();
    assert_eq!(list.len(), 5);
    let newest = staged_id(op(20), TENANT, ArtifactPurpose::Toolkit);
    assert!(list.iter().any(|t| t["id"] == json!(newest)));
    assert!(
        list.iter()
            .all(|t| t["error"].as_str().unwrap().len() == 1_024)
    );
}

// ---- startup checkpoints

/// The checkpoint a publication of `owner` staged, sealed and made ready.
async fn made_by_a_publication(h: &Harness, owner: &str, n: u128) -> String {
    let create = operation_of("fork", op(n), owner, &format!("publish-{n}"), "a");
    let mut create: OperationCreateRequest = boundary::from_value(create).unwrap();
    create.kind = OperationKind::TemplatePublish;
    create.requested_completion = RequestedCompletion::TemplateRegistered;
    let plan = create.coordinator_plan.as_mut().unwrap();
    let id = create.artifact_stage.as_ref().unwrap().artifact_id.clone();
    let mut publish = TemplatePublishPlan::default();
    publish.request.mutation = plan.fork_source_request.take().unwrap().mutation;
    publish.request.sandbox_id = create.sandbox_id.clone().unwrap();
    publish.artifact_id = version_of(owner, n);
    publish.request.source.artifact_id = template_artifact(owner, 1);
    publish.startup = Some(PublishedStartupPlan {
        snapshot_artifact_id: id.clone(),
        ..PublishedStartupPlan::default()
    });
    publish.request.startup = Some(NodePublishStartup {
        snapshot_artifact_id: id.clone(),
        version_artifact_id: version_of(owner, n),
        ..NodePublishStartup::default()
    });
    plan.template_publish = Some(publish);
    h.write(|tx| operations::create(tx, &create, 100)).unwrap();
    finish_checkpoint(h, &id, n).await;
    id
}

/// The version that publication `n` of `owner` is to register.
fn version_of(owner: &str, n: u128) -> String {
    template_artifact(owner, 1_000 + n)
}

/// The checkpoint a startup build of the version `template` staged, sealed and made ready.
async fn made_by_a_build(h: &Harness, owner: &str, template: &str, n: u128) -> String {
    let create = operation_of("fork", op(n), owner, &format!("build-{n}"), "a");
    let mut create: OperationCreateRequest = boundary::from_value(create).unwrap();
    create.kind = OperationKind::TemplatePrepare;
    create.requested_completion = RequestedCompletion::ArtifactReady;
    create.sandbox_id = None;
    let id = create.artifact_stage.as_ref().unwrap().artifact_id.clone();
    let plan = create.coordinator_plan.as_mut().unwrap();
    plan.target_node = plan.source_node.take();
    let mut request = NodeTemplatePrepareRequest {
        mutation: plan.fork_source_request.take().unwrap().mutation,
        artifact_id: id.clone(),
        ..NodeTemplatePrepareRequest::default()
    };
    let mut boot = NodeBootRegistered::default();
    boot.registered.artifact_id = template.to_owned();
    request.workload.start = NodeStart::NodeBootRegistered(boot);
    plan.template_prepare_request = Some(request);
    h.write(|tx| operations::create(tx, &create, 100)).unwrap();
    finish_checkpoint(h, &id, n).await;
    id
}

async fn finish_checkpoint(h: &Harness, id: &str, n: u128) {
    for (verb, body) in [
        ("seal", seal(op(n), &node("node-a", 1))),
        ("ready", ready(id, op(n), &format!("publish-{n}"))),
    ] {
        h.post(&format!("/internal/v1/artifacts/{id}:{verb}"), ADMIN, body)
            .await
            .expect(200);
    }
}

/// Ends operation `n` as failed, as the round does past its deadline; answers how it ended.
async fn fail(h: &Harness, n: u128) -> Value {
    let failure = json!({"error": {
        "code": "artifact_unavailable", "message": "its node left", "retryable": true,
        "request_id": op(9).to_string()
    }});
    let path = format!("{OPERATIONS}/{}/failure", op(n));
    h.post(&path, ADMIN, failure).await.expect(200).clone()
}

/// A tenant with one version of a template; answers both.
async fn with_version(h: &Harness) -> (String, String) {
    let t = tenant(h, "acme").await;
    let template = template_artifact(&t, 1);
    let version = registration(&t, "base", &template, "o1");
    h.post("/internal/v1/templates", API, version)
        .await
        .expect(201);
    (t, template)
}

fn state_of(h: &Harness, id: &str) -> (String, u64) {
    let artifact = h.read(|tx| artifacts::load(tx, id, Lock::None, false));
    let artifact = artifact.unwrap().unwrap();
    (artifact.state, artifact.record.refcount)
}

#[tokio::test]
async fn a_checkpoint_that_a_rebuild_replaced_is_let_go() {
    let h = Harness::new();
    let (t, template) = with_version(&h).await;
    let record = async |checkpoint: &str| {
        let body = startup_record(&t, &template, checkpoint);
        h.post("/internal/v1/templates:startup", ADMIN, body)
            .await
            .expect(200);
    };
    let state = |id: &str| state_of(&h, id);
    // One the owner made for itself is its owner's, whatever is recorded after it.
    let own = ready_startup(&h, &t, 100).await;
    record(&own).await;
    assert_eq!(state(&own), ("ready".to_owned(), 1));
    let mut last = own.clone();
    for n in 1..=10 {
        let next = made_by_a_publication(&h, &t, n).await;
        record(&next).await;
        record(&next).await;
        assert_eq!(state(&next), ("ready".to_owned(), 1));
        let expected = if last == own { "ready" } else { "deleting" };
        assert_eq!(state(&last), (expected.to_owned(), 0));
        last = next;
    }
}

/// The coordinator recorded the checkpoint, or registered the version with it, and could not end
/// its operation any more.
#[tokio::test]
async fn a_build_that_has_its_version_completes_whatever_ends_it() {
    let h = Harness::new();
    let (t, template) = with_version(&h).await;
    let built = made_by_a_build(&h, &t, &template, 1).await;
    let body = startup_record(&t, &template, &built);
    h.post("/internal/v1/templates:startup", ADMIN, body)
        .await
        .expect(200);
    let published = made_by_a_publication(&h, &t, 2).await;
    let made = version_of(&t, 2);
    let mut body = registration(&t, "next", &made, "o1");
    body["startup"] = startup_record(&t, &made, &published)["startup"].clone();
    body["startup"]["tools_drive_digest"] = json!(digest(TOOLS));
    h.post("/internal/v1/templates", ADMIN, body)
        .await
        .expect(201);
    for (n, name, version, checkpoint) in [
        (1, "base", &template, &built),
        (2, "next", &made, &published),
    ] {
        let ended = fail(&h, n).await;
        assert_eq!(ended["status"], "completed", "{ended}");
        assert_eq!(ended["error"], Value::Null);
        assert_eq!(ended["artifact_progress"]["state"], "ready");
        let told = json!({"template": {
            "owner": t, "name": name, "version": 1, "artifact_id": version,
            "startup_artifact_id": checkpoint
        }});
        assert_eq!(ended["result"], told);
        assert_eq!(state_of(&h, checkpoint), ("ready".to_owned(), 1));
        assert_eq!(fail(&h, n).await, ended, "it ends once");
    }
}

/// A coordinator that goes on after its operation ended comes too late: the checkpoint is let go,
/// and no version starts from it.
#[tokio::test]
async fn a_build_that_fails_lets_go_of_a_ready_checkpoint_and_gives_no_version_after() {
    let h = Harness::new();
    let (t, template) = with_version(&h).await;
    let built = made_by_a_build(&h, &t, &template, 1).await;
    let published = made_by_a_publication(&h, &t, 2).await;
    for (n, checkpoint) in [(1, &built), (2, &published)] {
        let ended = fail(&h, n).await;
        assert_eq!(ended["status"], "failed", "{ended}");
        assert_eq!(ended["error"]["message"], "its node left");
        assert_eq!(state_of(&h, checkpoint), ("deleting".to_owned(), 0));
    }
    let body = startup_record(&t, &template, &built);
    h.post("/internal/v1/templates:startup", ADMIN, body)
        .await
        .refused(409, "lifecycle_conflict");
    let made = version_of(&t, 2);
    let mut body = registration(&t, "next", &made, "o1");
    body["startup"] = startup_record(&t, &made, &published)["startup"].clone();
    body["startup"]["tools_drive_digest"] = json!(digest(TOOLS));
    h.post("/internal/v1/templates", ADMIN, body)
        .await
        .refused(409, "lifecycle_conflict");
    let read = h.read(|tx| artifacts::load(tx, &made, Lock::None, false));
    assert!(read.unwrap().is_none());
}

// ---- rows and repeats

#[tokio::test]
async fn a_damaged_row_costs_its_own_sandbox_and_no_other() {
    let h = Harness::new();
    let nodes = [node("node-a", 1), node("node-b", 2), node("node-c", 3)];
    for (n, tag) in nodes.iter().zip(["tagaaaaa", "tagbbbbb", "tagccccc"]) {
        register(&h, n, tag).await;
    }
    let sandboxes: Vec<String> = (1..=3).map(|n| sandbox("tagaaaaa", n)).collect();
    for (sb, n) in sandboxes.iter().zip(1..) {
        let create = create_migration(op(40 + n), sb, &nodes[1]);
        h.post(OPERATIONS, API, create).await.expect(201);
        let commit = Commit::new(sb, 0, n);
        let body = handoff_body(&commit, &nodes[0], &nodes[1], op(40 + n));
        h.post("/internal/v1/archives/handoffs", API, body)
            .await
            .expect(200);
    }
    let set = |table: Table, column: &'static str, value: Cell| {
        let bad = [Cond::Eq("sandbox_id", Cell::text(&sandboxes[1]))];
        h.write(|tx| tx.update_where(table, &bad, &[(column, value.clone())]))
            .unwrap();
    };
    let listed = async |path: &str, rows: &str| -> Vec<String> {
        let page = h.get(path, ADMIN).await;
        let list = page.expect(200)[rows].as_array().unwrap().clone();
        let id = |row: &Value| row["sandbox_id"].as_str().unwrap().to_owned();
        list.iter().map(id).collect()
    };
    let others = [sandboxes[0].clone(), sandboxes[2].clone()];
    let body = h
        .read(|tx| tx.get(Table::Handoffs, &[Cell::text(&sandboxes[1])], Lock::None))
        .unwrap()
        .unwrap()
        .text("body")
        .unwrap()
        .to_owned();
    let mut skipped: Value = serde_json::from_str(&body).unwrap();
    skipped["attempts"][0]["tenancy"] = json!("7");
    let mut none: Value = serde_json::from_str(&body).unwrap();
    none["attempts"] = json!([]);
    for damaged in ["{}".to_owned(), skipped.to_string(), none.to_string()] {
        set(Table::Handoffs, "body", Cell::text(damaged));
        assert_eq!(listed("/internal/v1/handoffs", "recoveries").await, others);
        let one = format!("/internal/v1/handoffs/{}", sandboxes[1]);
        assert_eq!(h.get(&one, API).await.status.as_u16(), 500);
    }
    // A page of the bad row alone still moves on.
    let page = h
        .get(
            &format!("/internal/v1/handoffs?limit=1&after={}", sandboxes[0]),
            ADMIN,
        )
        .await;
    let page = page.expect(200);
    assert_eq!(page["recoveries"], json!([]));
    assert_eq!(page["next"], json!(sandboxes[1]));
    set(Table::Handoffs, "body", Cell::text(body));

    set(Table::Anchors, "tenancy", Cell::Int(9));
    assert_eq!(
        listed("/internal/v1/anchors/pending", "anchors").await,
        others
    );
    let read = h.read(|tx| anchors::load(tx, &sandboxes[1], Lock::None));
    assert!(
        matches!(read, Err(StoreError::Invariant { .. })),
        "{read:?}"
    );
}

#[tokio::test]
async fn an_anchor_no_transition_writes_is_used_for_nothing() {
    let h = Harness::new();
    let nodes = [node("node-a", 1), node("node-b", 2)];
    register(&h, &nodes[0], "tagaaaaa").await;
    register(&h, &nodes[1], "tagbbbbb").await;
    let sb = sandbox("tagaaaaa", 1);
    let commit = Commit::new(&sb, 0, 1);
    assert_eq!(archived(&h, &commit, &nodes[0]).await, "committed");
    let resume = |tenancy: &str| {
        json!({
            "command": "resume", "expect_artifact_id": commit.artifact_id(),
            "expect_tenancy": tenancy, "target": node_json(&nodes[1]),
            "operation_id": op(7).to_string(), "lease_until": START_MS + 60_000
        })
    };
    let damage = |body: &Value| {
        let one = [Cond::Eq("sandbox_id", Cell::text(&sb))];
        let to = [("body", Cell::text(body.to_string()))];
        h.write(|tx| tx.update_where(Table::Anchors, &one, &to))
            .unwrap();
    };
    let unusable = async |command: Value| {
        let read = h.read(|tx| anchors::load(tx, &sb, Lock::None));
        let Err(refused @ StoreError::Invariant { .. }) = read else {
            panic!("{read:?}");
        };
        assert!(refused.to_string().contains(&sb), "{refused}");
        let path = format!("/internal/v1/anchors/{sb}");
        let answer = h.put(&path, API, command).await;
        assert_eq!(answer.status.as_u16(), 500, "{:#}", answer.body);
        assert_eq!(h.get(&path, API).await.status.as_u16(), 500);
    };
    let good = stored_anchor(&h, &sb);
    for (field, value) in [
        ("tenant_id", json!("tenant02")),
        ("sandbox_id", json!(sandbox("tagaaaaa", 2))),
    ] {
        let mut bad = good.clone();
        bad[field] = value;
        damage(&bad);
        unusable(resume("0")).await;
    }
    damage(&good);
    put(&h, &sb, resume("0")).unwrap();
    // A restore that is pending and a replica: a revert would drop the replica in silence.
    let mut both = stored_anchor(&h, &sb);
    both["replica"] = json!({
        "artifact_id": commit.artifact_id(), "manifest_digest": digest("m"),
        "resume_mode": "cold_boot", "round": 1, "committed_at": START_MS
    });
    let one = [Cond::Eq("sandbox_id", Cell::text(&sb))];
    let shown = [("replicated", Cell::Int(1))];
    h.write(|tx| tx.update_where(Table::Anchors, &one, &shown))
        .unwrap();
    damage(&both);
    let revert = json!({
        "command": "revert", "owner": node_json(&nodes[1]), "tenancy": "1",
        "operation_id": op(7).to_string()
    });
    unusable(revert).await;
}

#[tokio::test]
async fn an_archive_of_an_unconfirmed_restore_lets_its_checkpoint_go() {
    let h = Harness::new();
    let nodes = [node("node-a", 1), node("node-b", 2)];
    register(&h, &nodes[0], "tagaaaaa").await;
    register(&h, &nodes[1], "tagbbbbb").await;
    let sb = sandbox("tagaaaaa", 1);
    let (first, second) = (Commit::new(&sb, 0, 1), Commit::new(&sb, 1, 2));
    assert_eq!(archived(&h, &first, &nodes[0]).await, "committed");
    let resume = json!({
        "command": "resume", "expect_artifact_id": first.artifact_id(), "expect_tenancy": "0",
        "target": node_json(&nodes[1]), "operation_id": op(7).to_string(),
        "lease_until": START_MS + 60_000
    });
    put(&h, &sb, resume).unwrap();
    assert_eq!(references(&h, &first.artifact_id()), 1);
    // The confirm was lost, and the client paused the sandbox again at once.
    assert_eq!(archived(&h, &second, &nodes[1]).await, "committed");
    let anchor = stored_anchor(&h, &sb);
    assert_eq!(anchor["state"], "archived");
    assert_eq!(anchor["tenancy"], "1");
    assert_eq!(anchor["artifact_id"], json!(second.artifact_id()));
    assert_eq!(references(&h, &first.artifact_id()), 0);
    assert_eq!(references(&h, &second.artifact_id()), 1);
}

#[tokio::test]
async fn a_repeated_ready_that_says_otherwise_is_refused() {
    let h = Harness::new();
    let id = ready_startup(&h, TENANT, 1).await;
    let path = format!("/internal/v1/artifacts/{id}:ready");
    let said = ready(&id, op(1), "startup-1");
    h.post(&path, ADMIN, said.clone()).await.expect(200);
    for (field, value) in [("vcpus", 4), ("mem_mib", 2_048), ("disk_mib", 2_048)] {
        let mut other = said.clone();
        other[field] = json!(value);
        h.post(&path, ADMIN, other)
            .await
            .refused(409, "lifecycle_conflict");
    }
    let mut other = said.clone();
    let kept = said["object_digests"][0].clone();
    other["object_digests"] = json!([kept]);
    let answer = h.post(&path, ADMIN, other).await;
    assert!(
        matches!(answer.status.as_u16(), 400 | 409),
        "{}",
        answer.body
    );
}

#[tokio::test]
async fn a_handoff_of_a_sandbox_that_was_killed_ends_its_migration() {
    let h = Harness::new();
    let nodes = [node("node-a", 1), node("node-b", 2)];
    register(&h, &nodes[0], "tagaaaaa").await;
    register(&h, &nodes[1], "tagbbbbb").await;
    let sb = sandbox("tagaaaaa", 1);
    let create = create_migration(op(40), &sb, &nodes[1]);
    h.post(OPERATIONS, API, create).await.expect(201);
    let kill = json!({
        "command": "delete", "expect": {"kind": "absent"}, "reason": "killed",
        "operation_id": op(3).to_string(), "source": null, "restore_spec": null,
        "expires_at": 0
    });
    put(&h, &sb, kill).unwrap();
    let commit = Commit::new(&sb, 0, 1);
    for _ in 0..2 {
        let body = handoff_body(&commit, &nodes[0], &nodes[1], op(40));
        let answer = h.post("/internal/v1/archives/handoffs", API, body).await;
        let outcome = answer.expect(200)["outcome"].clone();
        assert!(outcome == "deleted" || outcome == "superseded", "{outcome}");
        let view = operation(&h, op(40)).await;
        assert_eq!(view["status"], "failed");
        assert_eq!(view["result"]["reason"], "sandbox_ended");
        assert_eq!(view["result"]["outcome"], "ended");
    }
    assert_eq!(h.read(|tx| tx.count(Table::Handoffs, &[])).unwrap(), 0);
}

// ---- an evacuation

const EVACUATIONS: &str = "/internal/v1/node-evacuations";

fn evacuate(node: &NodeInstanceKey, deadline_at: i64) -> Value {
    json!({
        "node_id": node.node_id, "instance_uid": node.instance_uid.to_string(),
        "deadline_at": deadline_at, "on_timeout": "abort"
    })
}

fn sweep(node: &NodeInstanceKey, state: &str, started: u64, observed_at: i64) -> Value {
    json!({
        "instance_uid": node.instance_uid.to_string(), "state": state, "started": started,
        "remaining": 2, "observed_at": observed_at, "failures": [], "failures_dropped": 0,
        "admission_open_since": null
    })
}

#[tokio::test]
async fn an_evacuation_started_twice_goes_on_and_only_gets_longer() {
    let h = Harness::new();
    let first = node("node-a", 1);
    register(&h, &first, "tagaaaaa").await;
    let begin = async |node: &NodeInstanceKey, deadline_at| {
        let reply = h.post(EVACUATIONS, API, evacuate(node, deadline_at)).await;
        reply.expect(200).clone()
    };
    let progress = format!("{EVACUATIONS}/node-a:progress");
    let fresh = begin(&first, START_MS + 500_000).await;
    assert_eq!(fresh["state"], "running");
    assert_eq!(fresh["started_at"], START_MS);
    assert_eq!(fresh["started"], 0);
    assert!(fresh["remaining"].is_null() && fresh["observed_at"].is_null());
    h.post(&progress, ADMIN, sweep(&first, "running", 7, START_MS))
        .await
        .expect(200);
    h.clock.advance(1_000);
    for (asked, kept) in [(900_000, 900_000), (300_000, 900_000)] {
        let row = begin(&first, START_MS + asked).await;
        assert_eq!(row["deadline_at"], START_MS + kept);
        assert_eq!(row["started_at"], START_MS);
        assert_eq!((&row["started"], &row["remaining"]), (&json!(7), &json!(2)));
    }
    // One that ended is over, and so is one of an incarnation before.
    for state in ["completed", "incomplete", "cancelled"] {
        let end = sweep(&first, state, 9, h.clock_ms());
        let ended = h.post(&progress, ADMIN, end).await;
        assert_eq!(ended.expect(200)["state"], state);
        let row = begin(&first, h.clock_ms() + 60_000).await;
        assert_eq!(
            (&row["state"], &row["started"]),
            (&json!("running"), &json!(0))
        );
        assert_eq!(row["started_at"], h.clock_ms(), "{state}");
        assert!(row["observed_at"].is_null(), "{state}");
        h.clock.advance(1_000);
    }
    let second = node("node-a", 2);
    register(&h, &second, "tagaaaaa").await;
    let row = begin(&second, h.clock_ms() + 60_000).await;
    assert_eq!(row["instance_uid"], second.instance_uid.to_string());
    assert_eq!(row["started_at"], h.clock_ms());
    // The sweep of the incarnation before is told, and changes nothing.
    h.post(
        &progress,
        ADMIN,
        sweep(&first, "completed", 9, h.clock_ms()),
    )
    .await
    .refused(409, "lifecycle_conflict");
    let read = h.get(&format!("{EVACUATIONS}/node-a"), API).await;
    assert_eq!(*read.expect(200), row);
}

#[tokio::test]
async fn a_cancel_ends_a_running_evacuation_and_no_other() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    h.post(EVACUATIONS, API, evacuate(&a, START_MS + 60_000))
        .await
        .expect(200);
    h.clock.advance(1_000);
    let cancel = format!("{EVACUATIONS}/node-a:cancel");
    let cancelled = h.post(&cancel, API, json!(null)).await.expect(200).clone();
    assert_eq!(cancelled["state"], "cancelled");
    assert_eq!(cancelled["updated_at"], START_MS + 1_000);
    h.clock.advance(1_000);
    let again = h.post(&cancel, API, json!(null)).await;
    assert_eq!(*again.expect(200), cancelled);
    // The sweep that still runs learns that it is to stop.
    let progress = format!("{EVACUATIONS}/node-a:progress");
    h.post(&progress, ADMIN, sweep(&a, "running", 5, START_MS + 2_000))
        .await
        .refused(409, "lifecycle_conflict");
}

#[tokio::test]
async fn an_evacuation_keeps_a_bounded_list_of_failures_in_order_and_each_look_names_it_whole() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    h.post(EVACUATIONS, API, evacuate(&a, START_MS + 60_000))
        .await
        .expect(200);
    let ids: Vec<String> = (1..=1_027).map(|n| sandbox("tagaaaaa", n)).collect();
    let failure = |id: &String| {
        json!({
            "sandbox_id": id, "state": "running", "reason": "no_target", "migration_id": null,
            "outcome": null, "at": START_MS
        })
    };
    let progress = format!("{EVACUATIONS}/node-a:progress");
    let look = |failures: &[String]| {
        let mut look = sweep(&a, "running", 5, START_MS);
        look["failures"] = failures.iter().rev().map(failure).collect();
        look["failures_dropped"] = json!(2);
        look
    };
    // No sweep names more than a row holds; were one to, the first by ID stay and the rest count.
    h.post(&progress, ADMIN, look(&ids))
        .await
        .refused(400, "invalid_request");
    let most = h.post(&progress, ADMIN, look(&ids[..1_024])).await;
    assert_eq!(most.expect(200)["failures_dropped"], 2);
    let whole: EvacuationProgress = serde_json::from_value(look(&ids)).unwrap();
    let row = h.write(|tx| evacuations::progress(tx, "node-a", &whole));
    let row = row.unwrap();
    for (failures, dropped) in [
        (&most.body["failures"], 2),
        (&serde_json::to_value(&row.failures).unwrap(), 5),
    ] {
        let kept = failures.as_array().unwrap().iter();
        let kept: Vec<_> = kept.map(|f| f["sandbox_id"].as_str().unwrap()).collect();
        assert_eq!(kept, ids[..1_024], "{dropped} dropped");
    }
    assert_eq!(row.failures_dropped, 5);
    let none = sweep(&a, "running", 5, START_MS + 1);
    let row = h.post(&progress, ADMIN, none).await;
    let row = row.expect(200);
    assert_eq!(row["failures"], json!([]));
    assert_eq!(row["failures_dropped"], 0);
}

// ---- a warm profile

#[tokio::test]
async fn two_profiles_of_one_tenant_never_name_one_source() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let app = format!("{t}/app");
    let set = async |id: &str, source: &Value| {
        let body = json!({"source": source, "count": 1, "budget": 100});
        h.put(
            &format!("/internal/v1/tenants/{t}/warm-profiles/{id}"),
            API,
            body,
        )
        .await
    };
    let sources = [
        json!({"kind": "boot", "template": app}),
        json!({"kind": "boot", "template": format!("{app}@2")}),
        json!({"kind": "boot", "template": app, "vcpus": 2}),
        json!({"kind": "boot", "template": app, "vcpus": 2, "mem_mib": 1_024}),
        json!({"kind": "boot", "template": format!("{t}/app2")}),
    ];
    for (n, source) in sources.iter().enumerate() {
        set(&format!("p{n}"), source).await.expect(200);
    }
    for (n, source) in sources.iter().enumerate() {
        set("other", source)
            .await
            .refused(409, "lifecycle_conflict");
        // Its own profile may name it again.
        set(&format!("p{n}"), source).await.expect(200);
    }
}

// ---- a tenure

#[tokio::test]
async fn a_cell_s_tenure_and_an_origin_s_are_told_apart_by_their_names() {
    let h = Harness::new();
    let claim = async |name: &str, token: &str| {
        let body = json!({"holder": "w", "lease_ttl_secs": 60});
        h.put(&format!("/internal/v1/reap-leases/{name}"), token, body)
            .await
    };
    claim("collector:origin-1", COLLECTOR).await.expect(200);
    claim("cell-1", ADMIN).await.expect(200);
    for name in [
        "cell-1",
        "Collector:origin-1",
        "xcollector:origin-1",
        "collector",
    ] {
        claim(name, COLLECTOR).await.refused(403, "forbidden");
    }
    for name in ["collector:origin-1", "collector:"] {
        claim(name, ADMIN).await.refused(403, "forbidden");
    }
}

// ---- a recovery checkpoint's binding

#[tokio::test]
async fn a_commit_names_the_checkpoint_that_its_binding_derives() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let id = sandbox("tagaaaaa", 1);
    let commit = Commit::new(&id, 0, 1);
    let changed = |change: &dyn Fn(&mut Value)| {
        let mut body = commit.body(&a);
        change(&mut body["commit"]);
        body
    };
    // Its own ID says "of the nil operation": only that the operation is nil is wrong with it.
    let mut nil = Commit::new(&id, 0, 1);
    nil.pause = agentrun_identity::Uuid::from_bytes([0; 16]);
    let other = Commit::new(&id, 1, 1).artifact_id();
    for (what, body) in [
        (
            "another ID",
            changed(&|c| c["artifact"]["artifact_id"] = json!(other)),
        ),
        (
            "no sandbox ID",
            changed(&|c| c["sandbox_id"] = json!("ar1-x")),
        ),
        ("a leading zero", changed(&|c| c["tenancy"] = json!("00"))),
        ("a sign", changed(&|c| c["tenancy"] = json!("-1"))),
        ("no tenancy", changed(&|c| c["tenancy"] = json!(""))),
        ("the nil operation", nil.body(&a)),
    ] {
        let reply = h.post("/internal/v1/archives/commits", API, body).await;
        assert_eq!(reply.status.as_u16(), 400, "{what}: {}", reply.body);
        assert_eq!(reply.body["code"], "invalid_request", "{what}");
    }
    let good = h
        .post("/internal/v1/archives/commits", API, commit.body(&a))
        .await;
    assert_eq!(good.expect(200)["outcome"], "committed");
}
