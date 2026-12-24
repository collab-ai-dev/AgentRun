#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Every route of the store API, against SQLite, through HTTP with each route's role.

mod support;

use agentrun_internal_api::models::NodeInstanceKey;
use axum::http::Method;
use serde_json::{Value, json};
use support::*;

// ---- authentication and roles

#[tokio::test]
async fn health_needs_no_token_and_every_other_route_needs_its_role() {
    let h = Harness::new();
    let reply = h.call(Method::GET, "/healthz", None, None).await;
    assert_eq!(reply.status.as_u16(), 200);
    h.call(Method::GET, "/internal/v1/nodes/snapshot", None, None)
        .await
        .refused(401, "unauthenticated");
    h.get("/internal/v1/nodes/snapshot", "not-a-token-of-any-role")
        .await
        .refused(401, "unauthenticated");
    // The collector reads the admitted incarnations it delivers condemnations to.
    let collector = h.get("/internal/v1/nodes/snapshot", COLLECTOR).await;
    assert_eq!(collector.status.as_u16(), 200);
    h.get("/internal/v1/operations/pending", COLLECTOR)
        .await
        .refused(403, "forbidden");
    h.get("/internal/v1/nodes/snapshot", SCRAPER)
        .await
        .refused(403, "forbidden");
    // The admin worker reaps from the node snapshot and reconciles quota against the tenants'
    // policies; the collector reads no policy.
    for path in [
        "/internal/v1/nodes/snapshot",
        "/internal/v1/tenants/policies/snapshot",
    ] {
        let admin = h.get(path, ADMIN).await;
        assert_eq!(admin.status.as_u16(), 200, "{path}");
    }
    h.get("/internal/v1/tenants/policies/snapshot", COLLECTOR)
        .await
        .refused(403, "forbidden");
    h.get("/internal/v1/operations/pending", API)
        .await
        .refused(403, "forbidden");
    h.get("/internal/v1/no-such-route", API)
        .await
        .refused(404, "not_found");
}

#[tokio::test]
async fn the_scraper_reads_the_metrics_and_no_one_else() {
    let h = Harness::new();
    h.post("/internal/v1/tenants", API, json!({"name": "acme"}))
        .await
        .expect(201);
    let reply = h.get("/internal/v1/metrics", SCRAPER).await;
    reply.expect(200);
    let text = reply.body.as_str().unwrap();
    assert!(
        text.contains("agentrun_control_store_calls_total"),
        "{text}"
    );
    h.get("/internal/v1/metrics", API)
        .await
        .refused(403, "forbidden");
}

#[tokio::test]
async fn a_body_that_breaks_its_model_is_refused() {
    let h = Harness::new();
    h.post("/internal/v1/tenants", API, json!({"name": "Not Valid"}))
        .await
        .refused(400, "invalid_request");
    h.post(
        "/internal/v1/tenants",
        API,
        json!({"name": "ok", "extra": 1}),
    )
    .await
    .refused(400, "invalid_request");
    let reply = h
        .call(
            Method::POST,
            "/internal/v1/tenants",
            Some(API),
            Some(Value::String("x".into())),
        )
        .await;
    reply.refused(400, "invalid_request");
}

// ---- tenants and policies

#[tokio::test]
async fn a_tenant_is_registered_once_by_name() {
    let h = Harness::new();
    let first = h
        .post("/internal/v1/tenants", API, json!({"name": "acme"}))
        .await;
    let record = first.expect(201).clone();
    assert_eq!(record["name"], "acme");
    let id = record["tenant_id"].as_str().unwrap();
    assert_eq!(id.len(), 8);
    assert!(
        id.bytes()
            .all(|b| b.is_ascii_digit() || b.is_ascii_lowercase())
    );
    let again = h
        .post("/internal/v1/tenants", API, json!({"name": "acme"}))
        .await;
    assert_eq!(again.expect(200), &record);
    let other = h
        .post("/internal/v1/tenants", API, json!({"name": "other"}))
        .await;
    assert_ne!(other.expect(201)["tenant_id"], record["tenant_id"]);
}

#[tokio::test]
async fn a_policy_moves_the_snapshot_revision_and_a_poll_holding_it_answers_304() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let snapshot = h.get("/internal/v1/tenants/policies/snapshot", API).await;
    let body = snapshot.expect(200).clone();
    assert_eq!(body["revision"], 0);
    assert!(
        snapshot
            .headers
            .get("agentrun-template-generation")
            .is_some()
    );
    let etag = snapshot
        .headers
        .get("etag")
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(etag, "\"0\"");
    let policy = h
        .post(
            "/internal/v1/tenants/policies",
            API,
            tenant_policy(&t, "grants"),
        )
        .await;
    let stored = policy.expect(200);
    assert_eq!(stored["updated_at"], START_MS);
    let unchanged = h
        .call_with(
            Method::GET,
            "/internal/v1/tenants/policies/snapshot",
            Some(API),
            None,
            &[("if-none-match", &etag)],
        )
        .await;
    let changed = unchanged.expect(200).clone();
    assert!(changed["revision"].as_u64().unwrap() > 0);
    assert_eq!(changed["policies"].as_array().unwrap().len(), 1);
    let held = format!("\"{}\"", changed["revision"]);
    let not_modified = h
        .call_with(
            Method::GET,
            "/internal/v1/tenants/policies/snapshot",
            Some(API),
            None,
            &[("if-none-match", &held)],
        )
        .await;
    assert_eq!(not_modified.status.as_u16(), 304);
    assert_eq!(not_modified.body, Value::Null);
    assert!(
        not_modified
            .headers
            .get("agentrun-template-generation")
            .is_some()
    );
    // A policy for a tenant that does not exist.
    h.post(
        "/internal/v1/tenants/policies",
        API,
        tenant_policy("zzzzzzzz", "none"),
    )
    .await
    .refused(404, "not_found");
}

fn profile(template: &str, count: u32, budget: Option<u64>) -> Value {
    json!({"source": {"kind": "boot", "template": template}, "count": count, "budget": budget})
}

#[tokio::test]
async fn warm_profiles_are_bounded_by_their_budget_and_their_number() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let path = |id: &str| format!("/internal/v1/tenants/{t}/warm-profiles/{id}");
    let p = h
        .put(&path("p0"), API, profile(&format!("{t}/a"), 4, Some(10)))
        .await;
    assert_eq!(p.expect(200)["count"], 4);
    h.put(&path("p1"), API, profile(&format!("{t}/a"), 1, Some(10)))
        .await
        .refused(409, "lifecycle_conflict");
    h.put(&path("p1"), API, profile(&format!("{t}/b"), 7, Some(10)))
        .await
        .refused(429, "quota_exceeded");
    h.put(&path("p1"), API, profile(&format!("{t}/b"), 6, Some(10)))
        .await
        .expect(200);
    // Over a lowered budget a count may still go down.
    h.put(&path("p1"), API, profile(&format!("{t}/b"), 5, Some(3)))
        .await
        .expect(200);
    h.put(&path("p1"), API, profile(&format!("{t}/b"), 6, Some(3)))
        .await
        .refused(429, "quota_exceeded");
    for i in 2..8 {
        h.put(
            &path(&format!("p{i}")),
            API,
            profile(&format!("{t}/c{i}"), 1, None),
        )
        .await
        .expect(200);
    }
    h.put(&path("p8"), API, profile(&format!("{t}/c8"), 1, None))
        .await
        .refused(429, "quota_exceeded");
    let snapshot = h.get("/internal/v1/tenants/policies/snapshot", API).await;
    let body = snapshot.expect(200);
    assert_eq!(body["warm_profiles"].as_array().unwrap().len(), 8);
    assert_eq!(body["warm_templates"].as_array().unwrap().len(), 8);
    assert!(
        body["warm_templates"][0]["record"].is_null(),
        "no template is registered"
    );
    let removed = h.delete(&path("p7"), API).await;
    assert_eq!(removed.expect(200)["id"], "p7");
    h.delete(&path("p7"), API).await.refused(404, "not_found");
    h.put(
        "/internal/v1/tenants/zzzzzzzz/warm-profiles/p0",
        API,
        profile("x/y", 1, None),
    )
    .await
    .refused(404, "not_found");
}

#[tokio::test]
async fn the_warm_controller_records_and_clears_a_profile_failure() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let path = format!("/internal/v1/tenants/{t}/warm-profiles/p0");
    h.put(&path, API, profile(&format!("{t}/a"), 1, None))
        .await
        .expect(200);
    let failure =
        json!({"failure": {"reason": "create_failed", "message": "x".repeat(600), "at": 5}});
    let failed = h.put(&format!("{path}/failure"), ADMIN, failure).await;
    let body = failed.expect(200);
    assert_eq!(body["last_failure"]["reason"], "create_failed");
    assert_eq!(body["last_failure"]["message"].as_str().unwrap().len(), 512);
    let snapshot = h.get("/internal/v1/tenants/policies/snapshot", API).await;
    assert_eq!(
        snapshot.expect(200)["warm_profiles"][0]["last_failure"]["reason"],
        "create_failed"
    );
    let cleared = h
        .put(&format!("{path}/failure"), ADMIN, json!({"failure": null}))
        .await;
    assert!(cleared.expect(200)["last_failure"].is_null());
    h.put(&format!("{path}/failure"), API, json!({"failure": null}))
        .await
        .refused(403, "forbidden");
}

// ---- nodes and tenures

#[tokio::test]
async fn a_registration_binds_the_tag_and_withdraws_the_older_incarnation() {
    let h = Harness::new();
    let a1 = node("node-a", 1);
    let a2 = node("node-a", 2);
    let b = node("node-b", 3);
    let reply = h
        .post(
            "/internal/v1/registry/nodes",
            API,
            node_record(&a1, "tagaaaaa"),
        )
        .await;
    let record = reply.expect(200);
    assert_eq!(record["admitted"], true);
    assert_eq!(record["last_contact_at"], START_MS);
    h.post(
        "/internal/v1/registry/nodes",
        API,
        node_record(&b, "tagaaaaa"),
    )
    .await
    .refused(409, "node_tag_taken");
    h.post(
        "/internal/v1/registry/nodes",
        API,
        node_record(&a2, "tagbbbbb"),
    )
    .await
    .refused(409, "node_tag_conflict");
    h.post(
        "/internal/v1/registry/nodes",
        API,
        node_record(&a2, "tagaaaaa"),
    )
    .await
    .expect(200);
    let snapshot = h.get("/internal/v1/nodes/snapshot", API).await;
    let nodes = snapshot.expect(200)["nodes"].as_array().unwrap().clone();
    assert_eq!(nodes.len(), 2);
    let admitted: Vec<_> = nodes
        .iter()
        .map(|n| n["admitted"].as_bool().unwrap())
        .collect();
    assert_eq!(admitted, [false, true]);
    // A withdrawn incarnation does not come back.
    h.post(
        "/internal/v1/registry/nodes",
        API,
        node_record(&a1, "tagaaaaa"),
    )
    .await
    .refused(409, "lifecycle_conflict");
    // A registration again of the admitted one is accepted.
    h.post(
        "/internal/v1/registry/nodes",
        API,
        node_record(&a2, "tagaaaaa"),
    )
    .await
    .expect(200);
}

#[tokio::test]
async fn the_admin_worker_retires_an_exact_incarnation() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let path = format!(
        "/internal/v1/registry/nodes/node-a/incarnations/{}",
        a.instance_uid
    );
    let retired = h.delete(&path, ADMIN).await;
    assert_eq!(retired.expect(200)["admitted"], false);
    assert_eq!(h.delete(&path, ADMIN).await.expect(200)["admitted"], false);
    h.delete(
        "/internal/v1/registry/nodes/node-a/incarnations/not-a-uuid",
        ADMIN,
    )
    .await
    .refused(400, "invalid_request");
    h.delete(
        &format!(
            "/internal/v1/registry/nodes/node-z/incarnations/{}",
            a.instance_uid
        ),
        ADMIN,
    )
    .await
    .refused(404, "not_found");
    h.post(
        "/internal/v1/registry/nodes",
        API,
        node_record(&a, "tagaaaaa"),
    )
    .await
    .refused(409, "lifecycle_conflict");
}

