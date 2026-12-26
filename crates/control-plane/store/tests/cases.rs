#![allow(clippy::unwrap_used, clippy::expect_used)]

//! What one write leaves of another: what goes with a sandbox, an artifact or a node, and what
//! stays. Each case is short, and holds one rule that nothing else asserts.

mod support;

use agentrun_cp_store::backend::{Cond, Lock, Value as Cell};
use agentrun_cp_store::schema::Table;
use agentrun_internal_api::models::NodeInstanceKey;
use serde_json::{Value, json};
use support::*;

const COMMITS: &str = "/internal/v1/archives/commits";
const REPLICAS: &str = "/internal/v1/replicas/commits";
const TEMPLATES: &str = "/internal/v1/templates";
const OPERATIONS: &str = "/internal/v1/operations";

/// The commit of a replica round of a sandbox that `owner` runs at tenancy 0.
fn replica(sandbox_id: &str, owner: &NodeInstanceKey, round: u64) -> (String, Value) {
    let operation = round_operation(sandbox_id, 0, round);
    let artifact = checkpoint_id(sandbox_id, 0, operation);
    let commit = json!({
        "sandbox_id": sandbox_id, "tenancy": "0", "round": round,
        "artifact": archive_artifact(&artifact, operation, &format!("r{round}")),
        "resume_mode": "memory_restore", "restore_spec": restore_spec(),
        "expires_at": START_MS + 3_600_000
    });
    (
        artifact,
        json!({"caller": node_json(owner), "commit": commit}),
    )
}

fn killed(expect: Value, n: u128) -> Value {
    json!({
        "command": "delete", "expect": expect, "reason": "killed",
        "operation_id": op(n).to_string(), "source": null, "restore_spec": null, "expires_at": 0
    })
}

async fn state_of(h: &Harness, artifact: &str) -> String {
    let path = format!("/internal/v1/artifacts/{artifact}");
    h.get(&path, ADMIN).await.expect(200)["state"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn generation(h: &Harness) -> Value {
    let catalog = h.get("/internal/v1/template-catalog", API).await;
    catalog.expect(200)["generation"].clone()
}

/// The keys of `names` that the records of `origin` still reach.
async fn reached(h: &Harness, origin: &str, names: &[&str]) -> Vec<String> {
    let keys: Vec<String> = names.iter().map(|name| format!("blobs/{name}")).collect();
    let path = format!("/internal/v1/origins/{origin}/reached");
    let answer = h.post(&path, COLLECTOR, json!({"keys": keys})).await;
    let reached = answer.expect(200)["reached"].as_array().unwrap().clone();
    let name = |key: &Value| key.as_str().unwrap().replace("blobs/", "");
    reached.iter().map(name).collect()
}

#[tokio::test]
async fn a_kill_of_a_replicated_sandbox_releases_its_replica() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let sb = sandbox("tagaaaaa", 1);
    let (first, body) = replica(&sb, &a, 1);
    h.post(REPLICAS, API, body).await.expect(200);
    let expect = json!({"kind": "active", "owner": node_json(&a), "tenancy": "0"});
    let path = format!("/internal/v1/anchors/{sb}");
    h.put(&path, API, killed(expect, 1)).await.expect(200);
    assert_eq!(state_of(&h, &first).await, "deleting");
    let page = format!("replicated?node_id=node-a&instance_uid={}", a.instance_uid);
    let page = h.get(&format!("/internal/v1/anchors/{page}"), ADMIN).await;
    assert_eq!(page.expect(200)["anchors"], json!([]));
    // A round that was on its way binds nothing any more.
    let (late, body) = replica(&sb, &a, 2);
    assert_eq!(
        h.post(REPLICAS, API, body).await.expect(200)["outcome"],
        "deleted"
    );
    h.get(&format!("/internal/v1/artifacts/{late}"), ADMIN)
        .await
        .refused(404, "not_found");
}

#[tokio::test]
async fn an_archive_that_comes_after_its_pause_was_given_up_is_kept() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let sb = sandbox("tagaaaaa", 1);
    let mut pause = operation_of("pause", op(1), TENANT, "k1", "p");
    pause["sandbox_id"] = json!(sb);
    h.post(OPERATIONS, API, pause).await.expect(201);
    let failure = json!({"error": {
        "code": "operation_outcome_ambiguous", "message": "late", "retryable": false,
        "request_id": op(1).to_string()
    }});
    let path = format!("/internal/v1/operations/{}/failure", op(1));
    h.post(&path, ADMIN, failure).await.expect(200);
    let mut commit = Commit::new(&sb, 0, 1);
    (commit.operation, commit.pause) = (Some(op(1)), op(1));
    let answer = h.post(COMMITS, API, commit.body(&a)).await;
    assert_eq!(answer.expect(200)["outcome"], "committed");
    let read = h
        .get(&format!("/internal/v1/operations/{}", op(1)), API)
        .await;
    assert_eq!(read.expect(200)["status"], "failed");
    assert_eq!(read.body["error"]["code"], "operation_outcome_ambiguous");
}

