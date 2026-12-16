#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The node control routes the engine's newer entry points serve: an archived resume's restore,
//! its fence and its status; a warm take; the publication jobs of a checkpoint the node holds;
//! and the starts a node with no resolver of registered artifacts refuses.

mod support;

use agentrun_identity::{OperationId, SandboxId, SemanticDigest, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::validate::Validated;
use agentrun_node::SnapshotRequest;
use http::StatusCode;
use serde_json::{Value, json};
use support::{CONTROL, TEMPLATE, TestNode, call, tenant};

fn valid<T: Validated>(body: &Value) {
    if let Err(violation) = T::validate(body) {
        panic!("{} breaks its schema: {violation}\n{body:#}", T::NAME);
    }
}

fn verb(sandbox: &SandboxId, action: &str) -> String {
    format!("/internal/v1/sandboxes/{sandbox}:{action}")
}

fn network() -> Value {
    json!({
        "egress_mode": "native",
        "required_capabilities": [],
        "adapter_profile_version": 1,
        "inspection": "packet",
        "policy": {"mandatory_epoch": 0, "restrictions": []}
    })
}

/// A snapshot of a running sandbox of the node: the checkpoint a restore names.
fn snapshot(node: &TestNode) -> agentrun_identity::ArtifactId {
    let sandbox = node.create();
    node.engine()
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
        .unwrap()
        .artifact_id
}

fn sealed(node: &TestNode, artifact: &agentrun_identity::ArtifactId) -> Value {
    json!({
        "kind": "sealed",
        "sealed": {
            "artifact_id": artifact.to_string(),
            "tenant_id": tenant().as_str(),
            "compatibility_fingerprint": "fake",
            "cpu_template": "t2",
            "restore_format": {"family": "firecracker", "revision": 1},
            "agent_wire": "1.0",
            "memory_base": null,
            "boot_fingerprint": SemanticDigest::of_bytes(b"boot").to_string(),
            "origin": {"node_id": "node1", "instance_uid": node.instance().uuid()},
            "operation_id": Uuid::now_v7(),
        },
    })
}

fn restore_body(
    node: &TestNode,
    artifact: &agentrun_identity::ArtifactId,
    tenancy: u64,
    lease_until: i64,
) -> Value {
    let operation = Uuid::now_v7();
    json!({
        "request_id": Uuid::now_v7(),
        "operation_id": operation,
        "operation_digest": SemanticDigest::of_bytes(operation.as_bytes()).to_string(),
        "tenant_id": tenant().as_str(),
        "tenancy": tenancy.to_string(),
        "instance_uid": node.instance().uuid(),
        "execution_id": Uuid::now_v7(),
        "resume_mode": "memory_restore",
        "source": sealed(node, artifact),
        "restore_spec": {
            "template_ref": TEMPLATE,
            "backend": "simulated",
            "cpu_template": "t2",
            "resources": {"vcpus": 1, "mem_mib": 512, "disk_mib": 1024},
            "class": "latency_sensitive",
            "limits": {"disk": null, "egress": null},
            "labels": {"team": "a"},
            "effective_lifecycle": {"ttl_secs": 600, "on_expiry": "kill", "auto_resume": true},
            "effective_network": {
                "egress_mode": "native",
                "policy_digest": SemanticDigest::of_bytes(b"policy").to_string(),
                "required_capabilities": [],
                "adapter_profile_version": 1,
                "inspection": "packet",
                "policy": {"mandatory_epoch": 0, "restrictions": []},
                "binding_revision": 1
            },
            "created_at": 1,
        },
        "remote_memory": ["device"],
        "rootfs": ["assembled"],
        "lease_expires_at": lease_until,
        "expires_at": lease_until + 600_000,
        "network_authority": {"mandatory_epoch": 0},
        "archive_target": "none",
    })
}

fn now_ms() -> i64 {
    i64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn an_archived_resume_restores_at_its_tenancy_and_its_status_and_fence_answer() {
    let node = TestNode::new();
    let router = node.router();
    let artifact = snapshot(&node);
    let sandbox = SandboxId::standalone_create(tenant(), node.tag());
    let body = restore_body(&node, &artifact, 2, now_ms() + 300_000);
    valid::<internal::NodeRestoreRequest>(&body);

    let unknown = call(
        &router,
        "POST",
        &verb(&sandbox, "restore-status"),
        Some(CONTROL),
        &[],
        Some(json!({"tenancy": "2", "operation_id": Uuid::now_v7()})),
    )
    .await;
    assert_eq!(unknown.status, StatusCode::OK, "{:#}", unknown.body);
    assert_eq!(unknown.body["state"], "unknown");

    let restored = call(
        &router,
        "POST",
        &verb(&sandbox, "restore"),
        Some(CONTROL),
        &[],
        Some(body.clone()),
    )
    .await;
    assert_eq!(restored.status, StatusCode::OK, "{:#}", restored.body);
    valid::<internal::NodeResumeReady>(&restored.body);
    assert_eq!(restored.body["tenancy"], "2");

    let status = call(
        &router,
        "POST",
        &verb(&sandbox, "restore-status"),
        Some(CONTROL),
        &[],
        Some(json!({"tenancy": "2", "operation_id": Uuid::now_v7()})),
    )
    .await;
    assert_eq!(status.status, StatusCode::OK, "{:#}", status.body);
    valid::<internal::NodeRestoreStatus>(&status.body);
    assert_eq!(status.body["state"], "running");
    assert!(status.body["ready"].is_object());

    let fence = json!({"tenancy": "2", "operation_id": Uuid::now_v7(), "lease_until": now_ms()});
    let fenced = call(
        &router,
        "POST",
        &verb(&sandbox, "fence-restore"),
        Some(CONTROL),
        &[],
        Some(fence.clone()),
    )
    .await;
    assert_eq!(fenced.status, StatusCode::OK, "{:#}", fenced.body);
    valid::<internal::NodeRestoreFenceAnswer>(&fenced.body);
    assert_eq!(fenced.body["outcome"], "running", "the restore ran already");

    // A sandbox no restore reached is fenced, and a restore at the fenced tenancy is refused.
    let other = SandboxId::standalone_create(tenant(), node.tag());
    let fenced = call(
        &router,
        "POST",
        &verb(&other, "fence-restore"),
        Some(CONTROL),
        &[],
        Some(fence),
    )
    .await;
    assert_eq!(fenced.body["outcome"], "fenced");
    assert!(fenced.body["ready"].is_null());
    let refused = call(
        &router,
        "POST",
        &verb(&other, "restore"),
        Some(CONTROL),
        &[],
        Some(restore_body(&node, &artifact, 2, now_ms() + 300_000)),
    )
    .await;
    assert_ne!(refused.status, StatusCode::OK, "{:#}", refused.body);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restore_at_another_incarnation_or_past_its_lease_is_refused() {
    let node = TestNode::new();
    let router = node.router();
    let artifact = snapshot(&node);
    let sandbox = SandboxId::standalone_create(tenant(), node.tag());
    let mut body = restore_body(&node, &artifact, 1, now_ms() + 300_000);
    body["instance_uid"] = json!(Uuid::now_v7());
    let stale = call(
        &router,
        "POST",
        &verb(&sandbox, "restore"),
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_ne!(stale.status, StatusCode::OK);
    assert!(
        stale.body["message"]
            .as_str()
            .is_some_and(|message| message.contains("another incarnation")),
        "{:#}",
        stale.body
    );
    let past = call(
        &router,
        "POST",
        &verb(&sandbox, "restore"),
        Some(CONTROL),
        &[],
        Some(restore_body(&node, &artifact, 1, now_ms() - 1)),
    )
    .await;
    assert_ne!(past.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_publication_job_starts_answers_and_cancels_at_its_fence() {
    let node = TestNode::new();
    let router = node.router();
    let artifact = snapshot(&node);
    let path = format!("/internal/v1/artifacts/{artifact}/publication");
    let absent = call(&router, "GET", &path, Some(CONTROL), &[], None).await;
    assert_eq!(absent.status, StatusCode::NOT_FOUND);

    let operation = Uuid::now_v7();
    let started = call(
        &router,
        "PUT",
        &path,
        Some(CONTROL),
        &[],
        Some(json!({"operation_id": operation, "fence": 1})),
    )
    .await;
    assert_eq!(started.status, StatusCode::OK, "{:#}", started.body);
    valid::<internal::NodePublicationStatus>(&started.body);
    assert_eq!(started.body["artifact_id"], artifact.to_string());
    assert_eq!(started.body["operation_id"], json!(operation));
    assert_eq!(started.body["phase"], "encoding");

    // A second start joins the job.
    let joined = call(
        &router,
        "PUT",
        &path,
        Some(CONTROL),
        &[],
        Some(json!({"operation_id": Uuid::now_v7(), "fence": 1})),
    )
    .await;
    assert_eq!(joined.body["operation_id"], json!(operation));
    let read = call(&router, "GET", &path, Some(CONTROL), &[], None).await;
    assert_eq!(read.status, StatusCode::OK);
    valid::<internal::NodePublicationStatus>(&read.body);

    let no_fence = call(&router, "DELETE", &path, Some(CONTROL), &[], None).await;
    assert_eq!(no_fence.status, StatusCode::BAD_REQUEST);
    let fence = read.body["fence"].as_u64().unwrap();
    let cancelled = call(
        &router,
        "DELETE",
        &format!("{path}?fence={fence}"),
        Some(CONTROL),
        &[],
        None,
    )
    .await;
    assert_eq!(cancelled.status, StatusCode::OK, "{:#}", cancelled.body);
    assert_eq!(cancelled.body["phase"], "cancelled");
    // An ended job answers as it stands.
    let again = call(
        &router,
        "DELETE",
        &format!("{path}?fence=1"),
        Some(CONTROL),
        &[],
        None,
    )
    .await;
    assert_eq!(again.body["phase"], "cancelled");

    let unknown = agentrun_identity::ArtifactId::new_v7(false, tenant());
    let missing = call(
        &router,
        "PUT",
        &format!("/internal/v1/artifacts/{unknown}/publication"),
        Some(CONTROL),
        &[],
        Some(json!({"operation_id": Uuid::now_v7(), "fence": 1})),
    )
    .await;
    assert_ne!(missing.status, StatusCode::OK, "no checkpoint, no job");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_take_of_a_key_no_stock_holds_answers_no_warm() {
    let node = TestNode::new();
    let router = node.router();
    let body = json!({
        "request_id": Uuid::now_v7(),
        "expected_instance": {"node_id": "node1", "instance_uid": node.instance().uuid()},
        "operation_id": Uuid::now_v7(),
        "tenant_id": tenant().as_str(),
        "key": "python-3.12",
        "resources": {"vcpus": 1, "mem_mib": 512, "disk_mib": 1024},
        "effective_lifecycle": {"ttl_secs": 600, "on_expiry": "kill", "auto_resume": true},
        "network": network(),
        "labels": {},
        "source_policy": null,
        "env": {"A": "1"},
    });
    valid::<internal::NodeTakeRequest>(&body);
    let answer = call(
        &router,
        "POST",
        "/internal/v1/warm:take",
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_eq!(answer.status, StatusCode::OK, "{:#}", answer.body);
    valid::<internal::NodeTakeResponse>(&answer.body);
    assert_eq!(answer.body["outcome"], "no_warm");
}

fn create(node: &TestNode, start: Value) -> Value {
    json!({
        "request_id": Uuid::now_v7(),
        "expected_instance": {"node_id": "node1", "instance_uid": node.instance().uuid()},
        "resources": {"vcpus": 1, "mem_mib": 512, "disk_mib": 1024},
        "workload": {
            "tenant_id": tenant().as_str(),
            "start": start,
            "budget_ms": 5_000,
            "effective_lifecycle": {"ttl_secs": 600, "on_expiry": "kill", "auto_resume": true},
            "network": network(),
            "labels": {},
            "class": "latency_sensitive",
            "limits": {"disk": null, "egress": null},
            "remote_memory": ["device"],
            "rootfs": ["assembled"],
            "archive_target": "none"
        },
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn a_create_binds_its_mounts_and_a_registered_start_needs_a_resolver() {
    let node = TestNode::new();
    let router = node.router();
    // A live mount goes to the engine's mount plane: this node runs none, so it is refused by
    // the engine as infeasible, not by the route as unsupported.
    let mounted = create(
        &node,
        json!({
            "kind": "boot_configured",
            "template_ref": TEMPLATE,
            "mounts": [{
                "name": "data",
                "guest_path": "/data",
                "source": {"kind": "ephemeral", "size_bytes": 67_108_864, "fs": "ext4"},
                "snapshot_policy": "excluded"
            }]
        }),
    );
    let answer = call(
        &router,
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(mounted),
    )
    .await;
    assert_ne!(answer.status, StatusCode::CREATED, "{:#}", answer.body);
    assert_ne!(answer.code(), "invalid_request", "{:#}", answer.body);

    let registered = json!({
        "runtime": {},
        "artifact_id": agentrun_identity::ArtifactId::new_v7(false, tenant()).to_string(),
        "manifest_digest": SemanticDigest::of_bytes(b"manifest").to_string(),
        "origin": "drill",
        "backend": "simulated",
        "startups": [],
        "level": "full",
        "flat_disk": true,
        "flat_memory": true
    });
    let boot = create(
        &node,
        json!({"kind": "boot_registered", "registered": registered}),
    );
    let answer = call(
        &router,
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(boot),
    )
    .await;
    assert_eq!(
        answer.code(),
        "unsupported_combination",
        "{:#}",
        answer.body
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn disposition_answers_the_sandbox_a_take_of_running_stock_took() {
    let node = TestNode::new();
    let router = node.router();
    let key = "local:base:1x512:latency_sensitive:unlimited";
    let stock = agentrun_identity::SandboxId::standalone_create(tenant(), node.tag());
    node.engine()
        .build_warm(agentrun_node::WarmBuildRequest {
            create: node.boot_request(stock),
            key: key.to_owned(),
            network_open: false,
        })
        .unwrap();
    let operation = Uuid::now_v7();
    let body = json!({
        "request_id": Uuid::now_v7(),
        "expected_instance": {"node_id": "node1", "instance_uid": node.instance().uuid()},
        "operation_id": operation,
        "tenant_id": tenant().as_str(),
        "key": key,
        "resources": {"vcpus": 1, "mem_mib": 512, "disk_mib": 1024},
        "effective_lifecycle": {"ttl_secs": 600, "on_expiry": "kill", "auto_resume": true},
        "network": network(),
        "labels": {},
        "source_policy": null,
    });
    let taken = call(
        &router,
        "POST",
        "/internal/v1/warm:take",
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_eq!(taken.status, StatusCode::OK, "{:#}", taken.body);
    assert_eq!(taken.body["outcome"], "taken", "{:#}", taken.body);
    // The take journals nothing: its disposition is read from the row it took.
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
    assert_eq!(disposition.body["disposition"], "applied");
    assert_eq!(disposition.body["sandbox"]["sandbox_id"], stock.to_string());
}