#[tokio::test]
async fn tenures_are_claimed_by_their_role_and_contact_is_fenced() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let claim = json!({"holder": "worker-1", "lease_ttl_secs": 15});
    let lease = h
        .put("/internal/v1/reap-leases/cell", ADMIN, claim.clone())
        .await;
    let lease = lease.expect(200).clone();
    assert_eq!(lease["fence"], 1);
    assert_eq!(lease["holder"], "worker-1");
    h.put("/internal/v1/reap-leases/cell", COLLECTOR, claim.clone())
        .await
        .refused(403, "forbidden");
    h.put(
        "/internal/v1/reap-leases/collector:o1",
        ADMIN,
        claim.clone(),
    )
    .await
    .refused(403, "forbidden");
    h.put("/internal/v1/reap-leases/collector:o1", COLLECTOR, claim)
        .await
        .expect(200);
    let contact = |fence: u64, at: i64| json!({"instance": node_json(&a), "cell_id": "cell", "fence": fence, "observed_at": at});
    h.clock.advance(1_000);
    let reply = h
        .post(
            "/internal/v1/nodes/contact",
            ADMIN,
            contact(1, START_MS + 1_000),
        )
        .await;
    assert_eq!(reply.status.as_u16(), 204);
    h.post(
        "/internal/v1/nodes/contact",
        ADMIN,
        contact(2, START_MS + 1_000),
    )
    .await
    .refused(409, "lifecycle_conflict");
    let snapshot = h.get("/internal/v1/nodes/snapshot", API).await;
    assert_eq!(
        snapshot.expect(200)["nodes"][0]["last_contact_at"],
        START_MS + 1_000
    );
    // An older observation does not move the contact back.
    h.post("/internal/v1/nodes/contact", ADMIN, contact(1, START_MS))
        .await;
    let snapshot = h.get("/internal/v1/nodes/snapshot", API).await;
    assert_eq!(
        snapshot.expect(200)["nodes"][0]["last_contact_at"],
        START_MS + 1_000
    );
}

#[tokio::test]
async fn the_node_watch_answers_rows_after_its_cursor() {
    let h = Harness::new();
    let first = h.get("/internal/v1/nodes/snapshot", API).await;
    let cursor = first.expect(200)["revision"].as_u64().unwrap();
    for (i, tag) in ["tagaaaaa", "tagbbbbb", "tagccccc"].iter().enumerate() {
        register(&h, &node(&format!("node-{i}"), i as u128 + 1), tag).await;
    }
    let watch = h
        .get(
            &format!("/internal/v1/nodes/watch?after={cursor}&limit=2"),
            API,
        )
        .await;
    let batch = watch.expect(200).clone();
    assert_eq!(batch["requested_after"], cursor);
    assert_eq!(batch["events"].as_array().unwrap().len(), 2);
    let next = batch["current_revision"].as_u64().unwrap();
    let rest = h
        .get(&format!("/internal/v1/nodes/watch?after={next}"), API)
        .await;
    let rest = rest.expect(200).clone();
    assert_eq!(rest["events"].as_array().unwrap().len(), 1);
    h.get("/internal/v1/nodes/watch?after=x", API)
        .await
        .refused(400, "invalid_request");
}

// ---- operations

fn create_operation(
    id: agentrun_identity::Uuid,
    tenant: &str,
    key: &str,
    digest_seed: &str,
) -> Value {
    json!({
        "operation_id": id.to_string(),
        "tenant_id": tenant,
        "idempotency_key": key,
        "request_digest": digest(digest_seed),
        "sandbox_id": null,
        "kind": "fork",
        "requested_completion": "children_terminal",
        "coordinator_plan": null,
        "artifact_stage": null,
        "children": [],
        "deadline": START_MS + 60_000
    })
}

#[tokio::test]
async fn an_operation_is_created_once_and_replayed_by_its_key() {
    let h = Harness::new();
    let id = op(1);
    let created = h
        .post(
            "/internal/v1/operations",
            API,
            create_operation(id, TENANT, "k1", "a"),
        )
        .await;
    let view = created.expect(201).clone();
    assert_eq!(view["status"], "accepted");
    assert_eq!(view["revision"], 1);
    let replay = h
        .post(
            "/internal/v1/operations",
            API,
            create_operation(id, TENANT, "k1", "a"),
        )
        .await;
    assert_eq!(replay.expect(200), &view);
    h.post(
        "/internal/v1/operations",
        API,
        create_operation(id, TENANT, "k1", "b"),
    )
    .await
    .refused(409, "idempotency_conflict");
    h.post(
        "/internal/v1/operations",
        API,
        create_operation(id, TENANT, "k2", "a"),
    )
    .await
    .refused(409, "idempotency_conflict");
    let read = h.get(&format!("/internal/v1/operations/{id}"), ADMIN).await;
    assert_eq!(read.expect(200), &view);
    h.get(&format!("/internal/v1/operations/{}", op(9)), API)
        .await
        .refused(404, "not_found");
    h.get("/internal/v1/operations/nope", API)
        .await
        .refused(400, "invalid_request");
}

fn milestone(revision: u64, holder: &str, fence: u64, status: &str) -> Value {
    json!({
        "expected_revision": revision,
        "holder": holder,
        "lease_fence": fence,
        "status": status,
        "phase": "checkpointing",
        "artifact_progress": null,
        "sandbox_progress": null,
        "children": [],
        "result": {"step": revision},
        "error": null
    })
}

#[tokio::test]
async fn a_milestone_is_fenced_by_revision_and_lease_and_survives_a_lost_reply() {
    let h = Harness::new();
    let id = op(1);
    h.post(
        "/internal/v1/operations",
        API,
        create_operation(id, TENANT, "k1", "a"),
    )
    .await
    .expect(201);
    let path = format!("/internal/v1/operations/{id}");
    h.call(
        Method::PATCH,
        &path,
        Some(ADMIN),
        Some(milestone(1, "w1", 1, "running")),
    )
    .await
    .refused(409, "lifecycle_conflict");
    let lease = h
        .post(
            &format!("{path}/lease"),
            ADMIN,
            json!({"holder": "w1", "ttl_secs": 30}),
        )
        .await;
    assert_eq!(lease.expect(200)["fence"], 1);
    let other = h
        .post(
            &format!("{path}/lease"),
            ADMIN,
            json!({"holder": "w2", "ttl_secs": 30}),
        )
        .await;
    assert_eq!(
        other.expect(200)["holder"],
        "w1",
        "another holder gets no lease"
    );
    let moved = h
        .call(
            Method::PATCH,
            &path,
            Some(ADMIN),
            Some(milestone(1, "w1", 1, "running")),
        )
        .await;
    assert_eq!(moved.expect(200)["revision"], 2);
    // The reply was lost: the same milestone again answers where it moved the operation.
    let again = h
        .call(
            Method::PATCH,
            &path,
            Some(ADMIN),
            Some(milestone(1, "w1", 1, "running")),
        )
        .await;
    assert_eq!(again.expect(200)["revision"], 2);
    h.call(
        Method::PATCH,
        &path,
        Some(ADMIN),
        Some(milestone(1, "w1", 1, "completed")),
    )
    .await
    .refused(409, "lifecycle_conflict");
    // A pass whose lease ran out writes nothing more.
    h.clock.advance(31_000);
    h.call(
        Method::PATCH,
        &path,
        Some(ADMIN),
        Some(milestone(2, "w1", 1, "completed")),
    )
    .await
    .refused(409, "lifecycle_conflict");
    let taken = h
        .post(
            &format!("{path}/lease"),
            ADMIN,
            json!({"holder": "w2", "ttl_secs": 30}),
        )
        .await;
    assert_eq!(taken.expect(200)["fence"], 2);
    let done = h
        .call(
            Method::PATCH,
            &path,
            Some(ADMIN),
            Some(milestone(2, "w2", 2, "completed")),
        )
        .await;
    assert_eq!(done.expect(200)["status"], "completed");
    h.post(
        &format!("{path}/lease"),
        ADMIN,
        json!({"holder": "w2", "ttl_secs": 30}),
    )
    .await
    .refused(409, "lifecycle_conflict");
}