#[tokio::test]
async fn a_recovery_checkpoint_comes_and_goes_without_a_change_of_the_catalog() {
    let h = Harness::new();
    let (a, b) = (node("node-a", 1), node("node-b", 2));
    register(&h, &a, "tagaaaaa").await;
    register(&h, &b, "tagbbbbb").await;
    let t = tenant(&h, "acme").await;
    let body = registration(&t, "base", &template_artifact(&t, 1), "o1");
    h.post(TEMPLATES, API, body).await.expect(201);
    let before = generation(&h).await;

    let sb = sandbox("tagaaaaa", 1);
    let commit = Commit::new(&sb, 0, 1);
    h.post(COMMITS, API, commit.body(&a)).await.expect(200);
    // What an anchor holds is owed to nobody yet.
    let owed = h.get("/internal/v1/node-notices?limit=10", ADMIN).await;
    assert_eq!(owed.expect(200)["notices"], json!([]));
    let path = format!("/internal/v1/anchors/{sb}");
    let resume = json!({
        "command": "resume", "expect_artifact_id": commit.artifact_id(), "expect_tenancy": "0",
        "target": node_json(&b), "operation_id": op(2).to_string(),
        "lease_until": START_MS + 900_000
    });
    let confirm = json!({
        "command": "confirm", "owner": node_json(&b), "tenancy": "1",
        "operation_id": op(2).to_string()
    });
    h.put(&path, API, resume).await.expect(200);
    h.put(&path, API, confirm).await.expect(200);
    assert_eq!(state_of(&h, &commit.artifact_id()).await, "deleting");
    let snapshot = ready_startup(&h, TENANT, 9).await;
    h.delete(
        &format!("/internal/v1/artifacts/{snapshot}?tenant_id={TENANT}"),
        API,
    )
    .await
    .expect(200);
    assert_eq!(generation(&h).await, before);
}

#[tokio::test]
async fn a_name_that_only_looks_published_names_nothing() {
    let h = Harness::new();
    let private = ready_startup(&h, TENANT, 1).await;
    let forged = private.replacen("art1-", "art1-pub-", 1);
    for reader in [TENANT, "tenant02"] {
        h.get(
            &format!("/internal/v1/artifacts/{forged}?reader={reader}"),
            API,
        )
        .await
        .refused(404, "not_found");
    }
}

#[tokio::test]
async fn a_node_s_last_contact_does_not_go_back_when_the_clock_does() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let contact = async || {
        let query = json!({"instances": [node_json(&a)]});
        let answer = h
            .post("/internal/v1/nodes/contacts:query", ADMIN, query)
            .await;
        answer.expect(200).clone()
    };
    let before = contact().await;
    // The store went on beside a database whose clock is behind.
    h.clock.set(START_MS - 400_000);
    register(&h, &a, "tagaaaaa").await;
    assert_eq!(contact().await, before);
}

#[tokio::test]
async fn the_same_content_for_another_audience_is_a_version_of_its_own() {
    let h = Harness::new();
    let t = tenant(&h, "vendor").await;
    let other = tenant(&h, "reader").await;
    let policy = tenant_policy(&t, "publish");
    h.post("/internal/v1/tenants/policies", API, policy)
        .await
        .expect(200);
    let version = async |n: u128, published: bool, grants: Value| {
        let artifact = template_artifact(&t, n);
        let artifact = match published {
            true => artifact.replacen("art1-", "art1-pub-", 1),
            false => artifact,
        };
        let mut body = registration(&t, "base", "same", "o1");
        body["artifact_id"] = json!(artifact);
        body["grants"] = grants;
        let answer = h.post(TEMPLATES, API, body).await;
        assert!(answer.status.is_success(), "{:#}", answer.body);
        (
            answer.body["version"].clone(),
            answer.body["created"].clone(),
        )
    };
    assert_eq!(version(1, false, json!([])).await, (json!(1), json!(true)));
    assert_eq!(version(2, true, json!([])).await, (json!(2), json!(true)));
    assert_eq!(
        version(3, false, json!([other])).await,
        (json!(3), json!(true))
    );
    assert_eq!(version(4, true, json!([])).await, (json!(2), json!(false)));
}

