#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The node control routes against the engine on the fake driver: every verb the engine runs,
//! the fences, idempotent replays, the wire answers of the errors, and the verbs it does not run.

mod support;

use agentrun_identity::{OperationId, SandboxId, SemanticDigest, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::validate::Validated;
use agentrun_node::SnapshotRequest;
use http::StatusCode;
use serde_json::{Value, json};
use support::{CONTROL, TEMPLATE, TestNode, call, mutation, other_tenant, tenant};

/// Checks an answer body against its model's schema.
fn valid<T: Validated>(body: &Value) {
    if let Err(violation) = T::validate(body) {
        panic!("{} breaks its schema: {violation}\n{body:#}", T::NAME);
    }
}

fn workload(tenant: &str) -> Value {
    json!({
        "tenant_id": tenant,
        "start": {"kind": "boot_configured", "template_ref": TEMPLATE},
        "budget_ms": 5_000,
        "effective_lifecycle": {"ttl_secs": 600, "on_expiry": "kill", "auto_resume": true},
        "network": {
            "egress_mode": "native",
            "required_capabilities": [],
            "adapter_profile_version": 1,
            "inspection": "packet",
            "policy": {"mandatory_epoch": 0, "restrictions": []}
        },
        "labels": {"team": "a"},
        "class": "latency_sensitive",
        "limits": {"disk": null, "egress": null},
        "remote_memory": ["device"],
        "rootfs": ["assembled"],
        "archive_target": "none"
    })
}

fn create_body(node: &TestNode, request_id: agentrun_identity::Uuid) -> Value {
    json!({
        "request_id": request_id,
        "expected_instance": {
            "node_id": "node1",
            "instance_uid": node.instance().uuid(),
        },
        "resources": {"vcpus": 1, "mem_mib": 512, "disk_mib": 1024},
        "workload": workload(tenant().as_str()),
    })
}

fn verb(sandbox: &str, action: &str) -> String {
    format!("/internal/v1/sandboxes/{sandbox}:{action}")
}

#[tokio::test(flavor = "multi_thread")]
async fn a_node_local_create_boots_and_its_repeat_replays() {
    let node = TestNode::new();
    let router = node.router();
    let body = create_body(&node, agentrun_identity::Uuid::now_v7());
    let first = call(
        &router,
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(body.clone()),
    )
    .await;
    assert_eq!(first.status, StatusCode::CREATED, "{:#}", first.body);
    valid::<internal::NodeCreateResponse>(&first.body);
    assert_eq!(first.body["outcome"], "ready");
    assert_eq!(first.body["served_from"], "template");
    let record = &first.body["sandbox"];
    assert_eq!(record["state"], "running");
    assert_eq!(record["tenant_id"], tenant().as_str());
    assert_eq!(record["labels"]["team"], "a");
    assert_eq!(record["resources"]["vcpus"], 1);
    assert_eq!(record["resources"]["mem_mib"], 512);
    assert_eq!(record["effective_lifecycle"]["ttl_secs"], 600);
    assert!(!first.replayed());

    let again = call(
        &router,
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_eq!(again.status, StatusCode::CREATED);
    assert!(again.replayed());
    assert_eq!(again.body["sandbox"]["sandbox_id"], record["sandbox_id"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_create_whose_source_policy_keeps_it_local_accepts_no_memory_backend() {
    let node = TestNode::new();
    let router = node.router();
    let mut body = create_body(&node, agentrun_identity::Uuid::now_v7());
    body["workload"]["remote_memory"] = json!([]);
    let created = call(
        &router,
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(body.clone()),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:#}", created.body);
    // One backend at most, named once.
    body["request_id"] = json!(agentrun_identity::Uuid::now_v7());
    body["workload"]["remote_memory"] = json!(["device", "device"]);
    let refused = call(
        &router,
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_eq!(
        refused.status,
        StatusCode::BAD_REQUEST,
        "{:#}",
        refused.body
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_create_at_another_incarnation_is_refused() {
    let node = TestNode::new();
    let mut body = create_body(&node, agentrun_identity::Uuid::now_v7());
    body["expected_instance"]["instance_uid"] = json!(agentrun_identity::Uuid::now_v7());
    let answer = call(
        &node.router(),
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_eq!(answer.status, StatusCode::CONFLICT);
    assert_eq!(answer.code(), "lifecycle_conflict");
    valid::<internal::InternalError>(&answer.body);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_create_the_engine_cannot_run_is_unsupported_and_a_bad_body_invalid() {
    let node = TestNode::new();
    let router = node.router();
    // A served-only create boots: a configured template's disk is a file of its closure, which
    // starts under either realization.
    let mut body = create_body(&node, agentrun_identity::Uuid::now_v7());
    body["workload"]["rootfs"] = json!(["served"]);
    let answer = call(
        &router,
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_eq!(answer.status, StatusCode::CREATED, "{:#}", answer.body);
    assert_eq!(answer.body["outcome"], "ready");

    let mut body = create_body(&node, agentrun_identity::Uuid::now_v7());
    body["unknown"] = json!(1);
    let answer = call(
        &router,
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert_eq!(answer.code(), "invalid_request");
    assert!(!answer.body["retryable"].as_bool().unwrap());

    let mut body = create_body(&node, agentrun_identity::Uuid::now_v7());
    body["workload"]["start"]["template_ref"] = json!("t0a1b2c3/absent:1");
    let answer = call(
        &router,
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_eq!(answer.status, StatusCode::CONFLICT, "{:#}", answer.body);
    assert_eq!(
        answer.code(),
        "unsupported_combination",
        "a node asked directly"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn get_answers_the_record_and_another_tenant_finds_nothing() {
    let node = TestNode::new();
    let sandbox = node.create();
    let router = node.router();
    let path = format!("/internal/v1/sandboxes/{sandbox}?tenant_id={}", tenant());
    let answer = call(&router, "GET", &path, Some(CONTROL), &[], None).await;
    assert_eq!(answer.status, StatusCode::OK);
    valid::<internal::NodeSandboxRecord>(&answer.body);
    assert_eq!(answer.body["sandbox_id"], sandbox.to_string());
    assert_eq!(answer.body["owner"]["node_id"], "node1");
    assert_eq!(answer.body["backend"], "simulated");
    assert!(answer.body["execution_id"].is_string());

    let path = format!(
        "/internal/v1/sandboxes/{sandbox}?tenant_id={}",
        other_tenant()
    );
    let answer = call(&router, "GET", &path, Some(CONTROL), &[], None).await;
    assert_eq!(answer.status, StatusCode::NOT_FOUND);
    assert_eq!(answer.code(), "not_found");

    let answer = call(
        &router,
        "GET",
        &format!("/internal/v1/sandboxes/{sandbox}"),
        Some(CONTROL),
        &[],
        None,
    )
    .await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
}

#[tokio::test(flavor = "multi_thread")]
async fn query_pages_a_tenant_s_rows() {
    let node = TestNode::new();
    let mut mine: Vec<String> = (0..3).map(|_| node.create().to_string()).collect();
    mine.sort();
    node.create_for(other_tenant());
    let router = node.router();
    let first = call(
        &router,
        "POST",
        "/internal/v1/sandboxes/query",
        Some(CONTROL),
        &[],
        Some(json!({"tenant_id": tenant().as_str(), "cursor": null, "limit": 2})),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK);
    valid::<internal::NodeSandboxQueryResponse>(&first.body);
    let ids: Vec<&str> = first.body["sandboxes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|record| record["sandbox_id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, [mine[0].as_str(), mine[1].as_str()]);
    let cursor = first.body["next_cursor"].clone();
    assert_eq!(cursor, json!(mine[1]));
    let second = call(
        &router,
        "POST",
        "/internal/v1/sandboxes/query",
        Some(CONTROL),
        &[],
        Some(json!({"tenant_id": tenant().as_str(), "cursor": cursor, "limit": 2, "states": ["running"]})),
    )
    .await;
    assert_eq!(second.body["sandboxes"].as_array().unwrap().len(), 1);
    assert_eq!(second.body["next_cursor"], Value::Null);
    let none = call(
        &router,
        "POST",
        "/internal/v1/sandboxes/query",
        Some(CONTROL),
        &[],
        Some(json!({"tenant_id": tenant().as_str(), "cursor": null, "limit": 10, "states": ["paused_local_ready"]})),
    )
    .await;
    assert!(none.body["sandboxes"].as_array().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn touch_replays_its_operation_and_refuses_another_digest() {
    let node = TestNode::new();
    let sandbox = node.create();
    let router = node.router();
    let body = mutation(tenant());
    let first = call(
        &router,
        "POST",
        &verb(&sandbox.to_string(), "touch"),
        Some(CONTROL),
        &[],
        Some(body.clone()),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK, "{:#}", first.body);
    valid::<internal::NodeSandboxRecord>(&first.body);
    assert!(!first.replayed());
    let again = call(
        &router,
        "POST",
        &verb(&sandbox.to_string(), "touch"),
        Some(CONTROL),
        &[],
        Some(body.clone()),
    )
    .await;
    assert_eq!(again.status, StatusCode::OK);
    assert!(again.replayed());
    let mut other = body;
    other["operation_digest"] = json!(SemanticDigest::of_bytes(b"another").to_string());
    let conflict = call(
        &router,
        "POST",
        &verb(&sandbox.to_string(), "touch"),
        Some(CONTROL),
        &[],
        Some(other),
    )
    .await;
    assert_eq!(conflict.status, StatusCode::CONFLICT);
    assert_eq!(conflict.code(), "idempotency_conflict");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_mutation_of_another_tenant_s_sandbox_is_not_found() {
    let node = TestNode::new();
    let sandbox = node.create();
    let answer = call(
        &node.router(),
        "POST",
        &verb(&sandbox.to_string(), "touch"),
        Some(CONTROL),
        &[],
        Some(mutation(other_tenant())),
    )
    .await;
    assert_eq!(answer.status, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn kill_ends_the_run_its_replay_answers_the_end_and_a_stale_fence_is_refused() {
    let node = TestNode::new();
    let router = node.router();
    let fenced = node.create();
    let stale = json!({
        "mutation": mutation(tenant()),
        "run": {"tenancy": "0", "execution_id": agentrun_identity::Uuid::now_v7()},
    });
    let answer = call(
        &router,
        "POST",
        &verb(&fenced.to_string(), "kill"),
        Some(CONTROL),
        &[],
        Some(stale),
    )
    .await;
    assert_eq!(answer.status, StatusCode::CONFLICT, "{:#}", answer.body);
    assert_eq!(answer.code(), "lifecycle_conflict");
    let other_tenancy = json!({
        "mutation": mutation(tenant()),
        "run": {"tenancy": "7", "execution_id": agentrun_identity::Uuid::now_v7()},
    });
    let answer = call(
        &router,
        "POST",
        &verb(&fenced.to_string(), "kill"),
        Some(CONTROL),
        &[],
        Some(other_tenancy),
    )
    .await;
    assert_eq!(answer.status, StatusCode::CONFLICT);

    let sandbox = node.create();
    let body = json!({"mutation": mutation(tenant()), "run": null});
    let first = call(
        &router,
        "POST",
        &verb(&sandbox.to_string(), "kill"),
        Some(CONTROL),
        &[],
        Some(body.clone()),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK, "{:#}", first.body);
    valid::<internal::NodeSandboxRecord>(&first.body);
    assert_eq!(first.body["state"], "terminal_local");
    assert_eq!(first.body["execution_id"], Value::Null);
    assert!(node.host.live_of(sandbox).is_empty());
    let again = call(
        &router,
        "POST",
        &verb(&sandbox.to_string(), "kill"),
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_eq!(again.status, StatusCode::OK);
    assert!(again.replayed());
    let fresh = json!({"mutation": mutation(tenant()), "run": null});
    let ended = call(
        &router,
        "POST",
        &verb(&sandbox.to_string(), "kill"),
        Some(CONTROL),
        &[],
        Some(fresh),
    )
    .await;
    assert_eq!(ended.status, StatusCode::GONE, "{:#}", ended.body);
    assert_eq!(ended.body["code"], "gone");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_kill_fenced_at_the_run_ends_it() {
    let node = TestNode::new();
    let sandbox = node.create();
    let view = node.engine().get(sandbox).unwrap();
    let execution = view.execution_id().unwrap().uuid();
    let body = json!({
        "mutation": mutation(tenant()),
        "run": {"tenancy": "0", "execution_id": execution},
    });
    let answer = call(
        &node.router(),
        "POST",
        &verb(&sandbox.to_string(), "kill"),
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{:#}", answer.body);
    assert_eq!(answer.body["state"], "terminal_local");
}

#[tokio::test(flavor = "multi_thread")]
async fn pause_then_resume_answers_ready_and_replays() {
    let node = TestNode::new();
    let sandbox = node.create();
    let router = node.router();
    let id = sandbox.to_string();
    let pause =
        json!({"mutation": mutation(tenant()), "kind": "memory", "retention": "node_local"});
    let paused = call(
        &router,
        "POST",
        &verb(&id, "pause"),
        Some(CONTROL),
        &[],
        Some(pause.clone()),
    )
    .await;
    assert_eq!(paused.status, StatusCode::OK, "{:#}", paused.body);
    valid::<internal::NodeSandboxRecord>(&paused.body);
    assert_eq!(paused.body["state"], "paused_local_ready");
    assert_eq!(paused.body["pause_kind"], "memory");
    assert_eq!(paused.body["resume_mode"], "memory_restore");
    assert!(paused.body["checkpoint_artifact_id"].is_string());
    let again = call(
        &router,
        "POST",
        &verb(&id, "pause"),
        Some(CONTROL),
        &[],
        Some(pause),
    )
    .await;
    assert!(again.replayed());

    let operation = Uuid::now_v7();
    let resume = json!({
        "request_id": agentrun_identity::Uuid::now_v7(),
        "operation_id": operation,
        "operation_digest": SemanticDigest::of_bytes(b"resume").to_string(),
        "tenant_id": tenant().as_str(),
        "remote_memory": ["device"],
        "rootfs": ["assembled"],
        "network_authority": {"mandatory_epoch": 0},
    });
    let ready = call(
        &router,
        "POST",
        &verb(&id, "resume"),
        Some(CONTROL),
        &[],
        Some(resume.clone()),
    )
    .await;
    assert_eq!(ready.status, StatusCode::OK, "{:#}", ready.body);
    valid::<internal::NodeResumeReady>(&ready.body);
    assert_eq!(ready.body["sandbox"]["sandbox_id"], id);
    assert_eq!(ready.body["sandbox"]["state"], "running");
    assert_eq!(ready.body["resume_mode"], "memory_restore");
    assert_eq!(
        ready.body["data_plane"]["endpoint"],
        "https://node1.example:7443"
    );
    let replay = call(
        &router,
        "POST",
        &verb(&id, "resume"),
        Some(CONTROL),
        &[],
        Some(resume),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK, "{:#}", replay.body);
    assert!(replay.replayed());
    assert_eq!(replay.body["sandbox"], ready.body["sandbox"]);
    assert_eq!(ready.body["sandbox"]["application_start"], "restored");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resume_that_restarts_the_application_answers_it_started_and_replays_so() {
    let node = TestNode::new();
    let sandbox = node.create();
    let router = node.router();
    let id = sandbox.to_string();
    let pause =
        json!({"mutation": mutation(tenant()), "kind": "memory", "retention": "node_local"});
    let paused = call(
        &router,
        "POST",
        &verb(&id, "pause"),
        Some(CONTROL),
        &[],
        Some(pause),
    )
    .await;
    assert_eq!(paused.status, StatusCode::OK, "{:#}", paused.body);
    let resume = json!({
        "request_id": agentrun_identity::Uuid::now_v7(),
        "operation_id": Uuid::now_v7(),
        "operation_digest": SemanticDigest::of_bytes(b"resume-restart").to_string(),
        "tenant_id": tenant().as_str(),
        "remote_memory": ["device"],
        "rootfs": ["assembled"],
        "network_authority": {"mandatory_epoch": 0},
        "restart_application": true,
    });
    let ready = call(
        &router,
        "POST",
        &verb(&id, "resume"),
        Some(CONTROL),
        &[],
        Some(resume.clone()),
    )
    .await;
    assert_eq!(ready.status, StatusCode::OK, "{:#}", ready.body);
    valid::<internal::NodeResumeReady>(&ready.body);
    assert_eq!(ready.body["resume_mode"], "memory_restore");
    assert_eq!(ready.body["sandbox"]["application_start"], "started");
    assert_eq!(
        node.guest.script.lock().applications.get(&sandbox),
        Some(&2)
    );
    let replay = call(
        &router,
        "POST",
        &verb(&id, "resume"),
        Some(CONTROL),
        &[],
        Some(resume),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK, "{:#}", replay.body);
    assert!(replay.replayed());
    assert_eq!(replay.body["sandbox"]["application_start"], "started");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resume_of_a_running_sandbox_answers_it_and_an_archived_pause_is_refused() {
    let node = TestNode::new();
    let sandbox = node.create();
    let router = node.router();
    let id = sandbox.to_string();
    let resume = |restart: bool| {
        let body = json!({
            "request_id": agentrun_identity::Uuid::now_v7(),
            "operation_id": agentrun_identity::Uuid::now_v7(),
            "operation_digest": SemanticDigest::of_bytes(b"resume").to_string(),
            "tenant_id": tenant().as_str(),
            "remote_memory": ["device"],
            "rootfs": ["assembled"],
            "network_authority": {"mandatory_epoch": 0},
            "restart_application": restart,
        });
        let path = verb(&id, "resume");
        let router = &router;
        async move { call(router, "POST", &path, Some(CONTROL), &[], Some(body)).await }
    };
    let runs = node.engine().get(sandbox).unwrap().execution_id();
    let answer = resume(false).await;
    assert_eq!(answer.status, StatusCode::OK, "{:#}", answer.body);
    let answered = &answer.body["sandbox"]["execution_id"];
    assert_eq!(*answered, runs.unwrap().to_string());
    let answer = resume(true).await;
    assert_eq!(answer.status, StatusCode::CONFLICT, "{:#}", answer.body);
    assert_eq!(answer.code(), "lifecycle_conflict");
    let archived =
        json!({"mutation": mutation(tenant()), "kind": "memory", "retention": "archived"});
    let answer = call(
        &router,
        "POST",
        &verb(&id, "pause"),
        Some(CONTROL),
        &[],
        Some(archived),
    )
    .await;
    assert_eq!(answer.status, StatusCode::BAD_REQUEST);
    assert_eq!(answer.code(), "unsupported_combination");
}

#[tokio::test(flavor = "multi_thread")]
async fn resize_grows_a_resizable_sandbox() {
    let node = TestNode::new();
    let sandbox = node.create_resizable();
    let body = json!({
        "mutation": mutation(tenant()),
        "budget_ms": 5_000,
        "vcpus": 2,
        "mem_mib": 3_072,
        "limits": {"disk": null, "egress": null},
    });
    let answer = call(
        &node.router(),
        "POST",
        &verb(&sandbox.to_string(), "resize"),
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{:#}", answer.body);
    valid::<internal::NodeSandboxRecord>(&answer.body);
    assert_eq!(answer.body["resources"]["vcpus"], 2);
    assert_eq!(answer.body["resources"]["mem_mib"], 3_072);
    assert_eq!(answer.body["vcpus_max"], 4);
}

#[tokio::test(flavor = "multi_thread")]
async fn rollback_restores_the_sandbox_s_snapshot() {
    let node = TestNode::new();
    let sandbox = node.create();
    let snapshot = node
        .engine()
        .snapshot(
            sandbox,
            SnapshotRequest {
                mutation: agentrun_node::Mutation {
                    operation_id: OperationId::from_uuid(Uuid::now_v7()),
                    digest: SemanticDigest::of_bytes(b"snapshot"),
                    run: None,
                },
                hook_timeout_ms: None,
            },
        )
        .unwrap();
    let execution = snapshot.sandbox.execution_id().unwrap().uuid();
    let instance = node.instance().uuid();
    let body = json!({
        "mutation": mutation(tenant()),
        "execution_id": execution,
        "remote_memory": ["device"],
        "rootfs": ["assembled"],
        "source": {
            "kind": "sealed",
            "sealed": {
                "artifact_id": snapshot.artifact_id.to_string(),
                "tenant_id": tenant().as_str(),
                "compatibility_fingerprint": "fake",
                "cpu_template": "t2",
                "restore_format": {"family": "firecracker", "revision": 1},
                "agent_wire": "1.0",
                "memory_base": null,
                "boot_fingerprint": SemanticDigest::of_bytes(b"boot").to_string(),
                "origin": {"node_id": "node1", "instance_uid": instance},
                "operation_id": agentrun_identity::Uuid::now_v7(),
            },
            "committed": null,
            "ready": null,
        },
    });
    let answer = call(
        &node.router(),
        "POST",
        &verb(&sandbox.to_string(), "rollback"),
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{:#}", answer.body);
    valid::<internal::NodeResumeReady>(&answer.body);
    assert_ne!(answer.body["sandbox"]["execution_id"], json!(execution));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hold_of_an_inbound_move_judges_the_mounts_before_the_guest_stops() {
    let node = TestNode::build(
        |engine, _| {
            engine.max_network_slots = 1;
            engine.ceiling = agentrun_launch::Charge::new(8, 8_192, 65_536, 65_536, 1);
        },
        true,
    );
    let router = node.router();
    let id = SandboxId::standalone_create(tenant(), node.tag()).to_string();
    let hold = json!({
        "migration_id": Uuid::now_v7(),
        "template_ref": "python",
        "resources": {"vcpus": 1, "mem_mib": 256, "disk_mib": 1_024},
        "egress_mode": "native",
        "ceiling_secs": 60,
    });
    let post = async |what: &str, body: &Value| {
        let path = verb(&id, what);
        call(
            &router,
            "POST",
            &path,
            Some(CONTROL),
            &[],
            Some(body.clone()),
        )
        .await
    };
    // This node runs no server for live mounts.
    let mut mounted = hold.clone();
    mounted["mounts"] = json!({"s3": 1});
    let refused = post("hold-inbound", &mounted).await;
    assert_eq!(
        refused.body["code"], "unsupported_combination",
        "{:#}",
        refused.body
    );
    for held_before in [false, true] {
        let held = post("hold-inbound", &hold).await;
        assert_eq!(held.status, StatusCode::OK, "{:#}", held.body);
        assert_eq!(held.body["held_before"], held_before);
    }
    let migration = json!({"migration_id": hold["migration_id"]});
    let released = post("release-inbound", &migration).await;
    assert_eq!(released.status, StatusCode::OK, "{:#}", released.body);
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_create_ends_an_unborn_attempt_and_answers_a_ready_one() {
    let node = TestNode::new();
    let router = node.router();
    let instance = node.instance().uuid();
    let unborn = agentrun_identity::SandboxId::standalone_create(tenant(), node.tag());
    let answer = call(
        &router,
        "POST",
        &verb(&unborn.to_string(), "cancel-create"),
        Some(CONTROL),
        &[],
        Some(json!({"instance_uid": instance})),
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{:#}", answer.body);
    valid::<internal::NodeCancelCreateAnswer>(&answer.body);
    assert_eq!(answer.body["outcome"], "ended");
    // A create that arrives after its cancel never starts.
    let refused = node.engine().create(node.boot_request(unborn));
    assert!(refused.is_err());

    let ready = node.create();
    let answer = call(
        &router,
        "POST",
        &verb(&ready.to_string(), "cancel-create"),
        Some(CONTROL),
        &[],
        Some(json!({"instance_uid": instance})),
    )
    .await;
    assert_eq!(answer.body["outcome"], "ready");
    assert_eq!(answer.body["sandbox"]["state"], "running");

    let answer = call(
        &router,
        "POST",
        &verb(&ready.to_string(), "cancel-create"),
        Some(CONTROL),
        &[],
        Some(json!({"instance_uid": agentrun_identity::Uuid::now_v7()})),
    )
    .await;
    assert_eq!(answer.status, StatusCode::CONFLICT);
}

#[tokio::test(flavor = "multi_thread")]
async fn delete_removes_an_ended_row_at_its_fence() {
    let node = TestNode::new();
    let router = node.router();
    let sandbox = node.create();
    let id = sandbox.to_string();
    let live = call(
        &router,
        "DELETE",
        &format!("/internal/v1/sandboxes/{id}"),
        Some(CONTROL),
        &[],
        None,
    )
    .await;
    assert_eq!(
        live.status,
        StatusCode::CONFLICT,
        "a row that may hold a VM is not deleted"
    );
    let kill = json!({"mutation": mutation(tenant()), "run": null});
    call(
        &router,
        "POST",
        &verb(&id, "kill"),
        Some(CONTROL),
        &[],
        Some(kill),
    )
    .await;
    let half = call(
        &router,
        "DELETE",
        &format!("/internal/v1/sandboxes/{id}?tenancy=0"),
        Some(CONTROL),
        &[],
        None,
    )
    .await;
    assert_eq!(half.status, StatusCode::BAD_REQUEST);
    let stale = format!(
        "/internal/v1/sandboxes/{id}?tenancy=3&execution_id={}",
        agentrun_identity::Uuid::now_v7()
    );
    let answer = call(&router, "DELETE", &stale, Some(CONTROL), &[], None).await;
    assert_eq!(answer.status, StatusCode::CONFLICT);
    let fenced = format!(
        "/internal/v1/sandboxes/{id}?tenancy=0&execution_id={}",
        agentrun_identity::Uuid::now_v7()
    );
    let answer = call(&router, "DELETE", &fenced, Some(CONTROL), &[], None).await;
    assert_eq!(answer.status, StatusCode::NO_CONTENT, "{:#}", answer.body);
    let gone = call(
        &router,
        "GET",
        &format!("/internal/v1/sandboxes/{id}?tenant_id={}", tenant()),
        Some(CONTROL),
        &[],
        None,
    )
    .await;
    assert_eq!(gone.status, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn disposition_answers_a_journaled_operation_and_a_create() {
    let node = TestNode::new();
    let router = node.router();
    let sandbox = node.create();
    let body = mutation(tenant());
    let operation = body["operation_id"].as_str().unwrap().to_owned();
    call(
        &router,
        "POST",
        &verb(&sandbox.to_string(), "touch"),
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    let answer = call(
        &router,
        "GET",
        &format!("/internal/v1/operations/{operation}/disposition"),
        Some(CONTROL),
        &[],
        None,
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{:#}", answer.body);
    valid::<internal::NodeOperationDisposition>(&answer.body);
    assert_eq!(answer.body["disposition"], "applied");
    assert_eq!(answer.body["phase"], "applied");
    assert_eq!(answer.body["sandbox"]["sandbox_id"], sandbox.to_string());

    let unknown = call(
        &router,
        "GET",
        &format!(
            "/internal/v1/operations/{}/disposition",
            agentrun_identity::Uuid::now_v7()
        ),
        Some(CONTROL),
        &[],
        None,
    )
    .await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_action_answers_501_never_404() {
    let node = TestNode::new();
    let sandbox = node.create();
    let answer = call(
        &node.router(),
        "POST",
        &verb(&sandbox.to_string(), "levitate"),
        Some(CONTROL),
        &[],
        Some(json!({})),
    )
    .await;
    assert_eq!(answer.status, StatusCode::NOT_IMPLEMENTED);
    assert_eq!(answer.code(), "unsupported_combination");
}

#[tokio::test(flavor = "multi_thread")]
async fn verbs_of_subsystems_the_engine_does_not_run_decode_then_refuse() {
    let node = TestNode::new();
    let router = node.router();
    let sandbox = node.create();
    let id = sandbox.to_string();
    for (method, path) in [
        ("POST", verb(&id, "fork-source")),
        ("POST", verb(&id, "restore")),
        ("POST", verb(&id, "publish-template")),
        ("POST", verb(&id, "checkpoint-rootfs")),
        ("PUT", format!("/internal/v1/sandboxes/{id}/environment")),
        ("PUT", format!("/internal/v1/sandboxes/{id}/network-policy")),
        ("PUT", "/internal/v1/template-targets".to_owned()),
        ("POST", "/internal/v1/sandboxes:materialize".to_owned()),
        ("POST", "/internal/v1/toolkits:build".to_owned()),
    ] {
        let answer = call(
            &router,
            method,
            &path,
            Some(CONTROL),
            &[],
            Some(json!({"not": "a body"})),
        )
        .await;
        assert_eq!(answer.status, StatusCode::BAD_REQUEST, "{method} {path}");
        assert_eq!(answer.code(), "invalid_request", "{method} {path}");
    }
    let usage = call(
        &router,
        "GET",
        &format!("/internal/v1/sandboxes/{id}/usage?tenant_id={}", tenant()),
        Some(CONTROL),
        &[],
        None,
    )
    .await;
    // A running sandbox's reads answer from the engine.
    assert_eq!(usage.status, StatusCode::OK, "{:#}", usage.body);
    assert_eq!(usage.body["sandbox_id"], json!(id));
    for read in ["network-policy", "exports"] {
        let answer = call(
            &router,
            "GET",
            &format!("/internal/v1/sandboxes/{id}/{read}?tenant_id={}", tenant()),
            Some(CONTROL),
            &[],
            None,
        )
        .await;
        assert_eq!(answer.status, StatusCode::OK, "{read}: {:#}", answer.body);
    }
    let prepare = call(
        &router,
        "POST",
        "/internal/v1/network-policies:prepare",
        Some(CONTROL),
        &[],
        Some(json!({"tenant_id": tenant().as_str(), "required": []})),
    )
    .await;
    assert_eq!(prepare.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(prepare.code(), "owner_unavailable");
    assert_eq!(prepare.retry_after(), Some(1));
    let status = call(
        &router,
        "GET",
        &format!(
            "/internal/v1/artifacts/{}/publication",
            "art1-t0a1b2c3-0123456789abcdef0123456789abcdef"
        ),
        Some(CONTROL),
        &[],
        None,
    )
    .await;
    assert_eq!(status.status, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn warm_stock_routes_answer_a_node_that_holds_none() {
    let node = TestNode::new();
    let router = node.router();
    let list = call(
        &router,
        "POST",
        "/internal/v1/warm:list",
        Some(CONTROL),
        &[],
        Some(json!({"tenant_id": tenant().as_str(), "key": "python-3.12"})),
    )
    .await;
    assert_eq!(list.status, StatusCode::OK);
    valid::<internal::NodeWarmListResponse>(&list.body);
    assert_eq!(list.body["sandboxes"], json!([]));
    let running = node.create();
    let kill = call(
        &router,
        "POST",
        "/internal/v1/warm:kill",
        Some(CONTROL),
        &[],
        Some(json!({"tenant_id": tenant().as_str(), "sandbox_id": running.to_string()})),
    )
    .await;
    assert_eq!(kill.status, StatusCode::OK);
    valid::<internal::NodeWarmKillResponse>(&kill.body);
    assert_eq!(kill.body["outcome"], "taken");
    assert!(
        node.engine().get(running).unwrap().execution_id().is_some(),
        "a taken sandbox runs on"
    );
    let absent = agentrun_identity::SandboxId::standalone_create(tenant(), node.tag());
    let kill = call(
        &router,
        "POST",
        "/internal/v1/warm:kill",
        Some(CONTROL),
        &[],
        Some(json!({"tenant_id": tenant().as_str(), "sandbox_id": absent.to_string()})),
    )
    .await;
    assert_eq!(kill.body["outcome"], "not_found");
}

#[tokio::test(flavor = "multi_thread")]
async fn the_control_token_guards_every_route() {
    let node = TestNode::new();
    let router = node.router();
    let path = "/internal/v1/sandboxes/query";
    let body = json!({"tenant_id": tenant().as_str(), "cursor": null, "limit": 1});
    for token in [None, Some("wrong"), Some(support::ADMIN)] {
        let answer = call(&router, "POST", path, token, &[], Some(body.clone())).await;
        assert_eq!(answer.status, StatusCode::UNAUTHORIZED, "{token:?}");
        assert_eq!(answer.code(), "unauthenticated");
        valid::<internal::InternalError>(&answer.body);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn every_route_but_health_answers_503_until_inventory_ends() {
    let node = TestNode::build(|_, _| {}, false);
    let router = node.router();
    let answer = call(
        &router,
        "POST",
        "/internal/v1/sandboxes/query",
        Some(CONTROL),
        &[],
        Some(json!({"tenant_id": tenant().as_str(), "cursor": null, "limit": 1})),
    )
    .await;
    assert_eq!(answer.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(answer.code(), "owner_unavailable");
    assert!(answer.body["retryable"].as_bool().unwrap());
    assert_eq!(answer.retry_after(), Some(1));
    let live = call(&router, "GET", "/livez", None, &[], None).await;
    assert_eq!(live.status, StatusCode::OK);
    let ready = call(&router, "GET", "/readyz", None, &[], None).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.body["phase"], "inventory");
}

#[tokio::test(flavor = "multi_thread")]
async fn every_answer_carries_its_request_id() {
    let node = TestNode::new();
    let id = agentrun_identity::Uuid::now_v7().to_string();
    let answer = call(
        &node.router(),
        "GET",
        &format!(
            "/internal/v1/operations/{}/disposition",
            agentrun_identity::Uuid::now_v7()
        ),
        Some(CONTROL),
        &[("x-agentrun-request-id", &id)],
        None,
    )
    .await;
    assert_eq!(answer.headers["x-agentrun-request-id"], id.as_str());
    assert_eq!(answer.body["request_id"], id.as_str());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_condemnation_is_recorded_answered_with_its_claims_and_forgotten() {
    let node = TestNode::new();
    let router = node.router();
    let path = "/internal/v1/condemnations/drill/7";
    let body = json!({
        "mode": "enforce",
        "candidates": [
            {
                "key": format!("blobs/sha256:{}", "ab".repeat(32)),
                "copies": ["0190f000aaaa7bbb8ccc000000000001"],
            },
            {
                "key": format!("roots/sha256:{}", "00".repeat(32)),
                "copies": ["0190f000aaaa7bbb8ccc000000000002"],
            },
        ],
    });
    let held = call(&router, "PUT", path, Some(CONTROL), &[], Some(body.clone())).await;
    assert_eq!(held.status, StatusCode::OK, "{:?}", held.body);
    // The node holds none of them: it claims nothing, and names its incarnation.
    assert_eq!(held.body["claimed"], json!([]));
    assert_eq!(
        held.body["instance"]["node_id"],
        json!(node.engine().identity().node_id().to_string())
    );
    assert_eq!(node.engine().condemnations().unwrap().len(), 1);
    let again = call(&router, "PUT", path, Some(CONTROL), &[], Some(body)).await;
    assert_eq!(again.status, StatusCode::OK);
    let forgotten = call(&router, "DELETE", path, Some(CONTROL), &[], None).await;
    assert_eq!(forgotten.status, StatusCode::NO_CONTENT);
    assert!(node.engine().condemnations().unwrap().is_empty());
    let bad = call(
        &router,
        "PUT",
        "/internal/v1/condemnations/drill/x",
        Some(CONTROL),
        &[],
        Some(json!({"mode": "enforce", "candidates": []})),
    )
    .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_hold_of_a_closure_no_named_holder_gives_is_refused_never_answered_as_held() {
    let node = TestNode::new();
    let artifact = agentrun_identity::ArtifactId::new_v7(false, tenant());
    // The simulated backend's own format, which alone this node reads.
    let own = "sim-v1\u{1f}none\u{1f}v1";
    let hold_of = |family: &str, holders: Value| {
        json!({
            "migration_id": agentrun_identity::Uuid::now_v7(),
            "sandbox_id": "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6",
            "tenancy": "1",
            "deadline_at": 0,
            "held": {
                "artifact_id": artifact.to_string(),
                "kind": "snapshot",
                "manifest_digest": format!("sha256:{}", "11".repeat(32)),
                "tenant_id": tenant().to_string(),
                "compatibility_fingerprint": "f",
                "cpu_template": "t2",
                "restore_format": {"family": family, "revision": 0},
                "agent_wire": "1.0",
                "boot_fingerprint": format!("sha256:{}", "33".repeat(32)),
                "vcpus": 1,
                "mem_mib": 256,
                "disk_mib": 64,
                "root": format!("sha256:{}", "22".repeat(32)),
                "holders": holders,
            }
        })
    };
    let hold = |holders: Value| hold_of(own, holders);
    let router = node.router();
    let path = format!("/internal/v1/artifacts/{artifact}:hold");
    let instance = json!({
        "node_id": "node-a",
        "instance_uid": agentrun_identity::Uuid::now_v7(),
    });
    let holder = json!([{
        "instance": instance.clone(),
        "endpoint_id": "ab".repeat(32),
        "direct_addresses": ["127.0.0.1:1"],
    }]);
    // A closure that no guest here could be restored from is not fetched at all.
    let foreign = hold_of("firecracker-14", holder.clone());
    let refused = call(&router, "POST", &path, Some(CONTROL), &[], Some(foreign)).await;
    assert_eq!(refused.body["code"], "unsupported_combination");
    let text = refused.body["message"].as_str().unwrap();
    assert!(text.contains("restore format firecracker-14"), "{text}");

    let named = hold(holder);
    let refused = call(&router, "POST", &path, Some(CONTROL), &[], Some(named)).await;
    // The import's own failure is answered, not a refusal of the request's shape.
    assert!(!refused.status.is_success(), "{:?}", refused.body);
    assert_ne!(
        refused.body["code"], "invalid_request",
        "{:?}",
        refused.body
    );
    assert!(
        refused.body["message"]
            .as_str()
            .unwrap()
            .contains("import a closure from a peer"),
        "{:?}",
        refused.body
    );

    // A holder that states no endpoint is not dialed: the restore reads the origin.
    let undialed = hold(json!([{
        "instance": instance,
        "endpoint_id": "node-a",
        "direct_addresses": [],
    }]));
    let answered = call(&router, "POST", &path, Some(CONTROL), &[], Some(undialed)).await;
    assert_eq!(answered.status, StatusCode::OK, "{:?}", answered.body);
    assert_eq!(answered.body["already_held"], json!(false));
    assert_eq!(answered.body["objects"], json!(0));
}

/// A resolver that records each checkpoint it is asked for and answers that its origin holds
/// none of it.
#[derive(Debug, Default)]
struct Recording {
    asked: parking_lot::Mutex<Vec<(String, agentrun_identity::SandboxId)>>,
}

impl agentrun_node_api::ArtifactResolver for Recording {
    fn checkpoint(
        &self,
        descriptor: &internal::AuthorizedArtifactDescriptor,
        sandbox: agentrun_identity::SandboxId,
        _mode: internal::ResumeMode,
        deadline_unix_ms: u64,
    ) -> Result<
        (
            agentrun_node::RemoteCheckpoint,
            Vec<agentrun_node::RemoteDisk>,
        ),
        agentrun_error::BoxError,
    > {
        assert!(deadline_unix_ms > 0);
        let artifact = descriptor
            .ready
            .as_ref()
            .map(|ready| ready.artifact_id.clone())
            .unwrap_or_default();
        self.asked.lock().push((artifact, sandbox));
        Err(agentrun_error::BoxError::new(
            agentrun_node::EngineError::RemoteRefused {
                what: "a root's read".to_owned(),
                reason: "the origin holds no root".to_owned(),
                retryable: false,
                location: snafu::location!(),
            },
        ))
    }

    fn template(
        &self,
        _registered: &internal::RegisteredTemplateRef,
        _reference: &str,
        _deadline_unix_ms: u64,
    ) -> Result<agentrun_node::RegisteredRoot, agentrun_error::BoxError> {
        unreachable!("no template is pulled here")
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_start_of_a_published_snapshot_the_node_does_not_hold_asks_its_resolver() {
    let resolver = std::sync::Arc::new(Recording::default());
    let shared = std::sync::Arc::clone(&resolver);
    let node = TestNode::build(
        move |_, api| {
            api.resolver = Some(shared as std::sync::Arc<dyn agentrun_node_api::ArtifactResolver>)
        },
        true,
    );
    let router = node.router();
    let artifact = "art1-t0a1b2c3-0123456789abcdef0123456789abcdef";
    let mut body = create_body(&node, Uuid::now_v7());
    body["workload"]["tenant_id"] = json!(tenant().as_str());
    body["workload"]["start"] = json!({
        "kind": "restore_snapshot_registered",
        "registered": {
            "artifact_id": "art1-t0a1b2c3-fedcba9876543210fedcba9876543210",
            "manifest_digest": format!("sha256:{}", "c".repeat(64)),
            "origin": "o",
            "backend": "simulated",
            "startups": [],
            "level": "head",
            "flat_disk": false,
            "flat_memory": false,
        },
        "source": {
            "kind": "ready",
            "ready": {
                "artifact_id": artifact,
                "kind": "snapshot",
                "manifest_digest": format!("sha256:{}", "a".repeat(64)),
                "tenant_id": tenant().as_str(),
                "compatibility_fingerprint": "f",
                "cpu_template": "t2",
                "restore_format": {"family": "firecracker", "revision": 1},
                "agent_wire": "1.0",
                "boot_fingerprint": format!("sha256:{}", "b".repeat(64)),
                "ready_revision": 1,
                "object_url": "origin://o/roots/sha256:00.01",
                "object_access_expires_at": 0,
            },
        },
    });
    let answer = call(
        &router,
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    // The start reached the resolver: the answer is its refusal, not `unsupported_combination`.
    assert_eq!(answer.code(), "artifact_unavailable", "{:?}", answer.body);
    let asked = resolver.asked.lock();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, artifact);
    assert_eq!(asked[0].1.tenant(), tenant());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_preparation_hint_waits_in_the_node_s_policy_catalog() {
    let catalog = agentrun_node::policies::PolicyCatalog::in_memory();
    let held = catalog.clone();
    let node = TestNode::build(move |_, api| api.policies = Some(held), true);
    let router = node.router();
    let required = json!([{"policy_id": "egress", "version": "v1"}]);
    let prepare = call(
        &router,
        "POST",
        "/internal/v1/network-policies:prepare",
        Some(CONTROL),
        &[],
        Some(json!({"tenant_id": tenant().as_str(), "required": required})),
    )
    .await;
    assert_eq!(prepare.status, StatusCode::ACCEPTED);
    let newer = call(
        &router,
        "POST",
        "/internal/v1/network-policies:prepare",
        Some(CONTROL),
        &[],
        Some(json!({"tenant_id": tenant().as_str(), "required": [{"policy_id": "egress", "version": "v2"}]})),
    )
    .await;
    assert_eq!(newer.status, StatusCode::ACCEPTED);
    let hints = catalog.take_hints(agentrun_node::policies::HINTS_PER_PASS);
    assert_eq!(hints.len(), 1, "a newer hint replaces an older one");
    assert_eq!(hints[0].tenant, tenant());
    assert_eq!(hints[0].required[0].version, "v2");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_patch_relabels_a_live_row_and_replays() {
    let node = TestNode::new();
    let router = node.router();
    let sandbox = node.create();
    let body = json!({
        "mutation": mutation(tenant()),
        "labels": {"team": "a"},
        "lifecycle": {"ttl_secs": 900, "on_expiry": "pause"},
    });
    let path = format!("/internal/v1/sandboxes/{sandbox}");
    let patched = call(
        &router,
        "PATCH",
        &path,
        Some(CONTROL),
        &[],
        Some(body.clone()),
    )
    .await;
    assert_eq!(patched.status, StatusCode::OK, "{:#}", patched.body);
    valid::<internal::NodeSandboxRecord>(&patched.body);
    assert_eq!(patched.body["labels"]["team"], "a");
    let lifecycle = &patched.body["effective_lifecycle"];
    assert_eq!(lifecycle["ttl_secs"], 900);
    assert_eq!(lifecycle["on_expiry"], "pause");
    let again = call(&router, "PATCH", &path, Some(CONTROL), &[], Some(body)).await;
    assert!(again.replayed());
    let other = call(
        &router,
        "PATCH",
        &path,
        Some(CONTROL),
        &[],
        Some(json!({"mutation": mutation(other_tenant()), "labels": {}})),
    )
    .await;
    assert_eq!(other.status, StatusCode::NOT_FOUND);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_sealed_pause_names_its_checkpoint_and_a_released_artifact_is_dropped() {
    let node = TestNode::new();
    let router = node.router();
    let sandbox = node.create();
    let id = sandbox.to_string();
    let body = mutation(tenant());
    let operation = body["operation_id"].as_str().unwrap().to_owned();
    let paused = call(
        &router,
        "POST",
        &verb(&id, "pause"),
        Some(CONTROL),
        &[],
        Some(
            json!({"mutation": body, "kind": "memory", "retention": "node_local", "reuse": "many"}),
        ),
    )
    .await;
    assert_eq!(paused.status, StatusCode::OK, "{:#}", paused.body);
    let artifact = paused.body["checkpoint_artifact_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let disposition = call(
        &router,
        "GET",
        &format!("/internal/v1/operations/{operation}/disposition"),
        Some(CONTROL),
        &[],
        None,
    )
    .await;
    assert_eq!(disposition.status, StatusCode::OK, "{:#}", disposition.body);
    valid::<internal::NodeOperationDisposition>(&disposition.body);
    let sealed = &disposition.body["pause_sealed"];
    assert_eq!(sealed["artifact"]["artifact_id"], artifact.as_str());
    assert_eq!(sealed["state"], "paused_local_ready");
    assert_eq!(sealed["resume_mode"], "memory_restore");
    assert_eq!(
        sealed["artifact"]["origin"]["node_id"],
        node.engine().identity().node_id().as_str()
    );
    // An archive delay needs a control store to commit to: a standalone node refuses it.
    let delayed = call(
        &router,
        "POST",
        &verb(&node.create().to_string(), "pause"),
        Some(CONTROL),
        &[],
        Some(json!({"mutation": mutation(tenant()), "kind": "memory", "retention": "node_local", "archive_after_secs": 60})),
    )
    .await;
    assert_eq!(
        delayed.status,
        StatusCode::BAD_REQUEST,
        "{:#}",
        delayed.body
    );
    assert_eq!(delayed.code(), "unsupported_combination");

    // The paused row stands on its checkpoint: a release drops the artifact's row and leaves the
    // files with the sandbox, which resumes from them.
    let release = |artifact: String| {
        let router = router.clone();
        async move {
            call(
                &router,
                "POST",
                &format!("/internal/v1/artifacts/{artifact}:release"),
                Some(CONTROL),
                &[],
                Some(json!({"tenant_id": tenant().as_str()})),
            )
            .await
        }
    };
    let stood_on = release(artifact.clone()).await;
    assert_eq!(stood_on.status, StatusCode::OK, "{:#}", stood_on.body);
    valid::<internal::NodeArtifactReleaseResult>(&stood_on.body);
    assert_eq!(stood_on.body["dropped"], true);
    assert_eq!(release(artifact.clone()).await.body["dropped"], false);
    node.engine()
        .resume(
            sandbox,
            agentrun_node::Mutation {
                operation_id: OperationId::from_uuid(Uuid::now_v7()),
                digest: SemanticDigest::of_bytes(b"resume"),
                run: None,
            },
        )
        .unwrap();
    node.engine()
        .kill(
            sandbox,
            agentrun_node::Mutation {
                operation_id: OperationId::from_uuid(Uuid::now_v7()),
                digest: SemanticDigest::of_bytes(b"kill"),
                run: None,
            },
        )
        .unwrap();
    // A snapshot the sandbox no longer stands on is dropped once, then answered not dropped.
    let running = node.create();
    let snapshot = node
        .engine()
        .snapshot(
            running,
            SnapshotRequest {
                mutation: agentrun_node::Mutation {
                    operation_id: OperationId::from_uuid(Uuid::now_v7()),
                    digest: SemanticDigest::of_bytes(b"snapshot"),
                    run: None,
                },
                hook_timeout_ms: None,
            },
        )
        .unwrap();
    let snapshot_id = snapshot.artifact_id.to_string();
    let dropped = release(snapshot_id.clone()).await;
    assert_eq!(dropped.status, StatusCode::OK, "{:#}", dropped.body);
    valid::<internal::NodeArtifactReleaseResult>(&dropped.body);
    assert_eq!(dropped.body["dropped"], true);
    assert!(!node.engine().holds_artifact(&snapshot.artifact_id));
    let again = release(snapshot_id).await;
    assert_eq!(again.body["dropped"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn the_environment_of_a_run_is_read_and_updated_at_its_owner() {
    let node = TestNode::new();
    let router = node.router();
    let sandbox = node.create();
    let id = sandbox.to_string();
    let path = format!("/internal/v1/sandboxes/{id}/environment");
    let read = call(
        &router,
        "GET",
        &format!("{path}?tenant_id={}", tenant()),
        Some(CONTROL),
        &[],
        None,
    )
    .await;
    assert_eq!(read.status, StatusCode::OK, "{:#}", read.body);
    valid::<internal::EnvironmentStatus>(&read.body);
    assert_eq!(read.body["revision"], 0);
    let epoch = read.body["epoch"].as_str().unwrap().to_owned();
    let row = node.engine().get(sandbox).unwrap();
    let mutation_body = mutation(tenant());
    let update = json!({
        "mutation": mutation_body,
        "expected_instance": {"node_id": node.engine().identity().node_id().as_str(), "instance_uid": node.instance().uuid()},
        "run": {"tenancy": row.entry().record.tenancy.0.to_string(), "execution_id": row.execution_id().unwrap().uuid()},
        "update": {
            "operation_id": mutation_body["operation_id"],
            "expected_epoch": epoch,
            "expected_revision": 0,
            "mode": "replace",
            "env": {"A": "1"},
            "remove": [],
        },
    });
    let updated = call(
        &router,
        "PUT",
        &path,
        Some(CONTROL),
        &[],
        Some(update.clone()),
    )
    .await;
    assert_eq!(updated.status, StatusCode::OK, "{:#}", updated.body);
    valid::<internal::EnvironmentStatus>(&updated.body);
    assert_eq!(updated.body["revision"], 1);
    assert_eq!(updated.body["names"], json!(["A"]));
    let again = call(
        &router,
        "PUT",
        &path,
        Some(CONTROL),
        &[],
        Some(update.clone()),
    )
    .await;
    assert!(again.replayed());
    // A reader group of the environment file is delivered and answered.
    let grouped_body = mutation(tenant());
    let mut grouped = update.clone();
    grouped["mutation"] = grouped_body.clone();
    grouped["update"]["operation_id"] = grouped_body["operation_id"].clone();
    grouped["update"]["expected_revision"] = json!(1);
    grouped["update"]["reader_gid"] = json!(1001);
    let grouped = call(&router, "PUT", &path, Some(CONTROL), &[], Some(grouped)).await;
    assert_eq!(grouped.status, StatusCode::OK, "{:#}", grouped.body);
    valid::<internal::EnvironmentStatus>(&grouped.body);
    assert_eq!(grouped.body["revision"], 2);
    assert_eq!(grouped.body["reader_gid"], 1001);
    // Another incarnation is refused.
    let mut stale = update;
    stale["expected_instance"]["instance_uid"] = json!(Uuid::now_v7());
    stale["mutation"] = mutation(tenant());
    let refused = call(&router, "PUT", &path, Some(CONTROL), &[], Some(stale)).await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{:#}", refused.body);
    let application = call(
        &router,
        "GET",
        &format!(
            "/internal/v1/sandboxes/{id}/application?tenant_id={}",
            tenant()
        ),
        Some(CONTROL),
        &[],
        None,
    )
    .await;
    assert_eq!(application.status, StatusCode::OK, "{:#}", application.body);
    valid::<internal::ApplicationStatus>(&application.body);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_live_policy_update_on_a_node_with_no_native_network_is_refused_before_any_side_effect() {
    let node = TestNode::new();
    let router = node.router();
    let sandbox = node.create();
    let id = sandbox.to_string();
    let path = format!("/internal/v1/sandboxes/{id}/network-policy");
    let row = node.engine().get(sandbox).unwrap();
    let update = json!({
        "mutation": mutation(tenant()),
        "expected_instance": {"node_id": node.engine().identity().node_id().as_str(), "instance_uid": node.instance().uuid()},
        "run": {"tenancy": row.entry().record.tenancy.0.to_string(), "execution_id": row.execution_id().unwrap().uuid()},
        "expected_revision": 1,
        "network": {
            "egress_mode": "native",
            "required_capabilities": [],
            "adapter_profile_version": 1,
            "inspection": "packet",
            "policy": {"mandatory_epoch": 0, "restrictions": []},
        },
        "budget_ms": 1000,
    });
    valid::<internal::NodeUpdateNetworkPolicyRequest>(&update);
    let refused = call(
        &router,
        "PUT",
        &path,
        Some(CONTROL),
        &[],
        Some(update.clone()),
    )
    .await;
    assert_eq!(
        refused.status,
        StatusCode::BAD_REQUEST,
        "{:#}",
        refused.body
    );
    assert_eq!(refused.code(), "unsupported_combination");
    // Another incarnation is refused first.
    let mut stale = update;
    stale["expected_instance"]["instance_uid"] = json!(Uuid::now_v7());
    let refused = call(&router, "PUT", &path, Some(CONTROL), &[], Some(stale)).await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{:#}", refused.body);
    // The binding still reads revision 1.
    let read = call(
        &router,
        "GET",
        &format!("{path}?tenant_id={}", tenant()),
        Some(CONTROL),
        &[],
        None,
    )
    .await;
    assert_eq!(read.body["recorded_revision"], 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_export_call_reaches_the_engine_which_refuses_a_sandbox_with_no_export_path() {
    let node = TestNode::new();
    let router = node.router();
    let sandbox = node.create();
    let id = sandbox.to_string();
    let path = format!("/internal/v1/sandboxes/{id}/exports");
    let bad = call(
        &router,
        "POST",
        &path,
        Some(CONTROL),
        &[],
        Some(json!({"not": "a body"})),
    )
    .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    let request = json!({
        "tenant_id": tenant().as_str(),
        "toolkit": "art1-t0a1b2c3-0123456789abcdef0123456789abcdef",
        "name": "tools",
        "digest": format!("sha256:{}", "a".repeat(64)),
        "size_bytes": 4096,
    });
    let refused = call(
        &router,
        "POST",
        &path,
        Some(CONTROL),
        &[],
        Some(request.clone()),
    )
    .await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{:#}", refused.body);
    // Another tenant's sandbox is not found.
    let mut other = request;
    other["tenant_id"] = json!("zzzzzzzz");
    let hidden = call(&router, "POST", &path, Some(CONTROL), &[], Some(other)).await;
    assert_eq!(hidden.status, StatusCode::NOT_FOUND, "{:#}", hidden.body);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_startup_build_boots_settles_and_seals_its_staged_checkpoint() {
    use agentrun_identity::{ArtifactId, ArtifactPurpose, SandboxId};

    let node = TestNode::new();
    let router = node.router();
    let mutation = mutation(tenant());
    let operation: Uuid = serde_json::from_value(mutation["operation_id"].clone()).unwrap();
    let op = OperationId::from_uuid(operation);
    let sandbox = SandboxId::create_attempt(tenant(), op, node.instance(), node.tag());
    let artifact =
        ArtifactId::of_operation(false, tenant(), op, ArtifactPurpose::StartupCheckpoint);
    let body = json!({
        "mutation": mutation,
        "sandbox_id": sandbox.to_string(),
        "workload": workload(tenant().as_str()),
        "resources": {"vcpus": 1, "mem_mib": 512, "disk_mib": 1024},
        "artifact_id": artifact.to_string(),
        "class": null,
        // A node that maps a build's images as drives fills nothing first: it refuses no
        // `hydrate: false`.
        "hydrate": false
    });
    let accepted = call(
        &router,
        "POST",
        "/internal/v1/templates:prepare-startup",
        Some(CONTROL),
        &[],
        Some(body.clone()),
    )
    .await;
    assert_eq!(accepted.status, StatusCode::ACCEPTED, "{:#}", accepted.body);
    valid::<internal::NodeOperationAccepted>(&accepted.body);
    let path = format!("/internal/v1/operations/{operation}/disposition");
    let mut disposition = Value::Null;
    for _ in 0..500 {
        disposition = call(&router, "GET", &path, Some(CONTROL), &[], None)
            .await
            .body;
        if disposition["disposition"] != json!("indeterminate") {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    valid::<internal::NodeOperationDisposition>(&disposition);
    assert_eq!(
        disposition["disposition"],
        json!("applied"),
        "{disposition:#}"
    );
    let sealed = &disposition["fork_source_sealed"];
    assert_eq!(sealed["sandbox_id"], json!(sandbox.to_string()));
    assert_eq!(
        sealed["artifact"]["artifact_id"],
        json!(artifact.to_string())
    );
    // The store staged the artifact under the build's operation: its seal names that one.
    assert_eq!(sealed["artifact"]["operation_id"], json!(operation));
    assert!(node.engine().holds_artifact(&artifact));
    // The build sandbox ended.
    let ended = node
        .engine()
        .get(sandbox)
        .map(|view| view.state() != agentrun_node_store::NodeState::Running)
        .unwrap_or(true);
    assert!(ended, "the build sandbox ended");
    // A repeat of the request answers the build that ran.
    let again = call(
        &router,
        "POST",
        "/internal/v1/templates:prepare-startup",
        Some(CONTROL),
        &[],
        Some(body.clone()),
    )
    .await;
    assert_eq!(again.status, StatusCode::ACCEPTED);
    // A build of a sandbox its operation does not derive is refused.
    let mut wrong = body;
    wrong["sandbox_id"] = json!(node.create().to_string());
    let refused = call(
        &router,
        "POST",
        "/internal/v1/templates:prepare-startup",
        Some(CONTROL),
        &[],
        Some(wrong),
    )
    .await;
    assert_eq!(
        refused.status,
        StatusCode::BAD_REQUEST,
        "{:#}",
        refused.body
    );
}

/// The idle stock the node lists under `key` for the test's tenant.
async fn idle_stock(router: &axum::Router, key: &str) -> Vec<Value> {
    let list = call(
        router,
        "POST",
        "/internal/v1/warm:list",
        Some(CONTROL),
        &[],
        Some(json!({"tenant_id": tenant().as_str(), "key": key})),
    )
    .await;
    assert_eq!(list.status, StatusCode::OK, "{:#}", list.body);
    valid::<internal::NodeWarmListResponse>(&list.body);
    list.body["sandboxes"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_startup_restore_with_a_warm_spec_builds_restored_stock() {
    let node = TestNode::new();
    let router = node.router();
    let built = node
        .engine()
        .build_startup(TEMPLATE, agentrun_domain::Size::new(1, 512).unwrap())
        .unwrap();
    let mut body = create_body(&node, Uuid::now_v7());
    body["workload"]["start"] = json!({
        "kind": "restore_startup_local",
        "template_ref": TEMPLATE,
        "warm": {"key": "restore:k"},
    });
    let answer = call(
        &router,
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(body.clone()),
    )
    .await;
    assert_eq!(answer.status, StatusCode::CREATED, "{:#}", answer.body);
    let stock = idle_stock(&router, "restore:k").await;
    assert_eq!(stock.len(), 1, "{stock:#?}");
    let sandbox =
        agentrun_identity::SandboxId::parse(stock[0]["sandbox_id"].as_str().unwrap()).unwrap();
    let entry = node.engine().get(sandbox).unwrap();
    assert_eq!(
        entry.entry().record.start.checkpoint,
        Some(built.artifact_id)
    );
    // A template with no after_restore hook owes none to the take.
    assert!(!entry.entry().record.after_restore_owed);

    // A request mount with a warm specification is still refused.
    body["request_id"] = json!(Uuid::now_v7());
    body["workload"]["start"]["mounts"] = json!([{
        "name": "data",
        "guest_path": "/data",
        "source": {"kind": "ephemeral", "size_bytes": 67_108_864, "fs": "ext4"},
        "snapshot_policy": "excluded"
    }]);
    let refused = call(
        &router,
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_eq!(refused.code(), "invalid_request", "{:#}", refused.body);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_registered_startup_restore_with_a_warm_spec_fetches_and_builds_stock() {
    let resolver = std::sync::Arc::new(Recording::default());
    let shared = std::sync::Arc::clone(&resolver);
    let node = TestNode::build(
        move |_, api| {
            api.resolver = Some(shared as std::sync::Arc<dyn agentrun_node_api::ArtifactResolver>)
        },
        true,
    );
    let router = node.router();
    let built = node
        .engine()
        .build_startup(TEMPLATE, agentrun_domain::Size::new(1, 512).unwrap())
        .unwrap();
    let start = |artifact: &str| {
        json!({
            "kind": "restore_startup_registered",
            "registered": {
                "artifact_id": "art1-t0a1b2c3-fedcba9876543210fedcba9876543210",
                "manifest_digest": format!("sha256:{}", "c".repeat(64)),
                "origin": "o",
                "backend": "simulated",
                "startups": [],
                "level": "head",
                "flat_disk": false,
                "flat_memory": false,
            },
            "source": {
                "kind": "ready",
                "ready": {
                    "artifact_id": artifact,
                    "kind": "snapshot",
                    "manifest_digest": format!("sha256:{}", "a".repeat(64)),
                    "tenant_id": tenant().as_str(),
                    "compatibility_fingerprint": "f",
                    "cpu_template": "t2",
                    "restore_format": {"family": "firecracker", "revision": 1},
                    "agent_wire": "1.0",
                    "boot_fingerprint": format!("sha256:{}", "b".repeat(64)),
                    "ready_revision": 1,
                    "object_url": "origin://o/roots/sha256:00.01",
                    "object_access_expires_at": 0,
                },
            },
            "warm": {"key": "restore:registered", "network_open": true},
        })
    };
    // A node that holds the checkpoint restores it as it lies: nothing is fetched.
    let mut held = create_body(&node, Uuid::now_v7());
    held["workload"]["start"] = start(&built.artifact_id.to_string());
    let answer = call(
        &router,
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(held),
    )
    .await;
    assert_eq!(answer.status, StatusCode::CREATED, "{:#}", answer.body);
    assert!(resolver.asked.lock().is_empty(), "nothing was fetched");
    assert_eq!(idle_stock(&router, "restore:registered").await.len(), 1);

    // A node that does not hold it asks its resolver for the closure once, as a restore does:
    // the answer is the resolver's refusal, not a refusal of the warm specification.
    let absent = "art1-t0a1b2c3-0123456789abcdef0123456789abcdef";
    let mut fetched = create_body(&node, Uuid::now_v7());
    fetched["workload"]["start"] = start(absent);
    let answer = call(
        &router,
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(fetched),
    )
    .await;
    assert_eq!(answer.code(), "artifact_unavailable", "{:#}", answer.body);
    let asked = resolver.asked.lock();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, absent);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stop_cancels_a_create_held_at_readiness_and_waits_for_its_lane() {
    use std::time::{Duration, Instant};
    let node = TestNode::new();
    // The guest never answers: the create waits at its readiness until it is cancelled.
    node.host.inject(support::FakeFault::GuestSilent);
    let engine = node.engine().clone();
    let sandbox = agentrun_identity::SandboxId::standalone_create(tenant(), node.tag());
    let mut request = node.boot_request(sandbox);
    request.budget = Duration::from_secs(60);
    let create = {
        let engine = engine.clone();
        tokio::spawn(async move {
            let lanes = engine.clone();
            lanes
                .lanes()
                .run(agentrun_node::LaneKind::Starts, move || {
                    engine.create(request).is_ok()
                })
                .await
        })
    };
    // Its VMM runs once its attempt is entered: it waits at the guest's readiness now.
    let held = Instant::now() + Duration::from_secs(10);
    while node.host.live_of(sandbox).is_empty() && Instant::now() < held {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    assert!(!node.host.live_of(sandbox).is_empty(), "the create started");
    let starts = engine.lanes().lane(agentrun_node::LaneKind::Starts).busy();
    assert_eq!(starts, 1, "the create holds its lane");

    let stopping = engine.clone();
    let asked = Instant::now();
    let busy = tokio::task::spawn_blocking(move || {
        stopping.halt_and_drain(Instant::now() + Duration::from_secs(10))
    })
    .await
    .unwrap();
    assert_eq!(busy, 0, "the stop waited for the lane to drain");
    assert_eq!(engine.lanes().busy(), 0);
    assert!(
        asked.elapsed() < Duration::from_secs(10),
        "the create was cancelled, not waited out"
    );
    let created = create.await.unwrap().unwrap();
    assert!(!created, "a cancelled create answers no sandbox");
    assert!(!engine.is_alive());
}

/// The create of a cell for a sandbox whose data disk keeps versions.
fn create_with_a_data_disk(node: &TestNode, rules: Value) -> Value {
    let mut body = create_body(node, agentrun_identity::Uuid::now_v7());
    body["resources"]["disk_mib"] = json!(8_192);
    body["workload"]["start"]["mounts"] = json!([{
        "name": "data-disk", "guest_path": "/work", "snapshot_policy": "excluded",
        "source": {"kind": "ephemeral", "size_bytes": 1u64 << 30, "fs": "ext4", "keeps_versions": true},
    }]);
    body["workload"]["start"]["disk_versions"] = json!({ "rules": rules });
    body
}

/// The record says what the sandbox keeps versions of, by which the API server refuses a call
/// that would leave them behind; it says nothing where the sandbox keeps none.
#[tokio::test(flavor = "multi_thread")]
async fn a_record_says_what_its_sandbox_keeps_versions_of() {
    let node = TestNode::new();
    let router = node.router();
    for root in [true, false] {
        let mut body = create_body(&node, agentrun_identity::Uuid::now_v7());
        if root {
            body["workload"]["start"]["disk_versions"] = json!({"root": true});
        }
        let made = call(
            &router,
            "POST",
            "/internal/v1/sandboxes",
            Some(CONTROL),
            &[],
            Some(body),
        )
        .await;
        assert_eq!(made.status, StatusCode::CREATED, "{:#}", made.body);
        let record = &made.body["sandbox"];
        let kept = root.then(|| json!({"data_disk": false, "root": true}));
        assert_eq!(record.get("kept_versions"), kept.as_ref(), "{record:#}");
    }
}

/// The five calls reach the engine with the tenant they are made for. This node runs no mount
/// plane, so its sandbox has no data disk: what the engine answers for such a sandbox is what
/// shows that each call arrived.
#[tokio::test(flavor = "multi_thread")]
async fn the_api_server_of_a_cell_asks_for_the_disk_versions_of_a_sandbox() {
    let node = TestNode::new();
    let router = node.router();
    let ask = async |method: &str, path: String, body: Option<Value>| {
        call(&router, method, &path, Some(CONTROL), &[], body).await
    };
    let body = create_body(&node, agentrun_identity::Uuid::now_v7());
    let created = ask("POST", "/internal/v1/sandboxes".to_owned(), Some(body)).await;
    assert_eq!(created.status, StatusCode::CREATED, "{:#}", created.body);
    let id = created.body["sandbox"]["sandbox_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let versions = format!("/internal/v1/sandboxes/{id}/disk-versions");
    let of_tenant = format!("{versions}?tenant_id={}", tenant());

    let page = ask("GET", of_tenant.clone(), None).await;
    assert_eq!(page.status, StatusCode::OK, "{:#}", page.body);
    valid::<internal::DiskVersionPage>(&page.body);
    assert_eq!(page.body["versions"], json!([]));
    // The last page names no cursor.
    assert_eq!(page.body.get("next_cursor"), None);
    let within = ask("GET", format!("{of_tenant}&limit=1000&cursor=7"), None).await;
    assert_eq!(within.status, StatusCode::OK, "{:#}", within.body);
    for query in ["limit=0", "limit=1001", "cursor=07"] {
        let refused = ask("GET", format!("{of_tenant}&{query}"), None).await;
        assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{query}");
    }
    // A list names its tenant.
    let unnamed = ask("GET", versions.clone(), None).await;
    assert_eq!(
        unnamed.status,
        StatusCode::BAD_REQUEST,
        "{:#}",
        unnamed.body
    );

    let version = format!("dv1-{id}-0190f1e2d3c47a5b8c6d7e8f90a1b2c3");
    let take =
        json!({"mutation": mutation(tenant()), "take": {"labels": {"名": "值"}, "keep": true}});
    let rules = json!({"mutation": mutation(tenant()), "rules": {"keep_last_count": 3},
                       "bound_bytes": 2u64 << 30});
    let amend = json!({"mutation": mutation(tenant()), "amend": {"keep": false}});
    let delete = json!({"mutation": mutation(tenant())});
    for (method, path, body, status) in [
        ("POST", versions.clone(), take, StatusCode::CONFLICT),
        (
            "PUT",
            format!("{versions}/rules"),
            rules,
            StatusCode::CONFLICT,
        ),
        (
            "PATCH",
            format!("{versions}/{version}"),
            amend,
            StatusCode::NOT_FOUND,
        ),
        (
            "DELETE",
            format!("{versions}/{version}"),
            delete,
            StatusCode::NOT_FOUND,
        ),
    ] {
        let answer = ask(method, path.clone(), Some(body)).await;
        assert_eq!(answer.status, status, "{method} {path}: {:#}", answer.body);
    }
    // A body that the contract does not know, and rules that hold nothing.
    for (method, path, body) in [
        (
            "POST",
            versions.clone(),
            json!({"mutation": mutation(tenant()), "take": {"keeps": true}}),
        ),
        ("POST", versions.clone(), json!({"take": {}})),
        (
            "PUT",
            format!("{versions}/rules"),
            json!({"mutation": mutation(tenant()), "rules": {"keep_last_count": 0}}),
        ),
    ] {
        let refused = ask(method, path.clone(), Some(body)).await;
        assert_eq!(
            refused.status,
            StatusCode::BAD_REQUEST,
            "{method} {path}: {:#}",
            refused.body
        );
    }

    // Another tenant's words find no sandbox, on every route.
    let foreign = ask(
        "GET",
        format!("{versions}?tenant_id={}", other_tenant()),
        None,
    )
    .await;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND, "{:#}", foreign.body);
    for (method, path, body) in [
        (
            "POST",
            versions.clone(),
            json!({"mutation": mutation(other_tenant()), "take": {}}),
        ),
        (
            "PUT",
            format!("{versions}/rules"),
            json!({"mutation": mutation(other_tenant()), "rules": {}}),
        ),
        (
            "PATCH",
            format!("{versions}/{version}"),
            json!({"mutation": mutation(other_tenant()), "amend": {}}),
        ),
        (
            "DELETE",
            format!("{versions}/{version}"),
            json!({"mutation": mutation(other_tenant())}),
        ),
    ] {
        let foreign = ask(method, path.clone(), Some(body)).await;
        assert_eq!(
            foreign.status,
            StatusCode::NOT_FOUND,
            "{method} {path}: {:#}",
            foreign.body
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_boot_of_a_cell_keeps_versions_only_of_a_data_disk() {
    let node = TestNode::new();
    let router = node.router();
    // Rules and no disk that keeps versions.
    let mut body = create_body(&node, agentrun_identity::Uuid::now_v7());
    body["workload"]["start"]["disk_versions"] = json!({"rules": {"keep_last_count": 3}});
    let refused = call(
        &router,
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_eq!(
        refused.status,
        StatusCode::BAD_REQUEST,
        "{:#}",
        refused.body
    );
    // A rule of 0 holds nothing, whatever the disk.
    let body = create_with_a_data_disk(&node, json!({"keep_last_count": 0}));
    let refused = call(
        &router,
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_eq!(
        refused.status,
        StatusCode::BAD_REQUEST,
        "{:#}",
        refused.body
    );
    // A whole boot with its disk is read as the contract says, and reaches the engine: this
    // node runs no mount plane, so it is refused there and not as a request that is wrong.
    let body = create_with_a_data_disk(&node, json!({"keep_last_count": 5}));
    valid::<internal::NodeCreateRequest>(&body);
    let answer = call(
        &router,
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_ne!(answer.status, StatusCode::CREATED, "{:#}", answer.body);
    assert_ne!(answer.status, StatusCode::BAD_REQUEST, "{:#}", answer.body);
}

/// A node whose templates run `before_checkpoint`.
fn preparing() -> TestNode {
    let hooks = agentrun_node::subsystems::TemplateHooks {
        before_checkpoint: true,
        after_restore: false,
    };
    TestNode::hooked(hooks, |_, _| {}, true)
}

/// How often a guest was asked to prepare for a checkpoint.
fn asked(node: &TestNode) -> usize {
    let script = node.guest.script.lock();
    let of = agentrun_node::subsystems::HookPoint::BeforeCheckpoint;
    script.hooks.iter().filter(|(_, at, _)| *at == of).count()
}

/// The body of a fork source of a sandbox of the test tenant, and its operation.
fn source_body(sandbox: SandboxId, not_after_ms: Option<i64>) -> (Value, Uuid) {
    let mutation = mutation(tenant());
    let operation: Uuid = serde_json::from_value(mutation["operation_id"].clone()).unwrap();
    let artifact = agentrun_identity::ArtifactId::of_operation(
        false,
        sandbox.tenant(),
        OperationId::from_uuid(operation),
        agentrun_identity::ArtifactPurpose::ForkSource,
    );
    let mut body = json!({
        "mutation": mutation,
        "artifact_id": artifact.to_string(),
        "fan_out": 0,
        "child_plan_digest": format!("sha256:{}", "0".repeat(64)),
    });
    if let Some(at) = not_after_ms {
        body["not_after_ms"] = json!(at);
    }
    valid::<internal::NodeForkSourceRequest>(&body);
    (body, operation)
}

/// What the node says of `operation`, once `done` holds.
async fn said(router: &axum::Router, operation: Uuid, done: impl Fn(&Value) -> bool) -> Value {
    let path = format!("/internal/v1/operations/{operation}/disposition");
    let mut said = Value::Null;
    for _ in 0..500 {
        said = call(router, "GET", &path, Some(CONTROL), &[], None)
            .await
            .body;
        if done(&said) {
            return said;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("{said:#}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fork_source_is_answered_before_its_guest_prepared() {
    let node = preparing();
    let router = node.router();
    let sandbox = node.create();
    let lasts = std::time::Duration::from_millis(600);
    node.guest.script.lock().hook_lasts = lasts;
    let (body, operation) = source_body(sandbox, Some(i64::MAX));
    let path = verb(&sandbox.to_string(), "fork-source");
    let begun = std::time::Instant::now();
    // Asked again meanwhile, it starts nothing more.
    for _ in 0..3 {
        let body = Some(body.clone());
        let taken = call(&router, "POST", &path, Some(CONTROL), &[], body).await;
        assert_eq!(taken.status, StatusCode::ACCEPTED, "{:#}", taken.body);
        valid::<internal::NodeOperationAccepted>(&taken.body);
    }
    let open = said(&router, operation, |_| true).await;
    assert_eq!(open["disposition"], "indeterminate", "{open:#}");
    assert!(begun.elapsed() < lasts, "no call waited for the hook");
    let sealed = said(&router, operation, |said| said["disposition"] == "applied").await;
    valid::<internal::NodeOperationDisposition>(&sealed);
    assert_eq!(
        sealed["fork_source_sealed"]["artifact"]["artifact_id"],
        body["artifact_id"]
    );
    assert_eq!(asked(&node), 1);
    // Asked again after it, the node replays it.
    let again = call(&router, "POST", &path, Some(CONTROL), &[], Some(body)).await;
    assert_eq!(again.status, StatusCode::ACCEPTED);
    let again = said(&router, operation, |said| said["disposition"] == "applied").await;
    assert_eq!(again["fork_source_sealed"], sealed["fork_source_sealed"]);
    assert_eq!(asked(&node), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fork_source_that_was_refused_says_why_until_nobody_asks() {
    let node = preparing();
    let router = node.router();
    let sandbox = node.create();
    let path = verb(&sandbox.to_string(), "fork-source");
    let is_over = |said: &Value| said["disposition"] == "not_applied";

    // Its guest's hook aborts it.
    node.guest.script.lock().abort_before_checkpoint = vec![sandbox];
    let (body, operation) = source_body(sandbox, None);
    for _ in 0..2 {
        let body = Some(body.clone());
        let taken = call(&router, "POST", &path, Some(CONTROL), &[], body).await;
        assert_eq!(taken.status, StatusCode::ACCEPTED, "{:#}", taken.body);
        let ended = said(&router, operation, is_over).await;
        valid::<internal::NodeOperationDisposition>(&ended);
        assert_eq!(ended["phase"], "failed");
        assert_eq!(ended["error"]["retryable"], false, "{ended:#}");
        assert_eq!(ended["error"]["code"], "lifecycle_conflict", "{ended:#}");
    }
    assert_eq!(asked(&node), 1, "asked once");

    // Nobody waits for it any more: its guest is asked nothing.
    let (body, operation) = source_body(sandbox, Some(1));
    let taken = call(&router, "POST", &path, Some(CONTROL), &[], Some(body)).await;
    assert_eq!(taken.status, StatusCode::ACCEPTED, "{:#}", taken.body);
    let ended = said(&router, operation, is_over).await;
    assert_eq!(ended["error"]["code"], "attempt_expired", "{ended:#}");
    assert_eq!(asked(&node), 1);

    // What can be told at once is the answer of the call, and leaves nothing behind.
    let gone = SandboxId::standalone_create(tenant(), node.tag());
    let (body, operation) = source_body(gone, None);
    let path = verb(&gone.to_string(), "fork-source");
    let refused = call(&router, "POST", &path, Some(CONTROL), &[], Some(body)).await;
    assert_eq!(refused.status, StatusCode::NOT_FOUND, "{:#}", refused.body);
    let path = format!("/internal/v1/operations/{operation}/disposition");
    let unknown = call(&router, "GET", &path, Some(CONTROL), &[], None).await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
}