#[tokio::test]
async fn pending_operations_are_read_oldest_write_first_and_failures_end_them() {
    let h = Harness::new();
    for i in 1..=3u128 {
        h.post(
            "/internal/v1/operations",
            API,
            create_operation(op(i), TENANT, &format!("k{i}"), "a"),
        )
        .await
        .expect(201);
    }
    let failure = json!({"error": {"code": "internal", "message": "deadline", "retryable": false, "request_id": op(77).to_string()}});
    let failed = h
        .post(
            &format!("/internal/v1/operations/{}/failure", op(1)),
            ADMIN,
            failure.clone(),
        )
        .await;
    assert_eq!(failed.expect(200)["status"], "failed");
    let again = h
        .post(
            &format!("/internal/v1/operations/{}/failure", op(1)),
            API,
            failure,
        )
        .await;
    assert_eq!(again.expect(200)["revision"], 2);
    let pending = h
        .get("/internal/v1/operations/pending?limit=10", ADMIN)
        .await;
    let batch = pending.expect(200);
    let ids: Vec<_> = batch["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["operation"]["operation_id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids, [op(2).to_string(), op(3).to_string()]);
    let revisions: Vec<u64> = batch["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["global_revision"].as_u64().unwrap())
        .collect();
    assert!(revisions[0] < revisions[1]);
    assert!(batch["current_revision"].as_u64().unwrap() >= revisions[1]);
}

#[tokio::test]
async fn a_migration_ends_with_where_its_sandbox_is() {
    let h = Harness::new();
    let mut body = create_operation(op(1), TENANT, "m1", "a");
    body["kind"] = json!("migrate");
    body["requested_completion"] = json!("migration_settled");
    h.post("/internal/v1/operations", API, body)
        .await
        .expect(201);
    let failure =
        json!({"reason": "no_target", "outcome": "running_on_source", "message": "no room"});
    let path = format!("/internal/v1/operations/{}/migration-failure", op(1));
    let ended = h.post(&path, API, failure.clone()).await;
    let view = ended.expect(200);
    assert_eq!(view["status"], "failed");
    assert_eq!(view["result"]["reason"], "no_target");
    assert_eq!(view["result"]["outcome"], "running_on_source");
    // A non-migration is refused.
    h.post(
        "/internal/v1/operations",
        API,
        create_operation(op(2), TENANT, "m2", "a"),
    )
    .await
    .expect(201);
    h.post(
        &format!("/internal/v1/operations/{}/migration-failure", op(2)),
        API,
        failure,
    )
    .await
    .refused(400, "invalid_request");
}

// ---- anchors and node-driven commits

#[tokio::test]
async fn an_archive_commit_writes_artifact_anchor_and_operation_in_one_transaction() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let sb = sandbox("tagaaaaa", 1);
    let pause = op(5);
    let mut create = create_operation(pause, TENANT, "pause-1", "p");
    create["kind"] = json!("pause");
    create["sandbox_id"] = json!(sb);
    create["requested_completion"] = json!("archive_committed");
    h.post("/internal/v1/operations", API, create)
        .await
        .expect(201);
    let mut commit = Commit::new(&sb, 0, 1);
    commit.pause = pause;
    commit.operation = Some(pause);
    let reply = h
        .post("/internal/v1/archives/commits", API, commit.body(&a))
        .await;
    assert_eq!(reply.expect(200)["outcome"], "committed");
    // The lost reply: the same commit answers committed and writes nothing.
    let again = h
        .post("/internal/v1/archives/commits", API, commit.body(&a))
        .await;
    assert_eq!(again.expect(200)["outcome"], "committed");
    let anchor = h.get(&format!("/internal/v1/anchors/{sb}"), API).await;
    let anchor = anchor.expect(200).clone();
    assert_eq!(anchor["state"], "archived");
    assert_eq!(anchor["artifact_id"], commit.artifact_id());
    assert_eq!(anchor["tenancy"], "0");
    let operation = h
        .get(&format!("/internal/v1/operations/{pause}"), API)
        .await;
    let operation = operation.expect(200);
    assert_eq!(operation["status"], "completed");
    assert_eq!(operation["sandbox_progress"], "archive_committed");
    let artifact = h
        .get(
            &format!(
                "/internal/v1/artifacts/{}?reader={TENANT}",
                commit.artifact_id()
            ),
            API,
        )
        .await;
    let artifact = artifact.expect(200);
    assert_eq!(artifact["state"], "ready");
    assert_eq!(artifact["recovery"]["sandbox_id"], sb);
    assert_eq!(artifact["refcount"], 1);
    h.get(
        &format!(
            "/internal/v1/artifacts/{}?reader=zzzzzzzz",
            commit.artifact_id()
        ),
        API,
    )
    .await
    .refused(404, "not_found");
    let states = h
        .post(
            "/internal/v1/anchors/states",
            ADMIN,
            json!({"sandbox_ids": [sb, sandbox("tagaaaaa", 2)]}),
        )
        .await;
    assert_eq!(states.expect(200), &json!({"archived": [sb], "ended": []}));
    let counts = h.get("/internal/v1/anchors/archived-counts", ADMIN).await;
    assert_eq!(
        counts.expect(200),
        &json!({"tenants": [{"tenant_id": TENANT, "archived": 1}]})
    );
    let archived = h
        .get(
            &format!("/internal/v1/anchors/archived?tenant_id={TENANT}"),
            API,
        )
        .await;
    assert_eq!(archived.expect(200)["anchors"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn an_archive_commit_is_refused_from_a_node_that_does_not_own_the_sandbox() {
    let h = Harness::new();
    let a = node("node-a", 1);
    let b = node("node-b", 2);
    register(&h, &a, "tagaaaaa").await;
    register(&h, &b, "tagbbbbb").await;
    let sb = sandbox("tagaaaaa", 1);
    let commit = Commit::new(&sb, 0, 1);
    let reply = h
        .post("/internal/v1/archives/commits", API, commit.body(&b))
        .await;
    assert_eq!(reply.expect(200)["outcome"], "superseded");
    let mut wrong = Commit::new(&sb, 0, 2);
    let body = {
        let mut body = wrong.body(&a);
        body["commit"]["tenancy"] = json!("1");
        body
    };
    h.post("/internal/v1/archives/commits", API, body)
        .await
        .refused(400, "invalid_request");
    wrong.commit_not_after = START_MS - 1;
    let expired = h
        .post("/internal/v1/archives/commits", API, wrong.body(&a))
        .await;
    assert_eq!(expired.expect(200)["outcome"], "expired");
    let mut far = Commit::new(&sb, 0, 3);
    far.commit_not_after = START_MS + 2 * 86_400_000;
    h.post("/internal/v1/archives/commits", API, far.body(&a))
        .await
        .refused(400, "invalid_request");
}

#[tokio::test]
async fn an_abandon_excludes_its_commit() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let sb = sandbox("tagaaaaa", 1);
    let commit = Commit::new(&sb, 0, 1);
    let abandoned = h
        .post(
            "/internal/v1/archives/abandonments",
            API,
            commit.abandon(&a),
        )
        .await;
    assert_eq!(abandoned.expect(200)["outcome"], "abandoned");
    let late = h
        .post("/internal/v1/archives/commits", API, commit.body(&a))
        .await;
    assert_eq!(late.expect(200)["outcome"], "abandoned");
    h.get(&format!("/internal/v1/anchors/{sb}"), API)
        .await
        .refused(404, "not_found");
    // Once committed, an abandon of the attempt answers committed.
    let second = Commit::new(&sb, 0, 2);
    h.post("/internal/v1/archives/commits", API, second.body(&a))
        .await
        .expect(200);
    let reply = h
        .post(
            "/internal/v1/archives/abandonments",
            API,
            second.abandon(&a),
        )
        .await;
    assert_eq!(reply.expect(200)["outcome"], "committed");
    // A repeat from another node is forbidden.
    let b = node("node-b", 2);
    register(&h, &b, "tagbbbbb").await;
    h.post(
        "/internal/v1/archives/abandonments",
        API,
        second.abandon(&b),
    )
    .await
    .refused(403, "forbidden");
}

#[tokio::test]
async fn index_batches_join_the_commit_that_names_them() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let sb = sandbox("tagaaaaa", 1);
    let commit = Commit::new(&sb, 0, 1);
    let path = format!("/internal/v1/artifacts/{}/objects", commit.artifact_id());
    let batch = json!({"caller": node_json(&a), "index": {"sandbox_id": sb, "object_digests": [digest("o1"), digest("o2")]}});
    let reply = h.post(&path, API, batch.clone()).await;
    assert_eq!(reply.status.as_u16(), 204);
    assert_eq!(h.post(&path, API, batch.clone()).await.status.as_u16(), 204);
    h.post("/internal/v1/archives/commits", API, commit.body(&a))
        .await
        .expect(200);
    let artifact = h
        .get(
            &format!("/internal/v1/artifacts/{}", commit.artifact_id()),
            ADMIN,
        )
        .await;
    let objects = artifact.expect(200)["object_digests"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(objects.len(), 3);
    assert!(objects.contains(&json!(digest("o1"))));
    // After the commit the batch writes nothing and answers OK.
    assert_eq!(h.post(&path, API, batch).await.status.as_u16(), 204);
    let other = json!({"caller": node_json(&a), "index": {"sandbox_id": sandbox("tagaaaaa", 9), "object_digests": [digest("o3")]}});
    h.post(&path, API, other)
        .await
        .refused(409, "lifecycle_conflict");
}

#[tokio::test]
async fn an_archived_resume_confirm_and_delete_run_through_the_anchor_route() {
    let h = Harness::new();
    let a = node("node-a", 1);
    let b = node("node-b", 2);
    register(&h, &a, "tagaaaaa").await;
    register(&h, &b, "tagbbbbb").await;
    let sb = sandbox("tagaaaaa", 1);
    let commit = Commit::new(&sb, 0, 1);
    h.post("/internal/v1/archives/commits", API, commit.body(&a))
        .await
        .expect(200);
    let path = format!("/internal/v1/anchors/{sb}");
    let resume = json!({
        "command": "resume",
        "expect_artifact_id": commit.artifact_id(),
        "expect_tenancy": "0",
        "target": node_json(&b),
        "operation_id": op(1).to_string(),
        "lease_until": START_MS + 900_000
    });
    let write = h.put(&path, API, resume.clone()).await;
    let write = write.expect(200).clone();
    assert_eq!(write["anchor"]["tenancy"], "1");
    assert_eq!(write["replaced"]["state"], "archived");
    let replay = h.put(&path, API, resume).await;
    assert!(replay.expect(200)["replaced"].is_null());
    let pending = h.get("/internal/v1/anchors/pending", ADMIN).await;
    assert_eq!(pending.expect(200)["anchors"].as_array().unwrap().len(), 1);
    let confirm = json!({"command": "confirm", "owner": node_json(&b), "tenancy": "1", "operation_id": op(1).to_string()});
    let confirmed = h.put(&path, ADMIN, confirm).await;
    assert!(confirmed.expect(200)["anchor"]["pending"].is_null());
    // The consumed archive is released: its kept copy is owed back to the node it left.
    let notices = h.get("/internal/v1/node-notices", ADMIN).await;
    let notices = notices.expect(200)["notices"].as_array().unwrap().clone();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0]["notice"]["kind"], "release_kept_copy");
    assert_eq!(notices[0]["notice"]["node_id"], "node-a");
    assert_eq!(notices[0]["notice"]["subject"], commit.artifact_id());
    let artifact = h
        .get(
            &format!("/internal/v1/artifacts/{}", commit.artifact_id()),
            ADMIN,
        )
        .await;
    assert_eq!(artifact.expect(200)["state"], "deleting");
    let delete = json!({
        "command": "delete",
        "expect": {"kind": "active", "owner": node_json(&b), "tenancy": "1"},
        "reason": "killed",
        "operation_id": op(2).to_string(),
        "source": null,
        "restore_spec": null,
        "expires_at": 0
    });
    let deleted = h.put(&path, API, delete.clone()).await;
    assert_eq!(deleted.expect(200)["anchor"]["state"], "deleted");
    assert_eq!(
        h.put(&path, API, delete).await.expect(200)["anchor"]["state"],
        "deleted"
    );
    let anonymous = json!({
        "command": "delete", "expect": {"kind": "absent"}, "reason": "killed",
        "operation_id": null, "source": null, "restore_spec": null, "expires_at": 0
    });
    h.put(&path, API, anonymous).await.refused(410, "gone");
    let stale = json!({"command": "confirm", "owner": node_json(&a), "tenancy": "1", "operation_id": op(1).to_string()});
    h.put(&path, API, stale).await.refused(410, "gone");
}

#[tokio::test]
async fn the_lost_node_reap_carries_its_evidence_into_the_tombstone_transaction() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let sb = sandbox("tagaaaaa", 1);
    let lease = h
        .put(
            "/internal/v1/reap-leases/cell",
            ADMIN,
            json!({"holder": "w", "lease_ttl_secs": 30}),
        )
        .await;
    lease.expect(200);
    let snapshot = h.get("/internal/v1/nodes/snapshot", API).await;
    let contact = snapshot.expect(200)["nodes"][0]["last_contact_at"]
        .as_i64()
        .unwrap();
    let delete = |fence: u64, probed_at: i64, last_contact: i64| {
        json!({
            "command": "delete",
            "expect": {"kind": "absent"},
            "reason": "expired",
            "operation_id": op(3).to_string(),
            "source": node_json(&a),
            "restore_spec": null,
            "expires_at": START_MS,
            "node_fence": {
                "instance": node_json(&a),
                "probe": {"probed_at": probed_at, "outcome": "unreachable"},
                "last_contact_at": last_contact,
                "cell_id": "cell",
                "reap_fence": fence
            }
        })
    };
    let path = format!("/internal/v1/anchors/{sb}");
    h.put(&path, ADMIN, delete(2, START_MS, contact))
        .await
        .refused(409, "lifecycle_conflict");
    h.put(&path, ADMIN, delete(1, START_MS - 6_000, contact))
        .await
        .refused(409, "lifecycle_conflict");
    h.put(&path, ADMIN, delete(1, START_MS, contact - 1))
        .await
        .refused(409, "lifecycle_conflict");
    let tomb = h.put(&path, ADMIN, delete(1, START_MS, contact)).await;
    assert_eq!(tomb.expect(200)["anchor"]["reason"], "expired");
    // A replay of the tombstone needs no fresh evidence.
    h.clock.advance(60_000);
    h.put(&path, ADMIN, delete(1, START_MS, contact))
        .await
        .expect(200);
    let states = h
        .post(
            "/internal/v1/anchors/states",
            API,
            json!({"sandbox_ids": [sb]}),
        )
        .await;
    assert_eq!(states.expect(200)["ended"], json!([sb]));
    // Tombstones go after their retention, in bounded steps.
    let prune = json!({"retention_secs": 86_400, "limit": 10});
    assert_eq!(
        h.post("/internal/v1/anchors/prune", ADMIN, prune.clone())
            .await
            .expect(200)["pruned"],
        0
    );
    h.clock.advance(86_400_000);
    assert_eq!(
        h.post("/internal/v1/anchors/prune", ADMIN, prune)
            .await
            .expect(200)["pruned"],
        1
    );
    h.get(&path, API).await.refused(404, "not_found");
}

#[tokio::test]
async fn replica_commits_and_releases_follow_the_owner() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let sb = sandbox("tagaaaaa", 1);
    let commit = |round: u64| {
        let artifact_id = checkpoint_id(&sb, 0, round_operation(&sb, 0, round));
        json!({
            "caller": node_json(&a),
            "commit": {
                "sandbox_id": sb,
                "tenancy": "0",
                "round": round,
                "artifact": archive_artifact(&artifact_id, round_operation(&sb, 0, round), &format!("r{round}")),
                "resume_mode": "memory_restore",
                "restore_spec": restore_spec(),
                "expires_at": START_MS + 3_600_000
            }
        })
    };
    let first = h
        .post("/internal/v1/replicas/commits", API, commit(1))
        .await;
    assert_eq!(first.expect(200)["outcome"], "committed");
    assert_eq!(
        h.post("/internal/v1/replicas/commits", API, commit(1))
            .await
            .expect(200)["outcome"],
        "committed"
    );
    assert_eq!(
        h.post("/internal/v1/replicas/commits", API, commit(2))
            .await
            .expect(200)["outcome"],
        "committed"
    );
    let replicated = h
        .get(
            &format!(
                "/internal/v1/anchors/replicated?node_id=node-a&instance_uid={}",
                a.instance_uid
            ),
            ADMIN,
        )
        .await;
    let anchors = replicated.expect(200)["anchors"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(anchors.len(), 1);
    assert_eq!(anchors[0]["replica"]["round"], 2);
    // The round before is released, and its replay still answers committed.
    assert_eq!(
        h.post("/internal/v1/replicas/commits", API, commit(1))
            .await
            .expect(200)["outcome"],
        "committed"
    );
    let mut wrong = commit(3);
    wrong["commit"]["artifact"]["pause_operation_id"] = json!(op(1).to_string());
    h.post("/internal/v1/replicas/commits", API, wrong)
        .await
        .refused(400, "invalid_request");
    let release = json!({"caller": node_json(&a), "release": {"sandbox_id": sb, "tenancy": "0"}});
    assert_eq!(
        h.post("/internal/v1/replicas/releases", API, release.clone())
            .await
            .expect(200)["outcome"],
        "released"
    );
    h.get(&format!("/internal/v1/anchors/{sb}"), API)
        .await
        .refused(404, "not_found");
    assert_eq!(
        h.post("/internal/v1/replicas/releases", API, release)
            .await
            .expect(200)["outcome"],
        "released"
    );
    let b = node("node-b", 2);
    register(&h, &b, "tagbbbbb").await;
    let foreign = json!({"caller": node_json(&b), "release": {"sandbox_id": sb, "tenancy": "0"}});
    assert_eq!(
        h.post("/internal/v1/replicas/releases", API, foreign)
            .await
            .expect(200)["outcome"],
        "superseded"
    );
}

// ---- handoffs

fn handoff_body(
    commit: &Commit,
    caller: &NodeInstanceKey,
    target: &NodeInstanceKey,
    migration: agentrun_identity::Uuid,
) -> Value {
    json!({
        "caller": node_json(caller),
        "request": {
            "commit": commit.request(),
            "handoff": {
                "migration_id": migration.to_string(),
                "target": node_json(target),
                "restore_operation_id": op(50).to_string(),
                "mode": {"kind": "paused"},
                "restore_lease_secs": 120,
                "retry_attempts": 3,
                "retry_window_secs": 600,
                "restore_plan": {
                    "operation_digest": digest("plan"),
                    "remote_memory": ["device"],
                    "rootfs": ["served"],
                    "network_authority": {"mandatory_epoch": 0},
                    "archive_target": "object_storage"
                }
            },
            "peers": {"root": digest("root"), "holders": [node_json(caller), node_json(target)]},
            "source_ms": 40
        }
    })
}