#[tokio::test]
async fn an_object_that_two_records_share_is_kept_until_the_last_is_released() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let shared = digest("shared");
    let version = async |name: &str, n: u128, new: bool| {
        let mut body = registration(&t, name, &template_artifact(&t, n), "o1");
        let copy = json!({"name": shared, "copy": copy(&shared), "new": new});
        body["object_digests"]
            .as_array_mut()
            .unwrap()
            .push(json!(shared));
        body["copies"].as_array_mut().unwrap().push(copy);
        h.post(TEMPLATES, API, body).await.expect(201);
        // A newer version, so that the first may go.
        let next = registration(&t, name, &template_artifact(&t, n + 100), "o1");
        h.post(TEMPLATES, API, next).await.expect(201);
    };
    version("one", 1, true).await;
    version("two", 2, false).await;
    for (name, left) in [("one", vec![shared.clone()]), ("two", vec![])] {
        let path = format!("{TEMPLATES}/{t}/{name}?version=1");
        h.delete(&path, API).await.expect(200);
        // A start may read what was released for an hour.
        h.clock.advance(3_600_001);
        assert_eq!(reached(&h, "o1", &[&shared]).await, left, "{name}");
    }
}

#[tokio::test]
async fn a_tools_release_reaches_its_images_on_every_origin_also_once_it_is_retired() {
    let h = Harness::new();
    let stray = digest("stray");
    let images = json!({"images": [
        tools_image("x86_64", "plain", "tools-2"), tools_image("aarch64", "plain", "tools-2a")
    ]});
    let release = "/internal/v1/tools-releases/tools-2";
    h.put(release, ADMIN, images).await.expect(200);
    let (one, two) = (digest("tools-2"), digest("tools-2a"));
    let mut whole = vec![one.clone(), two.clone()];
    whole.sort();
    let judge = async || {
        for origin in ["o1", "o2"] {
            let mut of = reached(&h, origin, &[&one, &two, &stray]).await;
            of.sort();
            assert_eq!(of, whole, "{origin}");
        }
    };
    judge().await;
    h.post(&format!("{release}:activate"), ADMIN, json!({}))
        .await
        .expect(200);
    h.post(&format!("{release}:retire"), ADMIN, json!({}))
        .await
        .expect(200);
    judge().await;
}

#[tokio::test]
async fn a_policy_that_is_written_again_leaves_the_warm_profiles() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let path = format!("/internal/v1/tenants/{t}/warm-profiles/p");
    let set = |frozen: u32| {
        json!({
            "source": {"kind": "boot", "template": format!("{t}/a")}, "count": 4,
            "frozen_count": frozen, "budget": 100
        })
    };
    h.put(&path, API, set(1)).await.expect(200);
    let profiles = async || {
        let snapshot = h.get("/internal/v1/tenants/policies/snapshot", API).await;
        snapshot.expect(200)["warm_profiles"].clone()
    };
    let before = profiles().await;
    assert_eq!(before.as_array().unwrap().len(), 1);
    for sharing in ["publish", "private"] {
        let policy = tenant_policy(&t, sharing);
        h.post("/internal/v1/tenants/policies", API, policy).await;
        assert_eq!(profiles().await, before);
    }
    // The part of the stock that is frozen is a part of the profile, and at most all of it.
    h.put(&path, API, set(2)).await.expect(200);
    assert_ne!(profiles().await, before);
    h.put(&path, API, set(5))
        .await
        .refused(400, "invalid_request");
}

