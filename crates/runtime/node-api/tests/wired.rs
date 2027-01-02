#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The node control routes the engine's newer entry points serve: an archived resume's restore,
//! its fence and its status; a warm take; the publication jobs of a checkpoint the node holds;
//! and the starts a node with no resolver of registered artifacts refuses.

mod support;

use agentrun_identity::{OperationId, SandboxId, SemanticDigest, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::validate::Validated;
use agentrun_launch::Charge;
use agentrun_node::subsystems::StartAssembly as _;
use agentrun_node::{LaneKind, SnapshotRequest};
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
        "virt": "any",
        "remote_memory": ["device"],
        "rootfs": ["assembled"],
        "lease_expires_at": lease_until,
        "expires_at": lease_until + 600_000,
        "network_authority": {"mandatory_epoch": 0},
        "archive_target": "none",
    })
}

/// The start of a fork's child from `artifact` on `node`, a sandbox of its own at each call.
fn child_body(node: &TestNode, artifact: &agentrun_identity::ArtifactId, virt: &str) -> Value {
    let body = restore_body(node, artifact, 1, now_ms());
    let spec = &body["restore_spec"];
    json!({
        "request_id": Uuid::now_v7(),
        "expected_instance": {"node_id": "node1", "instance_uid": node.instance().uuid()},
        "operation_id": Uuid::now_v7(),
        "operation_digest": SemanticDigest::of_bytes(b"fork").to_string(),
        "slot": 3,
        "sandbox_id": SandboxId::standalone_create(tenant(), node.tag()),
        "tenant_id": tenant().as_str(),
        "source": sealed(node, artifact),
        "virt": virt,
        "resources": spec["resources"],
        "class": "latency_sensitive",
        "limits": {"disk": null, "egress": null},
        "effective_lifecycle": spec["effective_lifecycle"],
        "network": {
            "egress_mode": "native",
            "required_capabilities": [],
            "adapter_profile_version": 1,
            "inspection": "packet",
            "policy": {"mandatory_epoch": 0, "restrictions": []},
        },
        "labels": {},
        "remote_memory": ["device"],
        "rootfs": ["assembled"],
        "archive_target": "object_storage",
        "archive_after_secs": 90,
        "replica_period_secs": 60,
        "memory_guard": {"early_kill": false},
        "idle_reclaim": {"after_secs": 60, "min_growth_mib": 32, "max_cpu_millicores": 50},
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
async fn a_moved_run_keeps_its_deadline_and_the_ttl_its_next_run_starts_with() {
    let node = TestNode::new();
    let router = node.router();
    let artifact = snapshot(&node);
    let sandbox = SandboxId::standalone_create(tenant(), node.tag());
    let now = now_ms();
    let mut body = restore_body(&node, &artifact, 1, now + 300_000);
    // A third of its 600 s are left of the run the move stopped.
    let deadline = now + 200_000;
    body["expiry"] = json!("inherited");
    body["expires_at"] = json!(deadline);
    valid::<internal::NodeRestoreRequest>(&body);
    let restored = call(
        &router,
        "POST",
        &verb(&sandbox, "restore"),
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_eq!(restored.status, StatusCode::OK, "{:#}", restored.body);
    assert_eq!(
        restored.body["sandbox"]["effective_lifecycle"]["ttl_secs"], 600,
        "a move changes no lifecycle"
    );
    assert_eq!(
        restored.body["sandbox"]["expires_at"], deadline,
        "the deadline is kept"
    );
    let row = node.engine().get(sandbox).unwrap();
    assert_eq!(
        row.entry().record.created_at_ms,
        1,
        "it is as old as it was"
    );
}

/// A guest whose deadline passed while it moved runs for a moment at its target, where its own
/// lifecycle ends it: no restore begins with a run that is over.
#[tokio::test(flavor = "multi_thread")]
async fn a_moved_run_whose_deadline_passed_on_its_way_ends_at_its_target() {
    let node = TestNode::new();
    let router = node.router();
    let artifact = snapshot(&node);
    let sandbox = SandboxId::standalone_create(tenant(), node.tag());
    let now = now_ms();
    let mut body = restore_body(&node, &artifact, 1, now + 300_000);
    body["expiry"] = json!("inherited");
    body["expires_at"] = json!(now - 5_000);
    let path = verb(&sandbox, "restore");
    let restored = call(&router, "POST", &path, Some(CONTROL), &[], Some(body)).await;
    assert_eq!(restored.status, StatusCode::OK, "{:#}", restored.body);
    let ends = restored.body["sandbox"]["expires_at"].as_i64().unwrap();
    assert!((now + 1_000..=now_ms() + 1_000).contains(&ends), "{ends}");
}

/// What a node says of a restore and of a run it is to give up, as the control plane reads it.
#[tokio::test(flavor = "multi_thread")]
async fn each_state_of_a_restore_and_each_end_of_a_run_has_its_own_word() {
    let node = TestNode::new();
    let router = node.router();
    let artifact = snapshot(&node);
    let ask = async |sandbox: &SandboxId, action: &str, body: Value| {
        let path = verb(sandbox, action);
        let answer = call(&router, "POST", &path, Some(CONTROL), &[], Some(body)).await;
        assert_eq!(answer.status, StatusCode::OK, "{action}: {:#}", answer.body);
        answer.body
    };
    let status = async |sandbox: &SandboxId| {
        let attempt = json!({"tenancy": "2", "operation_id": Uuid::now_v7()});
        let body = ask(sandbox, "restore-status", attempt).await;
        valid::<internal::NodeRestoreStatus>(&body);
        (body["state"].clone(), body["ready"].is_object())
    };
    let fence = async |sandbox: &SandboxId| {
        let fence =
            json!({"tenancy": "2", "operation_id": Uuid::now_v7(), "lease_until": now_ms()});
        let body = ask(sandbox, "fence-restore", fence).await;
        valid::<internal::NodeRestoreFenceAnswer>(&body);
        (body["outcome"].clone(), body["ready"].is_object())
    };
    let discard = async |sandbox: &SandboxId, instance: Uuid, run: &Value| {
        let run = json!({"instance_uid": instance, "tenancy": "2", "execution_id": run});
        let body = ask(sandbox, "discard-superseded-run", run).await;
        valid::<internal::NodeDiscardRunAnswer>(&body);
        body["outcome"].clone()
    };
    let here = node.instance().uuid();

    // A restore whose guest does not answer yet.
    let sandbox = SandboxId::standalone_create(tenant(), node.tag());
    let body = restore_body(&node, &artifact, 2, now_ms() + 300_000);
    let run = body["execution_id"].clone();
    node.host.inject(support::FakeFault::GuestSilent);
    let restore = {
        let (router, path) = (router.clone(), verb(&sandbox, "restore"));
        tokio::spawn(
            async move { call(&router, "POST", &path, Some(CONTROL), &[], Some(body)).await },
        )
    };
    let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while node.host.live_of(sandbox).is_empty() {
        assert!(std::time::Instant::now() < until, "the restore never began");
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    assert_eq!(status(&sandbox).await, (json!("restoring"), false));
    assert_eq!(fence(&sandbox).await, (json!("restoring"), false));
    // Another incarnation's run, or another run of this one, is not the one to give up.
    assert_eq!(discard(&sandbox, Uuid::now_v7(), &run).await, "stale");
    assert_eq!(
        discard(&sandbox, here, &json!(Uuid::now_v7())).await,
        "stale"
    );
    assert_eq!(discard(&sandbox, here, &run).await, "discarded");
    assert_ne!(restore.await.unwrap().status, StatusCode::OK);
    assert_eq!(status(&sandbox).await, (json!("failed"), false));
    assert_eq!(fence(&sandbox).await, (json!("failed"), false));

    // One that ran, and one that this node never had.
    let sandbox = SandboxId::standalone_create(tenant(), node.tag());
    let body = restore_body(&node, &artifact, 2, now_ms() + 300_000);
    ask(&sandbox, "restore", body).await;
    assert_eq!(status(&sandbox).await, (json!("running"), true));
    assert_eq!(fence(&sandbox).await, (json!("running"), true));
    let absent = SandboxId::standalone_create(tenant(), node.tag());
    assert_eq!(discard(&absent, here, &run).await, "already_ended");
    assert_eq!(status(&absent).await, (json!("unknown"), false));
    assert_eq!(fence(&absent).await, (json!("fenced"), false));
}

/// The control plane chooses a node of the tenant's kind; a request that reaches another is
/// refused with nothing written, so the sandbox starts elsewhere under the same tenancy.
#[tokio::test(flavor = "multi_thread")]
async fn a_restore_and_a_fork_s_child_start_on_no_node_of_another_kind() {
    let node = TestNode::new();
    let router = node.router();
    let artifact = snapshot(&node);
    let sandbox = SandboxId::standalone_create(tenant(), node.tag());
    let mut body = restore_body(&node, &artifact, 2, now_ms() + 300_000);
    let restore = |body: &Value| {
        let (path, body) = (verb(&sandbox, "restore"), body.clone());
        let router = &router;
        async move { call(router, "POST", &path, Some(CONTROL), &[], Some(body)).await }
    };
    body["virt"] = json!("pvm");
    let refused = restore(&body).await;
    assert_eq!(refused.status, StatusCode::CONFLICT, "{:#}", refused.body);
    assert_eq!(refused.code(), "unsupported_combination");
    let kinds = refused.body["message"].as_str().unwrap();
    assert!(
        kinds.contains("pvm") && kinds.contains("hardware"),
        "{kinds}"
    );
    let status = json!({"tenancy": "2", "operation_id": Uuid::now_v7()});
    let path = verb(&sandbox, "restore-status");
    let status = call(&router, "POST", &path, Some(CONTROL), &[], Some(status)).await;
    assert_eq!(status.body["state"], "unknown");

    let child = |virt: &str| child_body(&node, &artifact, virt);
    for (virt, outcome) in [("pvm", "rejected"), ("hardware", "ready"), ("any", "ready")] {
        let path = "/internal/v1/sandboxes:materialize";
        let answer = call(&router, "POST", path, Some(CONTROL), &[], Some(child(virt))).await;
        assert_eq!(answer.status, StatusCode::OK, "{:#}", answer.body);
        valid::<internal::NodeMaterializeResult>(&answer.body);
        assert_eq!(answer.body["outcome"], outcome, "{:#}", answer.body);
        assert_eq!(answer.body["slot"], 3);
        if outcome == "ready" {
            // The child is protected and archived as the tenant's policy says of every sandbox.
            let child = answer.body["sandbox"]["sandbox_id"].as_str().unwrap();
            let row = node.engine().get(SandboxId::parse(child).unwrap()).unwrap();
            let record = &row.entry().record;
            assert_eq!(record.replica_period_secs, Some(60));
            assert_eq!(record.archive_after_secs, Some(90));
            assert_eq!(record.archive_target.as_deref(), Some("object_storage"));
            // Its guest is guarded and rests as its parent's.
            assert_eq!(record.early_kill, Some(false));
            let rests = record.idle_reclaim.map(|ask| ask.after_secs());
            assert_eq!(rests, Some(60));
        }
    }
    // Asked for again, a child that ended says so, and its coordinator waits for it no longer.
    let ended = child("any");
    let path = "/internal/v1/sandboxes:materialize";
    let materialize = async || {
        let body = Some(ended.clone());
        call(&router, "POST", path, Some(CONTROL), &[], body).await
    };
    let ready = materialize().await;
    assert_eq!(ready.body["outcome"], "ready", "{:#}", ready.body);
    let id = SandboxId::parse(ended["sandbox_id"].as_str().unwrap()).unwrap();
    let operation = OperationId::from_uuid(Uuid::now_v7());
    let kill = agentrun_node::Mutation {
        operation_id: operation,
        digest: SemanticDigest::of_bytes(b"kill"),
        run: None,
    };
    node.engine().kill(id, kill).unwrap();
    let gone = materialize().await;
    assert_eq!(gone.status, StatusCode::OK, "{:#}", gone.body);
    assert_eq!(gone.body["outcome"], "rejected");
    assert_eq!(gone.body["error"]["code"], "gone", "{:#}", gone.body);

    body["virt"] = json!("hardware");
    let restored = restore(&body).await;
    assert_eq!(restored.status, StatusCode::OK, "{:#}", restored.body);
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
    assert_eq!(restored.body["sandbox"]["tenancy"], "2");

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

/// The cell's side of a start's policy reads: it keeps one content, and records what was asked.
#[derive(Debug)]
struct Contents {
    catalog: agentrun_node::policies::PolicyCatalog,
    kept: internal::NetworkPolicyDocument,
    asked: parking_lot::Mutex<Vec<String>>,
}

impl agentrun_node_api::PolicySync for Contents {
    fn sync<'a>(
        &'a self,
        _place: &'a agentrun_node::policies::SyncPlace,
        _tenant: agentrun_identity::TenantId,
        _required: Vec<internal::NetworkPolicyReference>,
        _deadline: tokio::time::Instant,
    ) -> agentrun_node_api::PolicyRead<'a> {
        Box::pin(async { Err("no version is asked here".to_owned().into()) })
    }

    fn content<'a>(
        &'a self,
        _tenant: agentrun_identity::TenantId,
        digest: &'a str,
        _deadline: tokio::time::Instant,
    ) -> agentrun_node_api::PolicyRead<'a> {
        Box::pin(async move {
            self.asked.lock().push(digest.to_owned());
            self.catalog
                .insert_document(digest, &self.kept)
                .map(drop)
                .map_err(|error| error.to_string().into())
        })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restore_binds_the_network_its_checkpoint_s_run_was_bound_to() {
    let catalog = agentrun_node::policies::PolicyCatalog::in_memory();
    let kept: internal::NetworkPolicyDocument = serde_json::from_value(json!({
        "allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": ["10.0.0.0/8"]}]},
        "deny": []
    }))
    .unwrap();
    let inline = agentrun_node::policies::canonical(&kept)
        .unwrap()
        .digest()
        .to_string();
    let cell = std::sync::Arc::new(Contents {
        catalog: catalog.clone(),
        kept,
        asked: parking_lot::Mutex::default(),
    });
    let (held, sync) = (catalog.clone(), std::sync::Arc::clone(&cell));
    let node = TestNode::build(
        move |engine, api| {
            engine.max_network_slots = 64;
            engine.ceiling = Charge::new(64, 1_000_000, 10_000_000, 100_000_000, 64);
            api.native_network = true;
            api.policies = Some(held);
            api.policy_sync = Some(sync);
        },
        true,
    );
    let router = node.router();
    let artifact = snapshot(&node);
    let restore = |inline_digest: &str| {
        let sandbox = SandboxId::standalone_create(tenant(), node.tag());
        let mut body = restore_body(&node, &artifact, 2, now_ms() + 300_000);
        body["restore_spec"]["effective_network"]["policy"]["inline_digest"] = json!(inline_digest);
        let router = &router;
        async move {
            call(
                router,
                "POST",
                &verb(&sandbox, "restore"),
                Some(CONTROL),
                &[],
                Some(body),
            )
            .await
        }
    };

    // Another node captured the checkpoint: its inline policy is read from the cell, and the
    // run is bound under it.
    let restored = restore(&inline).await;
    assert_eq!(restored.status, StatusCode::OK, "{:#}", restored.body);
    valid::<internal::NodeResumeReady>(&restored.body);
    let network = &restored.body["sandbox"]["effective_network"];
    assert_eq!(network["policy"]["inline_digest"], json!(inline));
    let bound = catalog
        .binding(network["policy_digest"].as_str().unwrap())
        .expect("the run is bound in the node's catalog");
    assert_eq!(bound.restrictions.len(), 1);
    assert_eq!(*cell.asked.lock(), vec![inline.clone()]);

    // Held here now, it is not read again.
    let again = restore(&inline).await;
    assert_eq!(again.status, StatusCode::OK, "{:#}", again.body);
    assert_eq!(cell.asked.lock().len(), 1);

    // A policy nobody holds refuses the restore: a guest never runs without its policy.
    let lost = restore(&format!("sha256:{}", "ab".repeat(32))).await;
    assert_eq!(
        lost.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{:#}",
        lost.body
    );
}

/// A resolver whose one checkpoint carries `policy`, and whose origin holds nothing else of it.
#[derive(Debug)]
struct Carrying {
    policy: Vec<u8>,
    read: parking_lot::Mutex<Vec<String>>,
}

impl agentrun_node_api::ArtifactResolver for Carrying {
    fn checkpoint(
        &self,
        _descriptor: &internal::AuthorizedArtifactDescriptor,
        _sandbox: SandboxId,
        _mode: internal::ResumeMode,
        _deadline_unix_ms: u64,
    ) -> Result<
        (
            agentrun_node::RemoteCheckpoint,
            Vec<agentrun_node::RemoteDisk>,
        ),
        agentrun_error::BoxError,
    > {
        Err(agentrun_error::BoxError::new(
            agentrun_node::EngineError::RemoteRefused {
                what: "a closure's read".to_owned(),
                reason: "the origin holds no file of it".to_owned(),
                retryable: false,
                location: snafu::location!(),
            },
        ))
    }

    fn network_policy(
        &self,
        descriptor: &internal::AuthorizedArtifactDescriptor,
        _sandbox: SandboxId,
        deadline_unix_ms: u64,
    ) -> Result<Option<Vec<u8>>, agentrun_error::BoxError> {
        assert!(deadline_unix_ms > 0);
        let ready = descriptor.ready.as_ref().unwrap();
        self.read.lock().push(ready.artifact_id.clone());
        Ok(Some(self.policy.clone()))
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
async fn a_restore_takes_its_inline_policy_of_the_checkpoint_and_asks_no_cell() {
    let inline = |cidr: &str| {
        let document: internal::NetworkPolicyDocument = serde_json::from_value(json!({
            "allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": [cidr]}]},
            "deny": []
        }))
        .unwrap();
        let policy = agentrun_node::policies::canonical(&document).unwrap();
        let bytes = policy.canonical_bytes().as_bytes().to_vec();
        (document, policy.digest().to_string(), bytes)
    };
    let (_, held, held_bytes) = inline("10.0.0.0/8");
    let (_, published, published_bytes) = inline("10.1.0.0/16");
    let (kept, known, _) = inline("10.2.0.0/16");
    let catalog = agentrun_node::policies::PolicyCatalog::in_memory();
    let cell = std::sync::Arc::new(Contents {
        catalog: catalog.clone(),
        kept,
        asked: parking_lot::Mutex::default(),
    });
    let resolver = std::sync::Arc::new(Carrying {
        policy: published_bytes,
        read: parking_lot::Mutex::default(),
    });
    let (policies, sync) = (catalog.clone(), std::sync::Arc::clone(&cell));
    let resolves = std::sync::Arc::clone(&resolver);
    let node = TestNode::build(
        move |engine, api| {
            engine.max_network_slots = 64;
            engine.ceiling = Charge::new(64, 1_000_000, 10_000_000, 100_000_000, 64);
            api.native_network = true;
            api.policies = Some(policies);
            api.policy_sync = Some(sync);
            api.resolver = Some(resolves);
        },
        true,
    );
    let router = node.router();
    let artifact = snapshot(&node);
    let directory = (node.engine().checkpoint_record(&artifact).unwrap()).directory;
    let carried = std::path::Path::new(&directory).join("network-policy");
    std::fs::write(&carried, held_bytes).unwrap();
    let restore = |inline_digest: &str, source: Option<Value>| {
        let sandbox = SandboxId::standalone_create(tenant(), node.tag());
        let mut body = restore_body(&node, &artifact, 2, now_ms() + 300_000);
        body["restore_spec"]["effective_network"]["policy"]["inline_digest"] = json!(inline_digest);
        if let Some(source) = source {
            body["source"] = source;
        }
        let (router, path) = (&router, verb(&sandbox, "restore"));
        async move { call(router, "POST", &path, Some(CONTROL), &[], Some(body)).await }
    };

    // The node holds the checkpoint: its own files give the policy.
    let restored = restore(&held, None).await;
    assert_eq!(restored.status, StatusCode::OK, "{:#}", restored.body);
    let network = &restored.body["sandbox"]["effective_network"];
    assert_eq!(network["policy"]["inline_digest"], json!(held));
    assert!(catalog.content_of(&held).is_some());

    // It does not: the publication gives it, before anything else of the closure is read.
    let elsewhere = "art1-t0a1b2c3-0123456789abcdef0123456789abcdef";
    let ready = json!({
        "kind": "ready",
        "ready": {
            "artifact_id": elsewhere,
            "kind": "snapshot",
            "manifest_digest": format!("sha256:{}", "a".repeat(64)),
            "tenant_id": tenant().as_str(),
            "compatibility_fingerprint": "f",
            "cpu_template": "t2",
            "agent_wire": "1.0",
            "restore_format": {"family": "firecracker", "revision": 1},
            "boot_fingerprint": format!("sha256:{}", "b".repeat(64)),
            "ready_revision": 1,
            "object_url": "origin://o/roots/sha256:00.01",
            "object_access_expires_at": 0,
        },
    });
    let unread = restore(&published, Some(ready)).await;
    assert_ne!(unread.status, StatusCode::OK, "{:#}", unread.body);
    assert!(catalog.content_of(&published).is_some());
    assert_eq!(*resolver.read.lock(), vec![elsewhere.to_owned()]);
    assert!(cell.asked.lock().is_empty(), "{:?}", cell.asked.lock());

    // A file of another policy is not taken for the one that is named: the cell has that.
    let restored = restore(&known, None).await;
    assert_eq!(restored.status, StatusCode::OK, "{:#}", restored.body);
    assert_eq!(*cell.asked.lock(), vec![known]);
}

/// The cell's side of a start's policy reads: it has one version of the policy `web`, which it
/// says is revoked where `revoked` is set, and counts what was asked.
#[derive(Debug)]
struct OneVersion {
    catalog: agentrun_node::policies::PolicyCatalog,
    revoked: std::sync::atomic::AtomicBool,
    asked: std::sync::atomic::AtomicUsize,
}

const CEILING: &str = "10.1.0.0/16";

impl OneVersion {
    fn document() -> Value {
        json!({
            "allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": [CEILING]}]},
            "deny": []
        })
    }

    fn pin(version: &str) -> Value {
        let document = serde_json::from_value(Self::document()).unwrap();
        let canonical = agentrun_node::policies::canonical(&document).unwrap();
        json!({
            "reference": {"policy_id": "web", "version": version},
            "content_digest": canonical.digest().to_string(),
        })
    }

    fn answer(&self, required: &[internal::NetworkPolicyReference]) {
        let request = self.catalog.sync_request(&tenant(), required);
        let after = request.cursor.as_ref().map_or(1, |cursor| cursor.after + 1);
        let revoked = self.revoked.load(std::sync::atomic::Ordering::Relaxed);
        let epoch = Uuid::from_bytes([7; 16]);
        let held = required.iter().filter(|named| named.version == "top");
        let metadata = |named: &internal::NetworkPolicyReference| {
            let mut metadata = Self::pin(&named.version);
            metadata["tenant_id"] = json!(tenant().as_str());
            metadata["state"] = json!(if revoked { "revoked" } else { "active" });
            metadata["revision"] = json!(after);
            metadata["catalog_epoch"] = json!(epoch);
            metadata
        };
        let answer = json!({
            "catalog": {
                "cursor": {
                    "tenant_id": tenant().as_str(), "epoch": epoch, "mode": "changes",
                    "after": after, "watermark": after,
                },
                "has_more": false,
                "reset": request.cursor.is_none(),
                "changes": [],
                "required": held.map(|named| json!({
                    "metadata": metadata(named), "document": Self::document(),
                })).collect::<Vec<_>>(),
                "missing": [],
            },
            "mandatory_epoch": 1,
            "revoked": false,
        });
        let answer = serde_json::from_value(answer).unwrap();
        self.catalog
            .apply_sync(&tenant(), &request, &answer)
            .unwrap();
    }
}