#[tokio::test]
async fn a_handoff_commits_assigns_and_confirms_its_target() {
    let h = Harness::new();
    let a = node("node-a", 1);
    let b = node("node-b", 2);
    let c = node("node-c", 3);
    register(&h, &a, "tagaaaaa").await;
    register(&h, &b, "tagbbbbb").await;
    register(&h, &c, "tagccccc").await;
    let sb = sandbox("tagaaaaa", 1);
    let migration = op(40);
    let mut create = create_operation(migration, TENANT, "mig", "m");
    create["kind"] = json!("migrate");
    create["sandbox_id"] = json!(sb);
    create["requested_completion"] = json!("migration_settled");
    h.post("/internal/v1/operations", API, create)
        .await
        .expect(201);
    let commit = Commit::new(&sb, 0, 1);
    let reply = h
        .post(
            "/internal/v1/archives/handoffs",
            API,
            handoff_body(&commit, &a, &b, migration),
        )
        .await;
    assert_eq!(reply.expect(200)["outcome"], "committed");
    assert_eq!(
        h.post(
            "/internal/v1/archives/handoffs",
            API,
            handoff_body(&commit, &a, &b, migration)
        )
        .await
        .expect(200)["outcome"],
        "committed"
    );
    let recovery = h.get(&format!("/internal/v1/handoffs/{sb}"), API).await;
    let recovery = recovery.expect(200).clone();
    assert_eq!(recovery["anchor"]["tenancy"], "1");
    assert_eq!(recovery["anchor"]["owner"]["node_id"], "node-b");
    assert_eq!(recovery["attempts"].as_array().unwrap().len(), 1);
    assert_eq!(recovery["mode"], "paused");
    let list = h.get("/internal/v1/handoffs", ADMIN).await;
    assert_eq!(list.expect(200)["recoveries"].as_array().unwrap().len(), 1);
    // The migration cannot be failed once its handoff has committed.
    h.post(
        &format!("/internal/v1/operations/{migration}/migration-failure"),
        API,
        json!({"reason": "aborted", "outcome": null, "message": "x"}),
    )
    .await
    .refused(409, "lifecycle_conflict");
    // A plain confirm is the recovery's: refused while the recovery exists.
    let plain = json!({"command": "confirm", "owner": node_json(&b), "tenancy": "1", "operation_id": op(50).to_string()});
    h.put(&format!("/internal/v1/anchors/{sb}"), API, plain)
        .await
        .refused(409, "anchor_superseded");
    // The target failed: revert, then assign the next candidate.
    let revert = json!({"command": "revert", "owner": node_json(&b), "tenancy": "1", "operation_id": op(50).to_string()});
    h.put(&format!("/internal/v1/anchors/{sb}"), API, revert)
        .await
        .expect(200);
    let assign = json!({"expect_tenancy": "1", "target": node_json(&c), "operation_id": op(51).to_string(), "lease_until": START_MS + 120_000});
    let assigned = h
        .post(
            &format!("/internal/v1/handoffs/{sb}:assign"),
            API,
            assign.clone(),
        )
        .await;
    assert_eq!(assigned.expect(200)["anchor"]["tenancy"], "2");
    assert!(
        h.post(&format!("/internal/v1/handoffs/{sb}:assign"), API, assign)
            .await
            .expect(200)["replaced"]
            .is_null()
    );
    let confirm = json!({
        "owner": node_json(&c), "tenancy": "2", "operation_id": op(51).to_string(),
        "mode": "paused", "execution_id": null, "activated_at_ms": START_MS, "after_commit_ms": 20
    });
    let confirmed = h
        .post(
            &format!("/internal/v1/handoffs/{sb}:confirm"),
            API,
            confirm.clone(),
        )
        .await;
    assert!(confirmed.expect(200)["anchor"]["pending"].is_null());
    assert!(
        h.post(&format!("/internal/v1/handoffs/{sb}:confirm"), API, confirm)
            .await
            .expect(200)["replaced"]
            .is_null()
    );
    h.get(&format!("/internal/v1/handoffs/{sb}"), API)
        .await
        .refused(404, "not_found");
    let view = h
        .get(&format!("/internal/v1/operations/{migration}"), API)
        .await;
    let view = view.expect(200);
    assert_eq!(view["status"], "completed");
    assert_eq!(view["result"]["outcome"], "paused_on_target");
    let artifact = h
        .get(
            &format!("/internal/v1/artifacts/{}", commit.artifact_id()),
            ADMIN,
        )
        .await;
    let artifact = artifact.expect(200);
    assert_eq!(artifact["state"], "deleting");
    assert_eq!(artifact["held"]["holders"].as_array().unwrap().len(), 2);
    let notices = h.get("/internal/v1/node-notices", ADMIN).await;
    let mut nodes: Vec<String> = notices.expect(200)["notices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["notice"]["node_id"].as_str().unwrap().to_owned())
        .collect();
    nodes.sort();
    assert_eq!(
        nodes,
        ["node-a", "node-b"],
        "every keeper but the new owner is told"
    );
}

#[tokio::test]
async fn an_exhausted_handoff_leaves_its_checkpoint_archived() {
    let h = Harness::new();
    let a = node("node-a", 1);
    let b = node("node-b", 2);
    register(&h, &a, "tagaaaaa").await;
    register(&h, &b, "tagbbbbb").await;
    let sb = sandbox("tagaaaaa", 1);
    let migration = op(40);
    let mut create = create_operation(migration, TENANT, "mig", "m");
    create["kind"] = json!("migrate");
    h.post("/internal/v1/operations", API, create)
        .await
        .expect(201);
    let commit = Commit::new(&sb, 0, 1);
    h.post(
        "/internal/v1/archives/handoffs",
        API,
        handoff_body(&commit, &a, &b, migration),
    )
    .await
    .expect(200);
    h.post(
        &format!("/internal/v1/handoffs/{sb}:exhaust"),
        API,
        json!(null),
    )
    .await
    .refused(409, "lifecycle_conflict");
    let revert = json!({"command": "revert", "owner": node_json(&b), "tenancy": "1", "operation_id": op(50).to_string()});
    h.put(&format!("/internal/v1/anchors/{sb}"), API, revert)
        .await
        .expect(200);
    let exhausted = h
        .post(
            &format!("/internal/v1/handoffs/{sb}:exhaust"),
            API,
            json!(null),
        )
        .await;
    assert_eq!(exhausted.expect(200)["anchor"]["state"], "archived");
    let view = h
        .get(&format!("/internal/v1/operations/{migration}"), API)
        .await;
    assert_eq!(view.expect(200)["result"]["outcome"], "archived");
    h.post(
        &format!("/internal/v1/handoffs/{sb}:unknown"),
        API,
        json!(null),
    )
    .await
    .refused(404, "not_found");
}

#[tokio::test]
async fn a_handoff_of_an_aborted_migration_is_superseded() {
    let h = Harness::new();
    let a = node("node-a", 1);
    let b = node("node-b", 2);
    register(&h, &a, "tagaaaaa").await;
    register(&h, &b, "tagbbbbb").await;
    let sb = sandbox("tagaaaaa", 1);
    let migration = op(40);
    let mut create = create_operation(migration, TENANT, "mig", "m");
    create["kind"] = json!("migrate");
    h.post("/internal/v1/operations", API, create)
        .await
        .expect(201);
    h.post(
        &format!("/internal/v1/operations/{migration}/migration-failure"),
        API,
        json!({"reason": "aborted", "outcome": "running_on_source", "message": "aborted"}),
    )
    .await
    .expect(200);
    let commit = Commit::new(&sb, 0, 1);
    let reply = h
        .post(
            "/internal/v1/archives/handoffs",
            API,
            handoff_body(&commit, &a, &b, migration),
        )
        .await;
    assert_eq!(reply.expect(200)["outcome"], "superseded");
}

// ---- evacuations and notices

#[tokio::test]
async fn an_evacuation_runs_until_its_sweep_ends_it() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let start = json!({"node_id": "node-a", "instance_uid": a.instance_uid.to_string(), "deadline_at": START_MS + 60_000});
    let started = h
        .post("/internal/v1/node-evacuations", API, start.clone())
        .await;
    assert_eq!(started.expect(200)["state"], "running");
    assert_eq!(
        h.post("/internal/v1/node-evacuations", API, start)
            .await
            .expect(200)["state"],
        "running"
    );
    let list = h.get("/internal/v1/node-evacuations", ADMIN).await;
    assert_eq!(list.expect(200)["evacuations"].as_array().unwrap().len(), 1);
    let progress = json!({
        "instance_uid": a.instance_uid.to_string(), "state": "running", "started": 3, "remaining": 2,
        "observed_at": START_MS, "failures": [], "failures_dropped": 0, "admission_open_since": null
    });
    let moved = h
        .post(
            "/internal/v1/node-evacuations/node-a:progress",
            ADMIN,
            progress.clone(),
        )
        .await;
    assert_eq!(moved.expect(200)["started"], 3);
    h.post(
        "/internal/v1/node-evacuations/node-a:progress",
        API,
        progress.clone(),
    )
    .await
    .refused(403, "forbidden");
    let mut done = progress;
    done["state"] = json!("completed");
    h.post("/internal/v1/node-evacuations/node-a:progress", ADMIN, done)
        .await
        .expect(200);
    let read = h.get("/internal/v1/node-evacuations/node-a", API).await;
    assert_eq!(read.expect(200)["state"], "completed");
    assert_eq!(
        h.post(
            "/internal/v1/node-evacuations/node-a:cancel",
            API,
            json!(null)
        )
        .await
        .expect(200)["state"],
        "completed"
    );
    let list = h.get("/internal/v1/node-evacuations", ADMIN).await;
    assert!(
        list.expect(200)["evacuations"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    h.get("/internal/v1/node-evacuations/node-z", API)
        .await
        .refused(404, "not_found");
    let unknown =
        json!({"node_id": "node-z", "instance_uid": a.instance_uid.to_string(), "deadline_at": 1});
    h.post("/internal/v1/node-evacuations", API, unknown)
        .await
        .refused(404, "not_found");
}

#[tokio::test]
async fn notices_are_owed_once_and_forgotten_when_answered() {
    let h = Harness::new();
    let notice = |subject: &str| json!({"kind": "cancel_fork_child", "subject": subject, "node_id": "node-a", "instance_uid": instance(1).to_string(), "tenant_id": TENANT});
    let batch = json!({"notices": [notice("s1"), notice("s2"), notice("s1")]});
    assert_eq!(
        h.post("/internal/v1/node-notices", API, batch)
            .await
            .status
            .as_u16(),
        204
    );
    let page = h.get("/internal/v1/node-notices?limit=10", ADMIN).await;
    let notices = page.expect(200)["notices"].as_array().unwrap().clone();
    assert_eq!(notices.len(), 2);
    let first = notices[0]["notice_id"].as_u64().unwrap();
    let after = h
        .get(&format!("/internal/v1/node-notices?after={first}"), ADMIN)
        .await;
    assert_eq!(after.expect(200)["notices"].as_array().unwrap().len(), 1);
    assert_eq!(
        h.delete(&format!("/internal/v1/node-notices/{first}"), ADMIN)
            .await
            .status
            .as_u16(),
        204
    );
    assert_eq!(
        h.delete(&format!("/internal/v1/node-notices/{first}"), ADMIN)
            .await
            .status
            .as_u16(),
        204
    );
    let page = h.get("/internal/v1/node-notices", ADMIN).await;
    assert_eq!(page.expect(200)["notices"].as_array().unwrap().len(), 1);
    let no_instance = json!({"notices": [{"kind": "cancel_fork_child", "subject": "s3", "node_id": "node-a", "instance_uid": null, "tenant_id": TENANT}]});
    h.post("/internal/v1/node-notices", ADMIN, no_instance)
        .await
        .refused(400, "invalid_request");
}

// ---- artifacts

fn stage(artifact_id: &str, operation: agentrun_identity::Uuid, kind: &str) -> Value {
    json!({
        "artifact_id": artifact_id,
        "tenant_id": TENANT,
        "created_by": "api",
        "kind": kind,
        "parent_id": null,
        "operation_id": operation.to_string()
    })
}

fn artifact_id(n: u128) -> String {
    format!(
        "art1-{TENANT}-{}",
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(
            0x0190_0000_0000_8000_8000_0000_0000_0000 + n
        ))
    )
}

fn seal(operation: agentrun_identity::Uuid, origin: &NodeInstanceKey) -> Value {
    json!({
        "operation_id": operation.to_string(),
        "compatibility_fingerprint": "fp",
        "cpu_template": "t1",
        "restore_format": {"family": "firecracker", "revision": 1},
        "agent_wire": "1.0",
        "memory_base": null,
        "boot_fingerprint": digest("boot"),
        "origin": node_json(origin)
    })
}

fn ready(id: &str, operation: agentrun_identity::Uuid, seed: &str) -> Value {
    let (manifest, manifest_digest) = manifest(id, "snapshot", seed);
    json!({
        "operation_id": operation.to_string(),
        "manifest": manifest,
        "manifest_digest": manifest_digest,
        "durable_locations": [format!("origin://o1/roots/{}", digest(seed))],
        "memory_chain": null,
        "rootfs_chain": null,
        "object_digests": [digest(&format!("obj-{seed}"))],
        "vcpus": 1,
        "mem_mib": 512,
        "disk_mib": 1024
    })
}

#[tokio::test]
async fn a_call_that_does_not_name_its_tenant_is_refused_and_writes_nothing() {
    let h = Harness::new();
    let id = artifact_id(1);
    let operation = op(9);
    h.post(
        "/internal/v1/artifacts",
        ADMIN,
        stage(&id, operation, "snapshot"),
    )
    .await
    .expect(201);
    let path = format!("/internal/v1/artifacts/{id}");
    // A missing tenant is never any tenant: absent, under a name nobody reads, or twice.
    for query in [
        "".to_owned(),
        "?".to_owned(),
        format!("??tenant_id={TENANT}"),
        format!("?reader={TENANT}"),
        format!("?tenant_id={TENANT}&x=1"),
        format!("?tenant_id={TENANT}&tenant_id=zzzzzzzz"),
    ] {
        h.delete(&format!("{path}{query}"), API)
            .await
            .refused(400, "invalid_request");
        h.delete(&format!("/internal/v1/toolkits/{id}{query}"), API)
            .await
            .refused(400, "invalid_request");
    }
    // An API server's read names its reader on every route that applies the access rule.
    for path in [
        path.clone(),
        format!("/internal/v1/templates/{TENANT}/base"),
        format!("/internal/v1/templates/{TENANT}/base/versions"),
    ] {
        for query in [String::new(), format!("??reader={TENANT}")] {
            h.get(&format!("{path}{query}"), API)
                .await
                .refused(400, "invalid_request");
        }
    }
    let kept = h.get(&path, ADMIN).await;
    assert_eq!(kept.expect(200)["state"], "staging");
    // The route deletes snapshots: a toolkit under it is absent, as another tenant's is.
    let toolkit = artifact_id(2);
    let mut staged = stage(&toolkit, op(10), "toolkit");
    staged["toolkit"] = json!({"owner": {"uid": 0, "gid": 0}, "pushed": false});
    h.post("/internal/v1/artifacts", ADMIN, staged)
        .await
        .expect(201);
    h.delete(
        &format!("/internal/v1/artifacts/{toolkit}?tenant_id={TENANT}"),
        API,
    )
    .await
    .refused(404, "not_found");
}

#[tokio::test]
async fn an_artifact_is_staged_sealed_made_ready_read_and_deleted() {
    let h = Harness::new();
    let a = node("node-a", 1);
    let id = artifact_id(1);
    let operation = op(9);
    let staged = h
        .post(
            "/internal/v1/artifacts",
            ADMIN,
            stage(&id, operation, "snapshot"),
        )
        .await;
    assert_eq!(staged.expect(201)["state"], "staging");
    assert_eq!(
        h.post(
            "/internal/v1/artifacts",
            API,
            stage(&id, operation, "snapshot")
        )
        .await
        .expect(201)["state"],
        "staging"
    );
    h.post(
        "/internal/v1/artifacts",
        ADMIN,
        stage(&id, op(8), "snapshot"),
    )
    .await
    .refused(409, "lifecycle_conflict");
    h.post(
        &format!("/internal/v1/artifacts/{id}:ready"),
        ADMIN,
        ready(&id, operation, "s"),
    )
    .await
    .refused(409, "lifecycle_conflict");
    h.post(
        &format!("/internal/v1/artifacts/{id}:seal"),
        ADMIN,
        seal(op(8), &a),
    )
    .await
    .refused(409, "lifecycle_conflict");
    let sealed = h
        .post(
            &format!("/internal/v1/artifacts/{id}:seal"),
            ADMIN,
            seal(operation, &a),
        )
        .await;
    assert_eq!(sealed.expect(200)["state"], "sealed");
    assert_eq!(
        h.post(
            &format!("/internal/v1/artifacts/{id}:seal"),
            ADMIN,
            seal(operation, &a)
        )
        .await
        .expect(200)["state"],
        "sealed"
    );
    h.get(&format!("/internal/v1/artifacts/{id}?reader={TENANT}"), API)
        .await
        .refused(404, "not_found");
    let mut bad = ready(&id, operation, "s");
    bad["manifest_digest"] = json!(digest("wrong"));
    h.post(&format!("/internal/v1/artifacts/{id}:ready"), ADMIN, bad)
        .await
        .refused(400, "invalid_request");
    let readied = h
        .post(
            &format!("/internal/v1/artifacts/{id}:ready"),
            ADMIN,
            ready(&id, operation, "s"),
        )
        .await;
    let record = readied.expect(200).clone();
    assert_eq!(record["state"], "ready");
    assert!(record["ready_revision"].as_u64().unwrap() > 0);
    assert_eq!(
        h.post(
            &format!("/internal/v1/artifacts/{id}:ready"),
            ADMIN,
            ready(&id, operation, "s")
        )
        .await
        .expect(200)["ready_revision"],
        record["ready_revision"]
    );
    h.post(
        &format!("/internal/v1/artifacts/{id}:shine"),
        ADMIN,
        json!({}),
    )
    .await
    .refused(404, "not_found");
    let read = h
        .get(&format!("/internal/v1/artifacts/{id}?reader={TENANT}"), API)
        .await;
    assert_eq!(
        read.expect(200)["manifest_digest"],
        record["manifest_digest"]
    );
    h.get(&format!("/internal/v1/artifacts/{id}"), API)
        .await
        .refused(400, "invalid_request");
    let listed = h
        .post(
            "/internal/v1/artifacts/query",
            API,
            json!({"tenant_id": TENANT, "kind": "snapshot"}),
        )
        .await;
    assert_eq!(listed.expect(200)["artifacts"].as_array().unwrap().len(), 1);
    let none = h
        .post(
            "/internal/v1/artifacts/query",
            API,
            json!({"tenant_id": TENANT, "kind": "rootfs"}),
        )
        .await;
    assert!(none.expect(200)["artifacts"].as_array().unwrap().is_empty());
    h.delete(
        &format!("/internal/v1/artifacts/{id}?tenant_id=zzzzzzzz"),
        API,
    )
    .await
    .refused(404, "not_found");
    let deleted = h
        .delete(
            &format!("/internal/v1/artifacts/{id}?tenant_id={TENANT}"),
            API,
        )
        .await;
    assert_eq!(deleted.expect(200)["state"], "deleting");
    assert_eq!(
        h.delete(
            &format!("/internal/v1/artifacts/{id}?tenant_id={TENANT}"),
            API
        )
        .await
        .expect(200)["state"],
        "deleting"
    );
    h.get(&format!("/internal/v1/artifacts/{id}?reader={TENANT}"), API)
        .await
        .refused(404, "not_found");
}

#[tokio::test]
async fn an_operation_stages_its_artifact_in_its_own_transaction() {
    let h = Harness::new();
    let id = artifact_id(2);
    let mut create = create_operation(op(1), TENANT, "fork", "f");
    create["artifact_stage"] = stage(&id, op(1), "snapshot");
    h.post("/internal/v1/operations", API, create)
        .await
        .expect(201);
    let artifact = h.get(&format!("/internal/v1/artifacts/{id}"), ADMIN).await;
    let record = artifact.expect(200);
    assert_eq!(record["state"], "staging");
    assert_eq!(record["refcount"], 1, "the staging operation's reference");
    let mut other = create_operation(op(2), TENANT, "fork2", "f");
    other["artifact_stage"] = stage(&artifact_id(3), op(3), "snapshot");
    h.post("/internal/v1/operations", API, other)
        .await
        .refused(400, "invalid_request");
    h.get(&format!("/internal/v1/operations/{}", op(2)), API)
        .await
        .refused(404, "not_found");
}

#[tokio::test]
async fn a_referenced_artifact_is_not_deleted() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let sb = sandbox("tagaaaaa", 1);
    let commit = Commit::new(&sb, 0, 1);
    h.post("/internal/v1/archives/commits", API, commit.body(&a))
        .await
        .expect(200);
    h.delete(
        &format!(
            "/internal/v1/artifacts/{}?tenant_id={TENANT}",
            commit.artifact_id()
        ),
        API,
    )
    .await
    .refused(409, "lifecycle_conflict");
}