#[tokio::test]
async fn a_checkpoint_for_another_class_is_added_and_one_for_the_same_class_replaces() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let template = template_artifact(&t, 1);
    let body = registration(&t, "base", &template, "o1");
    h.post(TEMPLATES, API, body).await.expect(201);
    let record = async |n: u128, cpu: &str| {
        let startup = ready_startup(&h, &t, n).await;
        let mut body = startup_record(&t, &template, &startup);
        body["startup"]["class"]["cpu_template"] = json!(cpu);
        let path = "/internal/v1/templates:startup";
        let answer = h.post(path, ADMIN, body).await;
        let startups = answer.expect(200)["startups"].as_array().unwrap().clone();
        (startup, startups.len())
    };
    let (first, n) = record(1, "t1").await;
    assert_eq!(n, 1);
    assert_eq!(record(2, "t2").await.1, 2);
    let (again, n) = record(3, "t1").await;
    assert_eq!(n, 2);
    // The one that was replaced was made by nobody's preparation: it stays its owner's.
    assert_eq!(state_of(&h, &first).await, "ready");
    let path = format!("/internal/v1/artifacts/{first}?tenant_id={t}");
    h.delete(&path, API).await.expect(200);
    // The version holds the other one, and its owner cannot take it away.
    let path = format!("/internal/v1/artifacts/{again}?tenant_id={t}");
    h.delete(&path, API)
        .await
        .refused(409, "lifecycle_conflict");
    assert_eq!(state_of(&h, &again).await, "ready");
}

/// A sandbox of `node-a` that moves to `node-b`: the handoff is committed, its restore is pending.
async fn moving(h: &Harness) -> (String, NodeInstanceKey) {
    let (a, b) = (node("node-a", 1), node("node-b", 2));
    register(h, &a, "tagaaaaa").await;
    register(h, &b, "tagbbbbb").await;
    let sb = sandbox("tagaaaaa", 1);
    let create = create_migration(op(40), &sb, &b);
    h.post(OPERATIONS, API, create).await.expect(201);
    let body = handoff_body(&Commit::new(&sb, 0, 1), &a, &b, op(40));
    let answer = h.post("/internal/v1/archives/handoffs", API, body).await;
    assert_eq!(answer.expect(200)["outcome"], "committed");
    (sb, b)
}

#[tokio::test]
async fn a_delete_ends_the_recovery_of_its_sandbox_and_the_migration() {
    let h = Harness::new();
    let (sb, target) = moving(&h).await;
    let path = format!("/internal/v1/anchors/{sb}");
    let expect = json!({"kind": "active", "owner": node_json(&target), "tenancy": "1"});
    h.put(&path, API, killed(expect, 3)).await.expect(200);
    h.get(&format!("/internal/v1/handoffs/{sb}"), API)
        .await
        .refused(404, "not_found");
    let page = h.get("/internal/v1/handoffs", ADMIN).await;
    assert_eq!(page.expect(200)["recoveries"], json!([]));
    let read = h.get(&format!("{OPERATIONS}/{}", op(40)), API).await;
    assert_eq!(read.expect(200)["status"], "failed");
    assert_eq!(read.body["result"]["outcome"], "ended");
    // The target comes too late.
    let confirm = json!({
        "owner": node_json(&target), "tenancy": "1", "operation_id": op(50).to_string(),
        "mode": "paused", "execution_id": null, "activated_at_ms": START_MS, "after_commit_ms": 20
    });
    h.post(&format!("/internal/v1/handoffs/{sb}:confirm"), API, confirm)
        .await
        .refused(410, "gone");
}

/// The operation of a pause of `sandbox_id`, which the store holds.
async fn pausing(h: &Harness, sandbox_id: &str, n: u128) -> Commit {
    let mut pause = operation_of("pause", op(n), TENANT, &format!("k{n}"), "p");
    pause["sandbox_id"] = json!(sandbox_id);
    pause["deadline"] = json!(START_MS + 86_400_000);
    h.post(OPERATIONS, API, pause).await.expect(201);
    let mut commit = Commit::new(sandbox_id, 0, n);
    (commit.operation, commit.pause) = (Some(op(n)), op(n));
    commit
}

#[tokio::test]
async fn a_commit_after_its_attempt_was_given_up_fails_its_operation() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let sb = sandbox("tagaaaaa", 1);
    let commit = pausing(&h, &sb, 1).await;
    let abandon = commit.abandon(&a);
    let path = "/internal/v1/archives/abandonments";
    h.post(path, API, abandon).await.expect(200);
    // The attempt is remembered for as long past its deadline as two clocks may differ, though
    // another settlement forgets the older ones.
    h.clock.set(commit.commit_not_after + 599_000);
    let mut other = Commit::new(&sandbox("tagaaaaa", 2), 0, 2);
    other.commit_not_after = h.clock_ms() + 60_000;
    h.post(path, API, other.abandon(&a)).await.expect(200);
    let late = h.post(COMMITS, API, commit.body(&a)).await;
    assert_eq!(late.expect(200)["outcome"], "abandoned");
    let read = h.get(&format!("{OPERATIONS}/{}", op(1)), API).await;
    assert_eq!(read.expect(200)["status"], "failed");
    assert_eq!(read.body["error"]["code"], "operation_superseded");
    h.get(&format!("/internal/v1/anchors/{sb}"), API)
        .await
        .refused(404, "not_found");
}