impl agentrun_node_api::PolicySync for OneVersion {
    fn sync<'a>(
        &'a self,
        _place: &'a agentrun_node::policies::SyncPlace,
        _tenant: agentrun_identity::TenantId,
        required: Vec<internal::NetworkPolicyReference>,
        _deadline: tokio::time::Instant,
    ) -> agentrun_node_api::PolicyRead<'a> {
        Box::pin(async move {
            self.asked
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            self.answer(&required);
            Ok(())
        })
    }

    fn content<'a>(
        &'a self,
        _tenant: agentrun_identity::TenantId,
        _digest: &'a str,
        _deadline: tokio::time::Instant,
    ) -> agentrun_node_api::PolicyRead<'a> {
        Box::pin(async { Err("no content is asked here".to_owned().into()) })
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_resume_is_bound_under_the_ceiling_its_tenant_has_now() {
    use std::sync::atomic::Ordering;
    let catalog = agentrun_node::policies::PolicyCatalog::in_memory();
    let cell = std::sync::Arc::new(OneVersion {
        catalog: catalog.clone(),
        revoked: false.into(),
        asked: 0.into(),
    });
    let (held, sync) = (catalog.clone(), std::sync::Arc::clone(&cell));
    let node = TestNode::build(
        move |engine, api| {
            engine.max_network_slots = 64;
            engine.ceiling = Charge::new(64, 1_000_000, 10_000_000, 100_000_000, 64);
            api.native_network = true;
            api.policies = Some(held);
            api.policy_sync = Some(sync);
        },
        true,
    );
    let router = node.router();
    let artifact = snapshot(&node);
    let sandbox = SandboxId::standalone_create(tenant(), node.tag());
    let restore = |sandbox: SandboxId, authority: Value| {
        let mut body = restore_body(&node, &artifact, 1, now_ms() + 300_000);
        body["network_authority"] = authority;
        let router = &router;
        async move {
            let path = verb(&sandbox, "restore");
            call(router, "POST", &path, Some(CONTROL), &[], Some(body)).await
        }
    };
    let pause = || {
        let pause = agentrun_node::PauseRequest {
            mutation: agentrun_node::Mutation {
                operation_id: OperationId::from_uuid(Uuid::now_v7()),
                digest: SemanticDigest::of_bytes(b"pause"),
                run: None,
            },
            filesystem_only: false,
            drop_page_cache: false,
            hook_timeout_ms: None,
            archived: false,
        };
        node.engine().pause(sandbox, pause).unwrap();
    };
    let resume = |authority: Value| {
        let body = json!({
            "request_id": Uuid::now_v7(),
            "operation_id": Uuid::now_v7(),
            "operation_digest": SemanticDigest::of_bytes(b"resume").to_string(),
            "tenant_id": tenant().as_str(),
            "remote_memory": ["device"],
            "rootfs": ["assembled"],
            "network_authority": authority,
        });
        let router = &router;
        async move {
            let path = verb(&sandbox, "resume");
            call(router, "POST", &path, Some(CONTROL), &[], Some(body)).await
        }
    };
    let under = |version: &str| json!({"mandatory_epoch": 1, "ceiling": OneVersion::pin(version)});

    let first = restore(sandbox, json!({"mandatory_epoch": 0})).await;
    assert_eq!(first.status, StatusCode::OK, "{:#}", first.body);
    let before = first.body["sandbox"]["effective_network"].clone();
    pause();
    // The same authority binds nothing again and asks the cell nothing.
    let same = resume(json!({"mandatory_epoch": 0})).await;
    assert_eq!(same.status, StatusCode::OK, "{:#}", same.body);
    assert_eq!(same.body["sandbox"]["effective_network"], before);
    assert_eq!(cell.asked.load(Ordering::Relaxed), 0);
    pause();
    // A ceiling the cell does not have leaves the sandbox paused.
    let unknown = resume(under("other")).await;
    assert_eq!(unknown.code(), "owner_unavailable", "{:#}", unknown.body);
    let message = unknown.body["message"].as_str().unwrap();
    assert!(message.contains("web@other"), "{message}");
    // The ceiling the tenant has now: its version is read from the cell.
    let resumed = resume(under("top")).await;
    assert_eq!(resumed.status, StatusCode::OK, "{:#}", resumed.body);
    valid::<internal::NodeResumeReady>(&resumed.body);
    let network = &resumed.body["sandbox"]["effective_network"];
    assert_eq!(network["policy"]["ceiling"], OneVersion::pin("top"));
    assert_eq!(network["policy"]["mandatory_epoch"], 1);
    assert_eq!(network["binding_revision"], 2);
    assert_ne!(network["policy_digest"], before["policy_digest"]);
    assert_eq!(cell.asked.load(Ordering::Relaxed), 2);

    // A restore under a version that was revoked meanwhile brings the sandbox back, its network
    // closed. The first one hears of it from the cell, and the next asks it no more.
    cell.revoked.store(true, Ordering::Relaxed);
    cell.answer(&[internal::NetworkPolicyReference {
        policy_id: "web".to_owned(),
        version: "top".to_owned(),
    }]);
    let moved = SandboxId::standalone_create(tenant(), node.tag());
    let closed = restore(moved, under("top")).await;
    assert_eq!(closed.status, StatusCode::OK, "{:#}", closed.body);
    assert_eq!(closed.body["sandbox"]["state"], "running");
    assert_eq!(cell.asked.load(Ordering::Relaxed), 2);
    let view = node.engine().network_binding(moved).unwrap();
    assert_eq!(view.active_revision, None);
    assert!(view.failure.unwrap().contains("web@top is revoked"));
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

/// A child on another node reads from its first read where this names the node: discovery names it
/// seconds later, when a small checkpoint is read.
#[tokio::test(flavor = "multi_thread")]
async fn a_publication_names_the_node_that_holds_it_where_it_serves_peers() {
    let endpoint = internal::NodePeerEndpoint {
        endpoint_id: "ab".repeat(32),
        direct_addresses: vec!["192.0.2.7:7446".to_owned()],
    };
    for stated in [Some(endpoint.clone()), None] {
        let states = stated.clone();
        let node = TestNode::build(
            |_, api| {
                api.peer_endpoint =
                    agentrun_node_api::PeerEndpointSource::new(move || states.clone());
            },
            true,
        );
        let artifact = snapshot(&node);
        let path = format!("/internal/v1/artifacts/{artifact}/publication");
        let order = json!({"operation_id": Uuid::now_v7(), "fence": 1});
        for (method, body) in [("PUT", Some(order)), ("GET", None)] {
            let answer = call(&node.router(), method, &path, Some(CONTROL), &[], body).await;
            assert_eq!(answer.status, StatusCode::OK, "{:#}", answer.body);
            valid::<internal::NodePublicationStatus>(&answer.body);
            let status: internal::NodePublicationStatus =
                serde_json::from_value(answer.body).unwrap();
            let named = status.holder.map(|holder| {
                assert_eq!(holder.instance.node_id, "node1");
                assert_eq!(
                    holder.instance.instance_uid,
                    node.api.engine().identity().instance().uuid()
                );
                (holder.endpoint_id, holder.direct_addresses)
            });
            let expected = stated.clone().map(|e| (e.endpoint_id, e.direct_addresses));
            assert_eq!(named, expected);
        }
    }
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
    // One that is not published has nothing to be ready.
    let ready = json!({"operation_id": operation, "fence": 1, "ready": true});
    let early = call(&router, "PUT", &path, Some(CONTROL), &[], Some(ready)).await;
    assert_eq!(early.status, StatusCode::BAD_REQUEST, "{:#}", early.body);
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
    let untold = call(
        &router,
        "PUT",
        &format!("/internal/v1/artifacts/{unknown}/publication"),
        Some(CONTROL),
        &[],
        Some(json!({"operation_id": Uuid::now_v7(), "fence": 1, "ready": true})),
    )
    .await;
    assert_eq!(untold.status, StatusCode::NOT_FOUND, "no job is made");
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

/// The node holds a template whose release is retired, and its pool let the pinned tools image
/// go: a boot holds the file before any VMM starts, and one that cannot hold it starts none.
#[tokio::test(flavor = "multi_thread")]
async fn a_boot_of_a_held_template_starts_only_over_the_tools_file_it_pins() {
    let node = TestNode::new();
    let router = node.router();
    let artifact = agentrun_identity::ArtifactId::new_v7(false, tenant()).to_string();
    let mut template = node.assembly.resolve_template(TEMPLATE).unwrap();
    template.reference = artifact.clone();
    node.assembly.install_pulled(&template, None, None).unwrap();
    let tools = b"a retired release's tools image";
    let digest = agentrun_identity::ObjectDigest::of_bytes(tools).to_string();
    let start = |warm: Option<Value>| {
        let mut start = json!({
            "kind": "boot_registered",
            "registered": {
                "artifact_id": artifact,
                "manifest_digest": SemanticDigest::of_bytes(b"manifest").to_string(),
                "origin": "drill",
                "backend": "simulated",
                "startups": [],
                "level": "full",
                "flat_disk": true,
                "flat_memory": true,
                "tools": {
                    "system": "linux",
                    "architecture": "x86_64",
                    "flavor": "plain",
                    "digest": digest,
                    "size_bytes": tools.len(),
                    "format": "tools-erofs",
                    "agent_wire": "1.0",
                },
            },
        });
        if let Some(warm) = warm {
            start["warm"] = warm;
        }
        create(&node, start)
    };
    let stock = json!({"key": "boot:registered", "network_open": true});
    for body in [start(None), start(Some(stock.clone()))] {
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
        assert!(node.host.live().is_empty(), "no VMM started");
    }

    let pool = node.dir.path().join("tools");
    std::fs::create_dir_all(&pool).unwrap();
    let hex = digest.strip_prefix("sha256:").unwrap();
    std::fs::write(pool.join(format!("{hex}.img")), tools).unwrap();
    for body in [start(None), start(Some(stock))] {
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
    }
}

/// The node's record of a sandbox states the recording its create asked for: an archive carries
/// that record to the node its resume picks, whose run is recorded as the one before was.
#[tokio::test(flavor = "multi_thread")]
async fn a_recording_a_create_asked_for_outlives_an_archived_resume() {
    let node = TestNode::new();
    let router = node.router();
    let mut body = create(
        &node,
        json!({"kind": "boot_configured", "template_ref": TEMPLATE}),
    );
    let quiet = call(
        &router,
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(body.clone()),
    )
    .await;
    assert_eq!(quiet.status, StatusCode::CREATED, "{:#}", quiet.body);
    assert!(quiet.body["sandbox"].get("diagnostics").is_none());

    let asked = json!({"enabled": true, "period_secs": 1, "watermark_percent": 0});
    body["request_id"] = json!(Uuid::now_v7());
    body["workload"]["diagnostics"] = asked;
    let created = call(
        &router,
        "POST",
        "/internal/v1/sandboxes",
        Some(CONTROL),
        &[],
        Some(body),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{:#}", created.body);
    valid::<internal::NodeCreateResponse>(&created.body);
    let kept = json!({
        "enabled": true,
        "period_secs": 1,
        "watermark_percent": 0,
        "include_cmdline": false,
    });
    assert_eq!(created.body["sandbox"]["diagnostics"], kept);

    let artifact = snapshot(&node);
    let sandbox = SandboxId::standalone_create(tenant(), node.tag());
    let mut restore = restore_body(&node, &artifact, 2, now_ms() + 300_000);
    restore["restore_spec"]["diagnostics"] = created.body["sandbox"]["diagnostics"].clone();
    let daemon = json!({"user": "user", "cwd": "/home/user"});
    restore["restore_spec"]["envd"] = daemon.clone();
    valid::<internal::NodeRestoreRequest>(&restore);
    let restored = call(
        &router,
        "POST",
        &verb(&sandbox, "restore"),
        Some(CONTROL),
        &[],
        Some(restore),
    )
    .await;
    assert_eq!(restored.status, StatusCode::OK, "{:#}", restored.body);
    // Its SDK daemon is one the restored run says it has, as the next archive will.
    assert_eq!(restored.body["sandbox"]["envd"], daemon);
    assert!(created.body["sandbox"].get("envd").is_none());
    // The restored run is one the node records, and its own archive carries the recording on.
    let row = node.engine().get(sandbox).unwrap();
    assert_eq!(
        agentrun_node::row_diagnostics(row.entry()),
        Some(agentrun_node::DiagnosticsAsk {
            period_secs: Some(1),
            top_n: None,
            watermark_percent: Some(0),
            include_cmdline: false,
        })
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

/// What the node reaches, as a test says.
#[derive(Debug, Default)]
struct Reach(parking_lot::Mutex<Vec<internal::NodeNetworkRequirement>>);

impl agentrun_node_api::NetworkReach for Reach {
    fn reached(&self) -> Vec<internal::NodeNetworkRequirement> {
        self.0.lock().clone()
    }
}

/// The cell chose the node by what it stated last: what it reaches now decides, and a take that
/// was answered with a sandbox answers it again whatever the node reaches since.
#[tokio::test(flavor = "multi_thread")]
async fn a_take_whose_network_the_node_does_not_reach_now_finds_no_stock() {
    use internal::NodeNetworkRequirement::{EgressConnectV4, EgressConnectV6};
    let reach = std::sync::Arc::new(Reach::default());
    let of_node = std::sync::Arc::clone(&reach);
    let node = TestNode::build(
        |_, settings| {
            settings.native_network = true;
            settings.network_reach = Some(of_node);
        },
        true,
    );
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
    let mut asked = network();
    asked["required_capabilities"] = json!(["egress_connect_v6"]);
    let operation = Uuid::now_v7();
    for (reached, outcome) in [
        (vec![], "no_warm"),
        (vec![EgressConnectV4], "no_warm"),
        (vec![EgressConnectV4, EgressConnectV6], "taken"),
        (vec![], "taken"),
    ] {
        *reach.0.lock() = reached;
        let body = json!({
            "request_id": Uuid::now_v7(),
            "expected_instance": {"node_id": "node1", "instance_uid": node.instance().uuid()},
            "operation_id": operation,
            "tenant_id": tenant().as_str(),
            "key": key,
            "resources": {"vcpus": 1, "mem_mib": 512, "disk_mib": 1024},
            "effective_lifecycle": {"ttl_secs": 600, "on_expiry": "kill", "auto_resume": true},
            "network": asked,
            "labels": {},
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
        assert_eq!(answer.body["outcome"], outcome, "{:#}", answer.body);
        if outcome == "taken" {
            let taken = &answer.body["sandbox"]["sandbox_id"];
            assert_eq!(*taken, stock.to_string());
        }
    }
}

/// A node whose restore gate has `places` and whose starts lane has one.
fn narrow(places: u64) -> TestNode {
    let tune = |settings: &mut agentrun_node::EngineSettings, _: &mut _| {
        settings.max_concurrent_restores = places;
        settings.lanes.starts = 1;
    };
    TestNode::build(tune, true)
}

/// Waits until `holds`.
async fn until(what: &str, holds: impl Fn() -> bool) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !holds() {
        assert!(std::time::Instant::now() < end, "{what}");
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_restore_past_the_gate_is_refused_while_the_ones_before_it_wait_for_the_lane() {
    let node = narrow(2);
    let router = node.router();
    let artifact = snapshot(&node);
    // One start holds the lane.
    let engine = node.engine().clone();
    let (over, ends) = std::sync::mpsc::channel::<()>();
    let start = tokio::spawn(async move {
        let lanes = engine.lanes();
        lanes
            .run(LaneKind::Starts, move || ends.recv().is_ok())
            .await
    });
    let engine = node.engine();
    let lane = engine.lanes().lane(LaneKind::Starts);
    until("the lane is taken", || lane.busy() == 1).await;
    let restore = |sandbox: SandboxId| {
        let body = restore_body(&node, &artifact, 2, now_ms() + 300_000);
        let router = router.clone();
        let path = verb(&sandbox, "restore");
        async move { call(&router, "POST", &path, Some(CONTROL), &[], Some(body)).await }
    };
    let sandbox = || SandboxId::standalone_create(tenant(), node.tag());
    let waiting = [(); 2].map(|()| tokio::spawn(restore(sandbox())));
    until("both have a place", || engine.restores_held() == 2).await;

    let third = sandbox();
    let asked = std::time::Instant::now();
    let refused = restore(third).await;
    assert!(asked.elapsed() < std::time::Duration::from_secs(5));
    assert_eq!(refused.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(refused.code(), "capacity_unavailable", "{:#}", refused.body);
    assert!(engine.get(third).is_err(), "nothing was written");

    over.send(()).unwrap();
    assert!(start.await.unwrap().unwrap());
    for restored in waiting {
        let restored = restored.await.unwrap();
        assert_eq!(restored.status, StatusCode::OK, "{:#}", restored.body);
    }
    assert_eq!(engine.restores_held(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fork_s_child_waits_for_the_gate_beside_the_lane() {
    let node = narrow(1);
    let router = node.router();
    let artifact = snapshot(&node);
    let engine = node.engine();
    let held = engine.hold_restore().unwrap();
    let child = || {
        let body = child_body(&node, &artifact, "any");
        let router = router.clone();
        tokio::spawn(async move {
            let path = "/internal/v1/sandboxes:materialize";
            call(&router, "POST", path, Some(CONTROL), &[], Some(body)).await
        })
    };
    let first = child();
    until("the first waits", || engine.restores_waiting() == 1).await;
    let gone = child();
    until("the second waits", || engine.restores_waiting() == 2).await;
    // The lane's one place is free for a start that needs none of the gate's.
    assert_eq!(engine.lanes().lane(LaneKind::Starts).busy(), 0);
    let starter = engine.clone();
    let boot = node.boot_request(SandboxId::standalone_create(tenant(), node.tag()));
    let started = (engine.lanes())
        .run(LaneKind::Starts, move || starter.create(boot).is_ok())
        .await;
    assert!(started.unwrap());
    // A child whose coordinator went away leaves its place in the queue.
    gone.abort();
    assert!(gone.await.is_err());
    until("the second is gone", || engine.restores_waiting() == 1).await;
    drop(held);
    let ready = first.await.unwrap();
    assert_eq!(ready.body["outcome"], "ready", "{:#}", ready.body);
    until("its place is free", || engine.restores_held() == 0).await;
}