// ---- collection

#[tokio::test]
async fn a_condemnation_is_recorded_decided_and_purged_under_the_origin_tenure() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    // One live record and one released one.
    let live = artifact_id(1);
    let gone = artifact_id(2);
    for (id, n) in [(&live, 1u128), (&gone, 2u128)] {
        h.post(
            "/internal/v1/artifacts",
            ADMIN,
            stage(id, op(n), "snapshot"),
        )
        .await
        .expect(201);
        h.post(
            &format!("/internal/v1/artifacts/{id}:seal"),
            ADMIN,
            seal(op(n), &a),
        )
        .await
        .expect(200);
        h.post(
            &format!("/internal/v1/artifacts/{id}:ready"),
            ADMIN,
            ready(id, op(n), &format!("s{n}")),
        )
        .await
        .expect(200);
    }
    h.delete(
        &format!("/internal/v1/artifacts/{gone}?tenant_id={TENANT}"),
        API,
    )
    .await
    .expect(200);
    let live_key = format!("blobs/{}", digest("obj-s1"));
    let gone_key = format!("blobs/{}", digest("obj-s2"));
    let stray_key = format!("blobs/{}", digest("stray"));
    let reached = h
        .post(
            "/internal/v1/origins/o1/reached",
            COLLECTOR,
            json!({"keys": [live_key, gone_key, stray_key]}),
        )
        .await;
    assert_eq!(reached.expect(200)["reached"], json!([live_key]));
    let lease = h
        .put(
            "/internal/v1/reap-leases/collector:o1",
            COLLECTOR,
            json!({"holder": "c1", "lease_ttl_secs": 60}),
        )
        .await;
    assert_eq!(lease.expect(200)["fence"], 1);
    h.clock.advance(1_000);
    let record = json!({
        "holder": "c1", "fence": 1, "mode": "enforce", "listed_at": START_MS,
        "deleted_before": START_MS + 1_000, "candidates": [live_key, gone_key, stray_key]
    });
    h.post("/internal/v1/origins/o1/condemnations", COLLECTOR, json!({"holder": "c1", "fence": 2, "mode": "enforce", "listed_at": 1, "deleted_before": 1, "candidates": []}))
        .await
        .refused(409, "lifecycle_conflict");
    let condemned = h
        .post(
            "/internal/v1/origins/o1/condemnations",
            COLLECTOR,
            record.clone(),
        )
        .await;
    let c = condemned.expect(200).clone();
    assert_eq!(c["condemnation_id"], 1);
    assert_eq!(
        c["candidates"],
        json!([gone_key, stray_key]),
        "what a record reaches is dropped"
    );
    assert_eq!(c["artifacts"], json!([gone]));
    assert_eq!(
        h.post("/internal/v1/origins/o1/condemnations", COLLECTOR, record)
            .await
            .expect(200),
        &c
    );
    let gone_record = h
        .get(&format!("/internal/v1/artifacts/{gone}"), ADMIN)
        .await;
    assert_eq!(gone_record.expect(200)["state"], "purging");
    let list = h
        .get("/internal/v1/origins/o1/condemnations", COLLECTOR)
        .await;
    assert_eq!(
        list.expect(200)["condemnations"].as_array().unwrap().len(),
        1
    );
    // The decision needs exactly the admitted incarnations.
    let path = "/internal/v1/origins/o1/condemnations/1";
    h.put(
        &format!("{path}/decision"),
        COLLECTOR,
        json!({"holder": "c1", "fence": 1, "acknowledged": [], "claimed": []}),
    )
    .await
    .refused(409, "lifecycle_conflict");
    let decided = h
        .put(&format!("{path}/decision"), COLLECTOR, json!({"holder": "c1", "fence": 1, "acknowledged": [node_json(&a)], "claimed": [stray_key]}))
        .await;
    let decided = decided.expect(200).clone();
    assert_eq!(decided["state"], "decided");
    assert_eq!(decided["doomed"], json!([gone_key]));
    let nodes_hold = h.get("/internal/v1/decided-condemnations", API).await;
    assert_eq!(
        nodes_hold.expect(200)["condemnations"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let purged = h
        .put(
            &format!("{path}/purge"),
            COLLECTOR,
            json!({"holder": "c1", "fence": 1, "deleted": true}),
        )
        .await;
    assert_eq!(purged.expect(200)["state"], "purged");
    assert_eq!(
        h.put(
            &format!("{path}/purge"),
            COLLECTOR,
            json!({"holder": "c1", "fence": 1, "deleted": true})
        )
        .await
        .expect(200)["deleted"],
        true
    );
    let gone_record = h
        .get(&format!("/internal/v1/artifacts/{gone}"), ADMIN)
        .await;
    let gone_record = gone_record.expect(200);
    assert_eq!(gone_record["state"], "purged");
    assert_eq!(gone_record["purges"][0]["purged"], true);
    let none = h.get("/internal/v1/decided-condemnations", API).await;
    assert!(
        none.expect(200)["condemnations"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    h.put(
        "/internal/v1/origins/o1/condemnations/x/purge",
        COLLECTOR,
        json!({"holder": "c1", "fence": 1, "deleted": true}),
    )
    .await
    .refused(400, "invalid_request");
    h.get("/internal/v1/origins/o1/condemnations", API)
        .await
        .refused(403, "forbidden");
}

// ---- templates

fn registration(owner: &str, name: &str, id: &str, origin: &str) -> Value {
    json!({
        "runtime": {"system": "linux", "architecture": "x86_64"},
        "artifact_id": id,
        "owner": owner,
        "name": name,
        "created_by": "operator",
        "backend": "simulated",
        "manifest_digest": digest(&format!("m-{id}")),
        "origin": origin,
        "durable_location": format!("origin://{origin}/roots/{}", digest(id)),
        "object_digests": [digest(&format!("layer-{id}"))],
        "virtual_size": 1024
    })
}

fn template_artifact(owner: &str, n: u128) -> String {
    format!(
        "art1-{owner}-{}",
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(
            0x0190_0000_0000_7000_8000_0000_0000_0000 + n
        ))
    )
}

#[tokio::test]
async fn templates_are_registered_read_distributed_and_deleted_by_version() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let other = tenant(&h, "other").await;
    let first = h
        .post(
            "/internal/v1/templates",
            API,
            registration(&t, "base", &template_artifact(&t, 1), "o1"),
        )
        .await;
    let first = first.expect(201).clone();
    assert_eq!(first["version"], 1);
    assert_eq!(first["created"], true);
    assert_eq!(
        first["distribution"], "hot",
        "a first registration gives its name hot"
    );
    let same = h
        .post(
            "/internal/v1/templates",
            API,
            registration(&t, "base", &template_artifact(&t, 1), "o1"),
        )
        .await;
    assert_eq!(same.expect(200)["version"], 1);
    let second = h
        .post(
            "/internal/v1/templates",
            API,
            registration(&t, "base", &template_artifact(&t, 2), "o2"),
        )
        .await;
    assert_eq!(second.expect(201)["version"], 2);
    let read = h
        .get(&format!("/internal/v1/templates/{t}/base?reader={t}"), API)
        .await;
    assert_eq!(read.expect(200)["version"], 2);
    let v1 = h
        .get(
            &format!("/internal/v1/templates/{t}/base?reader={t}&version=1"),
            API,
        )
        .await;
    assert_eq!(v1.expect(200)["version"], 1);
    h.get(
        &format!("/internal/v1/templates/{t}/base?reader={other}"),
        API,
    )
    .await
    .refused(404, "not_found");
    let versions = h
        .get(
            &format!("/internal/v1/templates/{t}/base/versions?reader={t}&limit=1"),
            API,
        )
        .await;
    let page = versions.expect(200).clone();
    assert_eq!(page["templates"].as_array().unwrap().len(), 1);
    assert_eq!(page["next"], "1");
    let rest = h
        .get(
            &format!("/internal/v1/templates/{t}/base/versions?reader={t}&after=1"),
            API,
        )
        .await;
    assert_eq!(rest.expect(200)["templates"][0]["version"], 2);
    let names = h
        .get(&format!("/internal/v1/templates?owner={t}"), API)
        .await;
    assert_eq!(names.expect(200)["templates"].as_array().unwrap().len(), 1);
    let catalog = h.get("/internal/v1/template-catalog", API).await;
    let catalog = catalog.expect(200).clone();
    assert_eq!(catalog["entries"].as_array().unwrap().len(), 1);
    assert_eq!(catalog["entries"][0]["latest"]["record"]["version"], 2);
    let generation = catalog["generation"].as_u64().unwrap();
    assert!(generation > 0);
    let changes = h
        .get(
            &format!("/internal/v1/template-catalog/changes?generation={generation}"),
            API,
        )
        .await;
    assert!(
        changes.expect(200)["entries"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let distribute =
        json!({"reader": t, "distribution": "full", "flat_disk": true, "flat_memory": false});
    let set = h
        .put(
            &format!("/internal/v1/templates/{t}/base/distribution"),
            API,
            distribute,
        )
        .await;
    assert_eq!(set.expect(200)["distribution"], "full");
    let distributed = h.get("/internal/v1/templates/distributed", ADMIN).await;
    let refs = distributed.expect(200)["templates"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(refs.len(), 1);
    assert_eq!(refs[0]["level"], "full");
    assert_eq!(refs[0]["flat_disk"], true);
    let changes = h
        .get(
            &format!("/internal/v1/template-catalog/changes?generation={generation}"),
            API,
        )
        .await;
    let changes = changes.expect(200);
    assert_eq!(changes["entries"].as_array().unwrap().len(), 1);
    assert_eq!(changes["complete"], true);
    h.put(
        &format!("/internal/v1/templates/{t}/base/distribution"),
        API,
        json!({"reader": other, "distribution": null, "flat_disk": false, "flat_memory": false}),
    )
    .await
    .refused(404, "not_found");
    // A settled form is refused at a level that does not hold what it is made from.
    for (level, flat_disk, flat_memory) in [
        (json!("hot"), true, false),
        (json!("head"), true, false),
        (json!(null), true, false),
        (json!("disk"), false, true),
        (json!("hot"), false, true),
    ] {
        h.put(
            &format!("/internal/v1/templates/{t}/base/distribution"),
            API,
            json!({"reader": t, "distribution": level, "flat_disk": flat_disk, "flat_memory": flat_memory}),
        )
        .await
        .refused(400, "invalid_request");
    }
    h.delete(&format!("/internal/v1/templates/{t}/base?version=2"), API)
        .await
        .refused(409, "lifecycle_conflict");
    let deleted = h
        .delete(&format!("/internal/v1/templates/{t}/base?version=1"), API)
        .await;
    assert_eq!(deleted.expect(200)["version"], 1);
    let v1 = h
        .get(
            &format!("/internal/v1/artifacts/{}", template_artifact(&t, 1)),
            ADMIN,
        )
        .await;
    assert_eq!(v1.expect(200)["state"], "deleting");
    // A deleted version keeps its number and nothing else: it is not read and not listed.
    h.get(
        &format!("/internal/v1/templates/{t}/base?reader={t}&version=1"),
        API,
    )
    .await
    .refused(404, "not_found");
    let left = h
        .get(
            &format!("/internal/v1/templates/{t}/base/versions?reader={t}&limit=10"),
            API,
        )
        .await;
    let left: Vec<u64> = left.expect(200)["templates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["version"].as_u64().unwrap())
        .collect();
    assert_eq!(left, vec![2]);
    h.delete(&format!("/internal/v1/templates/{t}/base"), API)
        .await
        .refused(400, "invalid_request");
    let third = h
        .post(
            "/internal/v1/templates",
            API,
            registration(&t, "base", &template_artifact(&t, 3), "o3"),
        )
        .await;
    assert_eq!(
        third.expect(201)["version"],
        3,
        "a version number is never reused"
    );
}

#[tokio::test]
async fn the_admin_worker_registers_a_published_version() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let published = registration(&t, "layered", &template_artifact(&t, 1), "o1");
    let registered = h
        .post("/internal/v1/templates", ADMIN, published.clone())
        .await;
    assert_eq!(registered.expect(201)["version"], 1);
    for token in [COLLECTOR, SCRAPER] {
        h.post("/internal/v1/templates", token, published.clone())
            .await
            .refused(403, "forbidden");
    }
    // The worker registers what a publication made; the reads stay the API server's.
    h.get(
        &format!("/internal/v1/templates/{t}/layered?reader={t}"),
        ADMIN,
    )
    .await
    .refused(403, "forbidden");
    h.get(&format!("/internal/v1/templates?owner={t}"), ADMIN)
        .await
        .refused(403, "forbidden");
}

#[tokio::test]
async fn a_template_audience_follows_the_owner_sharing_policy() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let reader = tenant(&h, "reader").await;
    let mut granted = registration(&t, "shared", &template_artifact(&t, 1), "o1");
    granted["grants"] = json!([reader]);
    h.post("/internal/v1/templates", API, granted.clone())
        .await
        .refused(403, "forbidden");
    h.post(
        "/internal/v1/tenants/policies",
        API,
        tenant_policy(&t, "grants"),
    )
    .await
    .expect(200);
    h.post("/internal/v1/templates", API, granted)
        .await
        .expect(201);
    let read = h
        .get(
            &format!("/internal/v1/templates/{t}/shared?reader={reader}"),
            API,
        )
        .await;
    assert_eq!(read.expect(200)["version"], 1);
    let published_id = format!(
        "art1-pub-{t}-{}",
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(
            0x0190_0000_0000_7000_8000_0000_0000_0009
        ))
    );
    h.post(
        "/internal/v1/templates",
        API,
        registration(&t, "public", &published_id, "o1"),
    )
    .await
    .refused(403, "forbidden");
    h.post(
        "/internal/v1/tenants/policies",
        API,
        tenant_policy(&t, "publish"),
    )
    .await
    .expect(200);
    h.post(
        "/internal/v1/templates",
        API,
        registration(&t, "public", &published_id, "o1"),
    )
    .await
    .expect(201);
    let stranger = tenant(&h, "stranger").await;
    let read = h
        .get(
            &format!("/internal/v1/templates/{t}/public?reader={stranger}"),
            API,
        )
        .await;
    assert_eq!(read.expect(200)["name"], "public");
    let mut both = registration(
        &t,
        "both",
        &format!(
            "art1-pub-{t}-{}",
            agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(
                0x0190_0000_0000_7000_8000_0000_0000_000a
            ))
        ),
        "o1",
    );
    both["grants"] = json!([reader]);
    h.post("/internal/v1/templates", API, both)
        .await
        .refused(400, "invalid_request");
}

#[tokio::test]
async fn a_startup_checkpoint_is_recorded_on_its_version_per_class() {
    let h = Harness::new();
    let a = node("node-a", 1);
    let t = tenant(&h, "acme").await;
    let template = template_artifact(&t, 1);
    h.post(
        "/internal/v1/templates",
        API,
        registration(&t, "base", &template, "o1"),
    )
    .await
    .expect(201);
    let startup = format!(
        "art1-{t}-{}",
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(
            0x0190_0000_0000_7000_8000_0000_0000_00f0
        ))
    );
    let mut staged = stage(&startup, op(7), "snapshot");
    staged["tenant_id"] = json!(t);
    h.post("/internal/v1/artifacts", ADMIN, staged)
        .await
        .expect(201);
    h.post(
        &format!("/internal/v1/artifacts/{startup}:seal"),
        ADMIN,
        seal(op(7), &a),
    )
    .await
    .expect(200);
    h.post(
        &format!("/internal/v1/artifacts/{startup}:ready"),
        ADMIN,
        ready(&startup, op(7), "startup"),
    )
    .await
    .expect(200);
    let record = json!({
        "owner": t,
        "template": template,
        "startup": {
            "artifact_id": startup,
            "vcpus": 1,
            "mem_mib": 512,
            "network": {"egress_mode": "native", "adapter_profile_version": 1},
            "class": {"restore_format": {"family": "firecracker", "revision": 1}, "cpu_template": "t1"},
            "built_at": START_MS,
            "producer": "start"
        }
    });
    let recorded = h
        .post("/internal/v1/templates:startup", ADMIN, record.clone())
        .await;
    let recorded = recorded.expect(200);
    assert_eq!(recorded["startups"].as_array().unwrap().len(), 1);
    assert_eq!(recorded["startup_artifacts"][0]["artifact_id"], startup);
    h.post("/internal/v1/templates:startup", API, record)
        .await
        .refused(403, "forbidden");
    let catalog = h.get("/internal/v1/template-catalog", API).await;
    let entry = &catalog.expect(200)["entries"][0];
    assert_eq!(entry["latest"]["ready"], true);
    assert_eq!(entry["ready_snapshot"]["record"]["version"], 1);
    let profile = json!({"source": {"kind": "restore", "template": format!("{t}/base")}, "count": 1, "budget": null});
    h.put(
        &format!("/internal/v1/tenants/{t}/warm-profiles/p"),
        API,
        profile,
    )
    .await
    .expect(200);
    let snapshot = h.get("/internal/v1/tenants/policies/snapshot", API).await;
    let view = &snapshot.expect(200)["warm_templates"][0];
    assert_eq!(view["kind"], "ready_snapshot");
    assert_eq!(view["record"]["version"], 1);
    // The startup's artifact is held by the version.
    h.delete(
        &format!("/internal/v1/artifacts/{startup}?tenant_id={t}"),
        API,
    )
    .await
    .refused(409, "lifecycle_conflict");
}