#[tokio::test]
async fn an_archive_names_its_own_objects_beside_content() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let commit = Commit::new(&sandbox("tagaaaaa", 1), 0, 1);
    let assigned = format!("uuid7:{TENANT}-0190000000007000800000000000abcd");
    let naming = |name: &str| {
        let mut body = commit.body(&a);
        let artifact = &mut body["commit"]["artifact"];
        let listed = artifact["object_digests"].as_array_mut().unwrap();
        listed.push(json!(name));
        artifact["object_count"] = json!(3);
        let stored = artifact["copies"].as_array_mut().unwrap();
        stored.push(json!({"name": name, "copy": copy(name), "new": true}));
        body
    };
    let mixed = assigned.replace("uuid7:", "sha256:");
    h.post(COMMITS, API, naming(&mixed))
        .await
        .refused(400, "invalid_request");
    let answer = h.post(COMMITS, API, naming(&assigned)).await;
    assert_eq!(answer.expect(200)["outcome"], "committed");
    let listed = &commit.body(&a)["commit"]["artifact"]["object_digests"];
    let content = listed[0].as_str().unwrap().to_owned();
    let names = [content.as_str(), assigned.as_str()];
    assert_eq!(reached(&h, "o1", &names).await, names);
}

#[tokio::test]
async fn a_checkpoint_that_does_not_fit_its_version_is_not_recorded() {
    let h = Harness::new();
    let (t, other) = (tenant(&h, "acme").await, tenant(&h, "globex").await);
    let template = template_artifact(&t, 1);
    let body = registration(&t, "base", &template, "o1");
    h.post(TEMPLATES, API, body).await.expect(201);
    let staged = template_artifact(&t, 2);
    let mut stage = stage(&staged, op(2), "snapshot");
    stage["tenant_id"] = json!(t);
    h.post("/internal/v1/artifacts", ADMIN, stage)
        .await
        .expect(201);
    let foreign = ready_startup(&h, &other, 3).await;
    let own = ready_startup(&h, &t, 4).await;
    let with = |startup: &str, field: &str, value: Value| {
        let mut body = startup_record(&t, &template, startup);
        body["startup"][field] = value;
        body
    };
    let refused = [
        (
            startup_record(&t, &template, &staged),
            409,
            "lifecycle_conflict",
        ),
        (
            startup_record(&t, &template, &foreign),
            400,
            "invalid_request",
        ),
        (startup_record(&other, &template, &own), 404, "not_found"),
        (with(&own, "vcpus", json!(0)), 400, "invalid_request"),
        (with(&own, "mem_mib", json!(64)), 400, "invalid_request"),
        (
            with(&own, "tools_drive_digest", json!("abc")),
            400,
            "invalid_request",
        ),
    ];
    let path = "/internal/v1/templates:startup";
    for (body, status, code) in refused {
        h.post(path, ADMIN, body).await.refused(status, code);
    }
    let read = h
        .get(&format!("{TEMPLATES}/{t}/base?reader={t}"), API)
        .await;
    assert_eq!(read.expect(200)["startups"], json!([]));
    let good = startup_record(&t, &template, &own);
    let recorded = h.post(path, ADMIN, good).await;
    assert_eq!(
        recorded.expect(200)["startups"].as_array().unwrap().len(),
        1
    );
}

#[tokio::test]
async fn a_version_holds_the_checkpoints_of_eight_classes() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let template = template_artifact(&t, 1);
    let body = registration(&t, "base", &template, "o1");
    h.post(TEMPLATES, API, body).await.expect(201);
    let record = async |n: u128, class: u32| {
        let startup = ready_startup(&h, &t, n).await;
        let mut body = startup_record(&t, &template, &startup);
        body["startup"]["class"]["cpu_template"] = json!(format!("t{class}"));
        h.post("/internal/v1/templates:startup", ADMIN, body).await
    };
    for class in 1..=8 {
        record(u128::from(class), class).await.expect(200);
    }
    record(9, 9).await.refused(409, "lifecycle_conflict");
    let again = record(10, 1).await;
    assert_eq!(again.expect(200)["startups"].as_array().unwrap().len(), 8);
}