/// A ready startup checkpoint of `owner`, staged under operation `n`.
async fn ready_startup(h: &Harness, owner: &str, n: u128) -> String {
    let a = node("node-a", 1);
    let startup = format!(
        "art1-{owner}-{}",
        agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(
            0x0190_0000_0000_7000_8000_0000_0000_0f00 + n
        ))
    );
    let mut staged = stage(&startup, op(n), "snapshot");
    staged["tenant_id"] = json!(owner);
    h.post("/internal/v1/artifacts", ADMIN, staged)
        .await
        .expect(201);
    h.post(
        &format!("/internal/v1/artifacts/{startup}:seal"),
        ADMIN,
        seal(op(n), &a),
    )
    .await
    .expect(200);
    h.post(
        &format!("/internal/v1/artifacts/{startup}:ready"),
        ADMIN,
        ready(&startup, op(n), &format!("startup-{n}")),
    )
    .await
    .expect(200);
    startup
}

fn startup_record(owner: &str, template: &str, startup: &str) -> Value {
    json!({
        "owner": owner,
        "template": template,
        "startup": {
            "artifact_id": startup,
            "vcpus": 1,
            "mem_mib": 512,
            "network": {"egress_mode": "native", "adapter_profile_version": 1},
            "class": {"restore_format": {"family": "firecracker", "revision": 1}, "cpu_template": "t1"},
            "built_at": START_MS,
            "producer": "start"
        }
    })
}