#[tokio::test]
async fn the_distributed_set_names_the_older_version_that_a_restore_still_takes() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let version = async |n: u128| {
        let template = template_artifact(&t, n);
        let body = registration(&t, "base", &template, "o1");
        h.post(TEMPLATES, API, body).await.expect(201);
        template
    };
    let prepare = async |template: &str, n: u128| {
        let startup = ready_startup(&h, &t, n).await;
        let body = startup_record(&t, template, &startup);
        let path = "/internal/v1/templates:startup";
        h.post(path, ADMIN, body).await.expect(200);
        startup
    };
    // The versions of the set, each with the checkpoints it names.
    let set = async || {
        let set = h.get("/internal/v1/templates/distributed", ADMIN).await;
        let refs = set.expect(200)["templates"].as_array().unwrap().clone();
        let mut named: Vec<(String, Vec<String>)> = refs
            .iter()
            .map(|entry| {
                let startups = entry["startups"].as_array().cloned().unwrap_or_default();
                let ids = startups.iter().map(|s| s["artifact_id"].as_str().unwrap());
                let of = entry["artifact_id"].as_str().unwrap();
                (of.to_owned(), ids.map(str::to_owned).collect())
            })
            .collect();
        named.sort();
        named
    };
    let one = version(1).await;
    assert_eq!(set().await, [(one.clone(), vec![])]);
    let first = prepare(&one, 11).await;
    assert_eq!(set().await, [(one.clone(), vec![first.clone()])]);
    let two = version(2).await;
    assert_eq!(set().await, [(one, vec![first]), (two.clone(), vec![])]);
    let second = prepare(&two, 12).await;
    assert_eq!(set().await, [(two, vec![second])]);
}

/// Who reads the set twice finds a change where there is one, and nowhere else.
#[tokio::test]
async fn the_distributed_set_has_one_order_whatever_came_first() {
    let h = Harness::new();
    let mut owners = [tenant(&h, "acme").await, tenant(&h, "globex").await];
    owners.sort();
    let mut told = Vec::new();
    for (n, owner) in [(1, &owners[1]), (2, &owners[0])] {
        let template = template_artifact(owner, n);
        let body = registration(owner, "python", &template, "o1");
        h.post(TEMPLATES, API, body).await.expect(201);
        let mut startups = Vec::new();
        for (class, m) in [("t9", 10 * n), ("t1", 10 * n + 1)] {
            let startup = ready_startup(&h, owner, m).await;
            let mut body = startup_record(owner, &template, &startup);
            body["startup"]["class"]["cpu_template"] = json!(class);
            let path = "/internal/v1/templates:startup";
            h.post(path, ADMIN, body).await.expect(200);
            startups.insert(0, startup);
        }
        told.insert(0, (template, startups));
    }
    let set = h.get("/internal/v1/templates/distributed", ADMIN).await;
    let set = set.expect(200)["templates"].clone();
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    let of = |entry: &Value| {
        let startups = entry["startups"].as_array().unwrap().iter();
        let startups = startups.map(|s| text(&s["artifact_id"]));
        (text(&entry["artifact_id"]), startups.collect::<Vec<_>>())
    };
    let set: Vec<_> = set.as_array().unwrap().iter().map(of).collect();
    assert_eq!(set, told);
}

#[tokio::test]
async fn a_parent_goes_once_its_last_child_went() {
    let h = Harness::new();
    let parent = ready_startup(&h, TENANT, 1).await;
    let read = h
        .get(&format!("/internal/v1/artifacts/{parent}"), ADMIN)
        .await;
    let of_parent = read.expect(200)["manifest_digest"]
        .as_str()
        .unwrap()
        .to_owned();
    let child = template_artifact(TENANT, 2);
    let mut staged = stage(&child, op(2), "snapshot");
    staged["parent_id"] = json!(parent);
    let mut body = ready(&child, op(2), "child");
    body["manifest"]["parent"] = json!(of_parent.trim_start_matches("sha256:"));
    let manifest = serde_json::from_value(body["manifest"].clone()).unwrap();
    let digest = agentrun_cp_store::logic::artifacts::manifest_digest(&manifest).unwrap();
    body["manifest_digest"] = json!(digest);
    let sealed = seal(op(2), &node("node-a", 1));
    let at = format!("/internal/v1/artifacts/{child}");
    h.post("/internal/v1/artifacts", ADMIN, staged)
        .await
        .expect(201);
    h.post(&format!("{at}:seal"), ADMIN, sealed)
        .await
        .expect(200);
    h.post(&format!("{at}:ready"), ADMIN, body)
        .await
        .expect(200);
    let end = |id: &str| format!("/internal/v1/artifacts/{id}?tenant_id={TENANT}");
    h.delete(&end(&parent), API)
        .await
        .refused(409, "lifecycle_conflict");
    h.delete(&end(&child), API).await.expect(200);
    h.delete(&end(&parent), API).await.expect(200);
    assert_eq!(state_of(&h, &parent).await, "deleting");
}