#[tokio::test]
async fn the_name_holds_only_the_startup_checkpoints_its_restore_resolves_to() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let (v1, v2) = (template_artifact(&t, 1), template_artifact(&t, 2));
    for (artifact, origin) in [(&v1, "o1"), (&v2, "o2")] {
        h.post(
            "/internal/v1/templates",
            API,
            registration(&t, "base", artifact, origin),
        )
        .await
        .expect(201);
    }
    let first = ready_startup(&h, &t, 21).await;
    h.post(
        "/internal/v1/templates:startup",
        ADMIN,
        startup_record(&t, &v1, &first),
    )
    .await
    .expect(200);
    // The latest version has no checkpoint: a restore of the name takes version 1's.
    h.delete(
        &format!("/internal/v1/artifacts/{first}?tenant_id={t}"),
        API,
    )
    .await
    .refused(409, "lifecycle_conflict");
    let second = ready_startup(&h, &t, 22).await;
    h.post(
        "/internal/v1/templates:startup",
        ADMIN,
        startup_record(&t, &v2, &second),
    )
    .await
    .expect(200);
    // Version 2 is prepared: the name restores it, and version 1's checkpoint is its owner's
    // to delete.
    h.delete(
        &format!("/internal/v1/artifacts/{second}?tenant_id={t}"),
        API,
    )
    .await
    .refused(409, "lifecycle_conflict");
    h.delete(
        &format!("/internal/v1/artifacts/{first}?tenant_id={t}"),
        API,
    )
    .await
    .expect(200);
    let gone = h
        .get(&format!("/internal/v1/artifacts/{first}"), ADMIN)
        .await;
    assert_eq!(gone.expect(200)["state"], "deleting");
    let catalog = h.get("/internal/v1/template-catalog", API).await;
    assert_eq!(
        catalog.expect(200)["entries"][0]["ready_snapshot"]["record"]["version"],
        2
    );
}

// ---- toolkits and tools releases

fn image(arch: &str, d: &str) -> Value {
    json!({"system": "linux", "architecture": arch, "flavor": "plain", "digest": digest(d), "size_bytes": 1024, "format": "tools-erofs", "agent_wire": "1.0"})
}

#[tokio::test]
async fn tools_releases_are_staged_activated_and_retired() {
    let h = Harness::new();
    let stage_body = json!({"images": [image("x86_64", "i1")], "kernels": [{"architecture": "x86_64", "backend": "firecracker", "digest": digest("k1"), "size_bytes": 10, "release": "6.1"}]});
    let staged = h
        .put("/internal/v1/tools-releases/r1", ADMIN, stage_body.clone())
        .await;
    assert_eq!(staged.expect(200)["state"], "staged");
    assert_eq!(
        h.put("/internal/v1/tools-releases/r1", ADMIN, stage_body)
            .await
            .expect(200)["state"],
        "staged"
    );
    h.put(
        "/internal/v1/tools-releases/r1",
        ADMIN,
        json!({"images": [image("aarch64", "i2")]}),
    )
    .await
    .refused(409, "lifecycle_conflict");
    let twin = json!({"images": [image("x86_64", "i3")], "kernels": [
        {"architecture": "x86_64", "backend": "firecracker", "digest": digest("k1"), "size_bytes": 10, "release": "6.1"},
        {"architecture": "x86_64", "backend": "firecracker", "digest": digest("k2"), "size_bytes": 10, "release": "6.2"}
    ]});
    h.put("/internal/v1/tools-releases/r2", ADMIN, twin)
        .await
        .refused(400, "invalid_request");
    let active = h
        .post(
            "/internal/v1/tools-releases/r1:activate",
            ADMIN,
            json!(null),
        )
        .await;
    let active = active.expect(200).clone();
    assert_eq!(active["state"], "active");
    assert!(active["activated"].as_u64().unwrap() > 0);
    let all = h.get("/internal/v1/tools-releases", API).await;
    assert_eq!(all.expect(200)["releases"].as_array().unwrap().len(), 1);
    // A template registered now pins the active release.
    let t = tenant(&h, "acme").await;
    let mut reg = registration(&t, "base", &template_artifact(&t, 1), "o1");
    reg["backend"] = json!("firecracker");
    let pinned = h.post("/internal/v1/templates", API, reg).await;
    assert_eq!(pinned.expect(201)["tools"]["release"], "r1");
    let retired = h
        .post("/internal/v1/tools-releases/r1:retire", ADMIN, json!(null))
        .await;
    assert_eq!(retired.expect(200)["state"], "retired");
    h.post(
        "/internal/v1/tools-releases/r1:activate",
        ADMIN,
        json!(null),
    )
    .await
    .refused(409, "lifecycle_conflict");
    h.post("/internal/v1/tools-releases/r9:retire", ADMIN, json!(null))
        .await
        .refused(404, "not_found");
    h.post("/internal/v1/tools-releases/r1:polish", ADMIN, json!(null))
        .await
        .refused(404, "not_found");
    h.put(
        "/internal/v1/tools-releases/r3",
        API,
        json!({"images": [image("x86_64", "i4")]}),
    )
    .await
    .refused(403, "forbidden");
}

#[tokio::test]
async fn a_pushed_toolkit_names_the_copy_its_build_stored() {
    let h = Harness::new();
    let id = artifact_id(33);
    let mut body = stage(&id, op(33), "toolkit");
    body["toolkit"] = json!({"owner": {"uid": 0, "gid": 0}, "pushed": true});
    h.post("/internal/v1/artifacts", API, body)
        .await
        .expect(201);
    // A build stores its image as a physical copy and answers the copy's key.
    let copy = "0190d0b1000070008000000000000033";
    let key = format!("objects/{}.{copy}", digest("kit"));
    let settled = h
        .post(
            &format!("/internal/v1/toolkits/{id}:ready"),
            ADMIN,
            json!({"operation_id": op(33).to_string(), "digest": digest("kit"), "size_bytes": 8192, "origin": key}),
        )
        .await;
    assert_eq!(settled.expect(200)["copy"], copy);
    // The origin is read only at a copy: what a node is pushed, and what a start is handed
    // from the catalog, name it.
    let images = h.get("/internal/v1/toolkits/pushed", ADMIN).await;
    assert_eq!(
        images.expect(200)["toolkits"],
        json!([{"digest": digest("kit"), "size_bytes": 8192, "copy": copy}])
    );
    let catalog = h.get("/internal/v1/toolkits", API).await;
    assert_eq!(catalog.expect(200)["toolkits"][0]["copy"], copy);
    // A key that is no copy of the image names none.
    let other = artifact_id(34);
    let mut body = stage(&other, op(34), "toolkit");
    body["toolkit"] = json!({"owner": {"uid": 0, "gid": 0}, "pushed": false});
    h.post("/internal/v1/artifacts", API, body)
        .await
        .expect(201);
    let settled = h
        .post(
            &format!("/internal/v1/toolkits/{other}:ready"),
            ADMIN,
            json!({"operation_id": op(34).to_string(), "digest": digest("other"), "size_bytes": 1, "origin": key}),
        )
        .await;
    assert!(settled.expect(200).get("copy").is_none());
}