/// Three nodes, and the handoffs of `count` sandboxes from the first to the second.
async fn handed_off(h: &Harness, count: u128) -> Vec<String> {
    let nodes = [node("node-a", 1), node("node-b", 2), node("node-c", 3)];
    for (node, tag) in nodes.iter().zip(["tagaaaaa", "tagbbbbb", "tagccccc"]) {
        register(h, node, tag).await;
    }
    let mut moved = Vec::new();
    for n in 1..=count {
        let sb = sandbox("tagaaaaa", n);
        let create = create_migration(op(40 + n), &sb, &nodes[1]);
        h.post(OPERATIONS, API, create).await.expect(201);
        let commit = Commit::new(&sb, 0, n);
        let mut body = handoff_body(&commit, &nodes[0], &nodes[1], op(40 + n));
        body["request"]["handoff"]["restore_operation_id"] = json!(op(60 + n).to_string());
        let answer = h.post("/internal/v1/archives/handoffs", API, body).await;
        assert_eq!(answer.expect(200)["outcome"], "committed");
        moved.push(sb);
    }
    moved
}

#[tokio::test]
async fn a_damaged_recovery_is_refused_and_hides_no_other() {
    let h = Harness::new();
    let moved = handed_off(&h, 2).await;
    h.write(|tx| {
        let key = [Cell::text(&moved[0])];
        let mut row = tx.get(Table::Handoffs, &key, Lock::Update)?.unwrap();
        let mut body: Value = serde_json::from_str(row.text("body")?).unwrap();
        body.as_object_mut().unwrap().remove("plan");
        row.set("body", body.to_string())?;
        tx.update(&row)
    })
    .unwrap();
    let path = |sb: &str| format!("/internal/v1/handoffs/{sb}");
    let read = h.get(&path(&moved[0]), API).await;
    read.refused(500, "internal");
    h.get(&path(&moved[1]), API).await.expect(200);
    let page = h.get("/internal/v1/handoffs", ADMIN).await;
    let listed = page.expect(200)["recoveries"].as_array().unwrap().clone();
    let of: Vec<&Value> = listed.iter().map(|r| &r["sandbox_id"]).collect();
    assert_eq!(of, [&json!(moved[1])]);
}

#[tokio::test]
async fn a_recovery_goes_on_after_a_restart_of_the_store() {
    let h = Harness::new();
    let moved = handed_off(&h, 1).await;
    let (at, anchor) = (
        format!("/internal/v1/handoffs/{}", moved[0]),
        format!("/internal/v1/anchors/{}", moved[0]),
    );
    let before = [h.get(&at, API).await.body, h.get(&anchor, API).await.body];
    let h = h.restarted();
    let after = [h.get(&at, API).await.body, h.get(&anchor, API).await.body];
    assert_eq!(after, before);
    let confirm = json!({
        "owner": node_json(&node("node-b", 2)), "tenancy": "1", "operation_id": op(61).to_string(),
        "mode": "paused", "execution_id": null, "activated_at_ms": START_MS, "after_commit_ms": 20
    });
    h.post(&format!("{at}:confirm"), API, confirm)
        .await
        .expect(200);
    let anchor = h.get(&anchor, API).await;
    assert_eq!(anchor.expect(200)["pending"], json!(null));
}

#[tokio::test]
async fn an_archive_that_its_anchor_holds_owes_no_node_a_release() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let commit = Commit::new(&sandbox("tagaaaaa", 1), 0, 1);
    h.post(COMMITS, API, commit.body(&a)).await.expect(200);
    let owed = h.read(|tx| tx.count(Table::NodeNotices, &[] as &[Cond]));
    assert_eq!(owed.unwrap(), 0);
}