#[tokio::test]
async fn a_toolkit_builds_settles_is_pushed_and_deleted() {
    let h = Harness::new();
    let id = artifact_id(30);
    let mut body = stage(&id, op(30), "toolkit");
    body["toolkit"] =
        json!({"owner": {"uid": 1000, "gid": 1000}, "pushed": false, "description": "tools"});
    h.post("/internal/v1/artifacts", API, body)
        .await
        .expect(201);
    let catalog = h.get("/internal/v1/toolkits", API).await;
    let catalog = catalog.expect(200).clone();
    assert_eq!(catalog["toolkits"][0]["state"], "building");
    h.delete(
        &format!("/internal/v1/toolkits/{id}?tenant_id={TENANT}"),
        API,
    )
    .await
    .refused(409, "lifecycle_conflict");
    let ready_body = json!({"operation_id": op(30).to_string(), "digest": digest("image"), "size_bytes": 4096, "origin": "o1"});
    let settled = h
        .post(
            &format!("/internal/v1/toolkits/{id}:ready"),
            ADMIN,
            ready_body.clone(),
        )
        .await;
    assert_eq!(settled.expect(200)["state"], "ready");
    assert_eq!(
        h.post(
            &format!("/internal/v1/toolkits/{id}:ready"),
            ADMIN,
            ready_body
        )
        .await
        .expect(200)["state"],
        "ready"
    );
    h.post(
        &format!("/internal/v1/toolkits/{id}:fail"),
        ADMIN,
        json!({"operation_id": op(30).to_string(), "error": "x"}),
    )
    .await
    .refused(409, "lifecycle_conflict");
    let pushed = h
        .put(
            &format!("/internal/v1/toolkits/{id}/distribution"),
            API,
            json!({"tenant_id": TENANT, "pushed": true}),
        )
        .await;
    assert_eq!(pushed.expect(200)["pushed"], true);
    let images = h.get("/internal/v1/toolkits/pushed", ADMIN).await;
    assert_eq!(
        images.expect(200)["toolkits"],
        json!([{"digest": digest("image"), "size_bytes": 4096}])
    );
    let reached = h
        .post(
            "/internal/v1/origins/o1/reached",
            COLLECTOR,
            json!({"keys": [format!("blobs/{}", digest("image"))]}),
        )
        .await;
    assert_eq!(reached.expect(200)["reached"].as_array().unwrap().len(), 1);
    h.put(
        &format!("/internal/v1/toolkits/{id}/distribution"),
        API,
        json!({"tenant_id": "zzzzzzzz", "pushed": false}),
    )
    .await
    .refused(404, "not_found");
    let deleted = h
        .delete(
            &format!("/internal/v1/toolkits/{id}?tenant_id={TENANT}"),
            API,
        )
        .await;
    let deleted = deleted.expect(200);
    assert_eq!(deleted["state"], "deleted");
    assert_eq!(deleted["pushed"], false);
    let images = h.get("/internal/v1/toolkits/pushed", ADMIN).await;
    assert!(
        images.expect(200)["toolkits"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    h.delete(&format!("/internal/v1/toolkits/{id}"), API)
        .await
        .refused(400, "invalid_request");
    // A failed build leaves the tenant's count.
    let failing = artifact_id(31);
    let mut body = stage(&failing, op(31), "toolkit");
    body["toolkit"] = json!({"owner": {"uid": 0, "gid": 0}, "pushed": false});
    h.post("/internal/v1/artifacts", API, body)
        .await
        .expect(201);
    let failed = h
        .post(
            &format!("/internal/v1/toolkits/{failing}:fail"),
            ADMIN,
            json!({"operation_id": op(31).to_string(), "error": "mkfs failed"}),
        )
        .await;
    assert_eq!(failed.expect(200)["state"], "failed");
    h.post(
        &format!("/internal/v1/toolkits/{failing}:melt"),
        ADMIN,
        json!({}),
    )
    .await
    .refused(404, "not_found");
}

#[tokio::test]
async fn a_tenant_holds_at_most_five_toolkits() {
    let h = Harness::new();
    for i in 0..5u128 {
        let mut body = stage(&artifact_id(40 + i), op(40 + i), "toolkit");
        body["toolkit"] = json!({"owner": {"uid": 0, "gid": 0}, "pushed": false});
        h.post("/internal/v1/artifacts", API, body)
            .await
            .expect(201);
    }
    let mut body = stage(&artifact_id(50), op(50), "toolkit");
    body["toolkit"] = json!({"owner": {"uid": 0, "gid": 0}, "pushed": false});
    h.post("/internal/v1/artifacts", API, body)
        .await
        .refused(429, "quota_exceeded");
}

/// A toolkit build's operation whose plan keeps the build and its sealed source.
fn sealed_build(n: u128, key: &str) -> Value {
    let id = op(n);
    let toolkit = artifact_id(n);
    let mut body = create_operation(id, TENANT, key, key);
    body["kind"] = json!("toolkit_build");
    body["requested_completion"] = json!("artifact_ready");
    body["deadline"] = Value::Null;
    body["coordinator_plan"] = json!({
        "source_node": null,
        "target_node": {"node_id": "node-a", "instance_uid": op(900).to_string()},
        "fork_source_request": null,
        "accepted_at": START_MS,
        "toolkit_build": {
            "request": {
                "operation_id": id.to_string(),
                "toolkit": toolkit,
                "tenant_id": TENANT,
                "source": {"url": "https://tools.example.com/kit.tar"},
                "format": "tar",
                "extract": true,
                "owner": {"uid": 0, "gid": 0},
                "max_image_bytes": 20 << 20,
                "deadline_ms": START_MS + 300_000,
                "allowed_hosts": ["tools.example.com"]
            },
            "sealed_source": {"key_id": "0123456789abcdef", "sealed": "A".repeat(64)}
        }
    });
    let mut stage = stage(&toolkit, id, "toolkit");
    stage["toolkit"] = json!({"owner": {"uid": 0, "gid": 0}, "pushed": false});
    body["artifact_stage"] = stage;
    body
}

#[tokio::test]
async fn a_toolkit_build_s_sealed_source_is_kept_while_it_runs_and_erased_when_it_ends() {
    let h = Harness::new();
    let sealed = |view: &Value| {
        view["coordinator_plan"]["toolkit_build"]
            .get("sealed_source")
            .cloned()
    };
    // Failed by the deadline sweep.
    let created = h
        .post("/internal/v1/operations", API, sealed_build(60, "tk60"))
        .await;
    let view = created.expect(201).clone();
    assert_eq!(sealed(&view).unwrap()["key_id"], "0123456789abcdef");
    let path = format!("/internal/v1/operations/{}", op(60));
    let read = h.get(&path, ADMIN).await;
    assert!(sealed(read.expect(200)).is_some());
    let pending = h
        .get("/internal/v1/operations/pending?limit=10", ADMIN)
        .await;
    assert!(sealed(&pending.expect(200)["events"][0]["operation"]).is_some());
    let failure = json!({"error": {"code": "attempt_expired", "message": "deadline", "retryable": false, "request_id": op(77).to_string()}});
    let failed = h.post(&format!("{path}/failure"), ADMIN, failure).await;
    let failed = failed.expect(200).clone();
    assert_eq!(failed["status"], "failed");
    assert_eq!(sealed(&failed), None);
    // The build as sent stays; only its sealed source goes.
    assert_eq!(
        failed["coordinator_plan"]["toolkit_build"]["request"]["source"]["url"],
        "https://tools.example.com/kit.tar"
    );
    let read = h.get(&path, ADMIN).await;
    assert_eq!(sealed(read.expect(200)), None);
    // A replay of its key answers the ended operation, sealed source erased.
    let replay = h
        .post("/internal/v1/operations", API, sealed_build(60, "tk60"))
        .await;
    assert_eq!(sealed(replay.expect(200)), None);

    // Completed by its coordinator's milestone.
    h.post("/internal/v1/operations", API, sealed_build(61, "tk61"))
        .await
        .expect(201);
    let path = format!("/internal/v1/operations/{}", op(61));
    h.post(
        &format!("{path}/lease"),
        ADMIN,
        json!({"holder": "w1", "ttl_secs": 30}),
    )
    .await
    .expect(200);
    let running = h
        .call(
            Method::PATCH,
            &path,
            Some(ADMIN),
            Some(milestone(1, "w1", 1, "running")),
        )
        .await;
    assert!(sealed(running.expect(200)).is_some());
    let done = h
        .call(
            Method::PATCH,
            &path,
            Some(ADMIN),
            Some(milestone(2, "w1", 1, "completed")),
        )
        .await;
    let done = done.expect(200).clone();
    assert_eq!(done["status"], "completed");
    assert_eq!(sealed(&done), None);
    let read = h.get(&path, API).await;
    assert_eq!(sealed(read.expect(200)), None);
}

#[tokio::test]
async fn the_toolkit_hosts_are_replaced_whole() {
    let h = Harness::new();
    let set = h
        .put(
            "/internal/v1/toolkits/hosts",
            ADMIN,
            json!({"hosts": ["b.example", "a.example"]}),
        )
        .await;
    assert_eq!(set.expect(200)["hosts"], json!(["a.example", "b.example"]));
    h.put(
        "/internal/v1/toolkits/hosts",
        ADMIN,
        json!({"hosts": ["c.example"]}),
    )
    .await
    .expect(200);
    let catalog = h.get("/internal/v1/toolkits", API).await;
    assert_eq!(catalog.expect(200)["hosts"], json!(["c.example"]));
    h.put("/internal/v1/toolkits/hosts", API, json!({"hosts": []}))
        .await
        .refused(403, "forbidden");
}

// ---- network policies

fn policy_document(cidr: &str) -> Value {
    json!({"allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": [cidr], "ports": [{"first": 443, "last": 443}]}]}, "deny": []})
}

#[tokio::test]
async fn network_policy_versions_are_published_read_retired_revoked_and_synchronized() {
    let h = Harness::new();
    let t = tenant(&h, "acme").await;
    let path = format!("/internal/v1/tenants/{t}/network-policies/egress/versions/v1");
    let published = h.put(&path, API, policy_document("10.0.0.0/8")).await;
    let record = published.expect(200).clone();
    assert_eq!(record["metadata"]["state"], "active");
    h.put(&path, API, policy_document("11.0.0.0/8"))
        .await
        .refused(409, "lifecycle_conflict");
    assert_eq!(h.get(&path, API).await.expect(200), &record);
    let digest = record["metadata"]["content_digest"].as_str().unwrap();
    let object = h
        .get(
            &format!("/internal/v1/tenants/{t}/network-policy-objects/{digest}"),
            API,
        )
        .await;
    assert_eq!(object.expect(200)["allow"]["mode"], "rules");
    let sync = h.post("/internal/v1/network-policy-catalog:sync", API, json!({"tenant_id": t, "limit": 10, "required": [{"policy_id": "egress", "version": "v1"}]})).await;
    let sync = sync.expect(200).clone();
    assert_eq!(sync["reset"], true);
    assert_eq!(sync["changes"].as_array().unwrap().len(), 1);
    assert_eq!(sync["required"].as_array().unwrap().len(), 1);
    let retired = h.delete(&path, API).await;
    assert_eq!(retired.expect(200)["metadata"]["state"], "retired");
    let revoked = h.post(&format!("{path}/revoke"), API, json!(null)).await;
    assert_eq!(revoked.expect(200)["metadata"]["state"], "revoked");
    let next = h
        .post(
            "/internal/v1/network-policy-catalog:sync",
            API,
            json!({"tenant_id": t, "cursor": sync["cursor"], "limit": 10, "required": []}),
        )
        .await;
    let next = next.expect(200);
    assert_eq!(next["reset"], false);
    assert_eq!(next["changes"].as_array().unwrap().len(), 1);
    assert_eq!(next["changes"][0]["state"], "revoked");
    h.get(
        &format!("/internal/v1/tenants/{t}/network-policies/egress/versions/v2"),
        API,
    )
    .await
    .refused(404, "not_found");
    h.put(&path, API, json!({"allow": {"mode": "rules"}, "deny": []}))
        .await
        .refused(400, "invalid_request");
}

// ---- the call bounds on the wire

#[tokio::test]
async fn a_retryable_answer_carries_retry_after() {
    let h = Harness::with_bounds(agentrun_cp_store::CallBounds {
        call_threads: 1,
        call_queue: 0,
    });
    // Hold the one thread with a blocked call, then ask again.
    let released = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let entered = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let store = h.store.clone();
    let (r, e) = (released.clone(), entered.clone());
    let blocked = tokio::spawn(async move {
        store
            .read(move |_tx| {
                e.store(true, std::sync::atomic::Ordering::SeqCst);
                while !r.load(std::sync::atomic::Ordering::SeqCst) {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
                Ok(())
            })
            .await
    });
    while !entered.load(std::sync::atomic::Ordering::SeqCst) {
        tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    }
    let reply = h.get("/internal/v1/nodes/snapshot", API).await;
    reply.refused(503, "internal");
    assert_eq!(reply.body["retryable"], true);
    assert_eq!(reply.headers.get("retry-after").unwrap(), "1");
    released.store(true, std::sync::atomic::Ordering::SeqCst);
    blocked.await.unwrap().unwrap();
}

// ---- bounded collection and retention

#[tokio::test]
async fn settled_attempts_and_stale_batches_are_collected_in_bounded_steps() {
    let h = Harness::new();
    let a = node("node-a", 1);
    register(&h, &a, "tagaaaaa").await;
    let sb = sandbox("tagaaaaa", 1);
    let first = Commit::new(&sb, 0, 1);
    h.post("/internal/v1/archives/abandonments", API, first.abandon(&a))
        .await
        .expect(200);
    // A batch of an archive that never commits.
    let stray = Commit::new(&sandbox("tagaaaaa", 2), 0, 2);
    let batch = json!({"caller": node_json(&a), "index": {"sandbox_id": sandbox("tagaaaaa", 2), "object_digests": [digest("never")]}});
    h.post(
        &format!("/internal/v1/artifacts/{}/objects", stray.artifact_id()),
        API,
        batch,
    )
    .await;
    let counts = |h: &Harness| {
        h.read(|tx| {
            Ok((
                tx.count(agentrun_cp_store::schema::Table::ArchiveAttempts, &[])?,
                tx.count(agentrun_cp_store::schema::Table::ArchiveObjects, &[])?,
            ))
        })
        .unwrap()
    };
    assert_eq!(counts(&h), (1, 1));
    // Past the attempt's deadline and the clock allowance, and a day past the batch, the next
    // settlement collects both.
    h.clock.advance(86_400_000 + 1);
    let mut second = Commit::new(&sb, 0, 3);
    second.commit_not_after = START_MS + 86_400_000 + 600_000;
    h.post("/internal/v1/archives/commits", API, second.body(&a))
        .await
        .expect(200);
    assert_eq!(counts(&h), (1, 0), "only the new attempt's row stays");
    // A late commit of the collected attempt finds its artifact absent and its deadline passed.
    let late = h
        .post("/internal/v1/archives/commits", API, first.body(&a))
        .await;
    assert_eq!(late.expect(200)["outcome"], "expired");
}

#[tokio::test]
async fn the_prune_pass_drops_operations_that_ended_past_their_retention() {
    let h = Harness::new();
    h.post(
        "/internal/v1/operations",
        API,
        create_operation(op(1), TENANT, "k1", "a"),
    )
    .await
    .expect(201);
    h.post(
        "/internal/v1/operations",
        API,
        create_operation(op(2), TENANT, "k2", "a"),
    )
    .await
    .expect(201);
    let failure = json!({"error": {"code": "internal", "message": "x", "retryable": false, "request_id": op(9).to_string()}});
    h.post(
        &format!("/internal/v1/operations/{}/failure", op(1)),
        ADMIN,
        failure,
    )
    .await
    .expect(200);
    h.clock.advance(604_800_000 + 1);
    let prune = json!({"retention_secs": 86_400, "limit": 16});
    h.post("/internal/v1/anchors/prune", ADMIN, prune)
        .await
        .expect(200);
    h.get(&format!("/internal/v1/operations/{}", op(1)), API)
        .await
        .refused(404, "not_found");
    h.get(&format!("/internal/v1/operations/{}", op(2)), API)
        .await
        .expect(200);
    // A key presented after its operation was dropped makes a new operation.
    let again = h
        .post(
            "/internal/v1/operations",
            API,
            create_operation(op(1), TENANT, "k1", "other"),
        )
        .await;
    assert_eq!(again.expect(201)["revision"], 1);
}

#[tokio::test]
async fn a_large_body_within_the_bound_is_read() {
    let h = Harness::new();
    let lease = h
        .put(
            "/internal/v1/reap-leases/collector:o1",
            COLLECTOR,
            json!({"holder": "c1", "lease_ttl_secs": 60}),
        )
        .await;
    lease.expect(200);
    let candidates: Vec<String> = (0..40_000)
        .map(|i| format!("blobs/{}", digest(&format!("c{i}"))))
        .collect();
    let record = json!({
        "holder": "c1", "fence": 1, "mode": "dry_run", "listed_at": START_MS,
        "deleted_before": START_MS, "candidates": candidates
    });
    let reply = h
        .post("/internal/v1/origins/o1/condemnations", COLLECTOR, record)
        .await;
    assert_eq!(
        reply.expect(200)["candidates"].as_array().unwrap().len(),
        40_000
    );
}
