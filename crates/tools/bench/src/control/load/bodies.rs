//! The requests of the bench, as a node, an API server or the collector sends them.

use agentrun_cp_store::logic::artifacts;
use agentrun_identity::{ArtifactId, OperationId, SandboxId, Uuid};
use agentrun_internal_api::models::{
    AnchorCommand, ArtifactManifest, NodeInstanceKey, NodeRecord, OperationCreateRequest,
    StoreArchiveCommit, StoreTemplateRegistration, ToolsReleaseStage,
};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use snafu::ResultExt as _;

use crate::error::{JsonSnafu, Result, part};

/// How long a deadline of the bench lies ahead: longer than a run.
const AHEAD_MS: i64 = 86_400_000;

fn typed<T: DeserializeOwned>(what: &'static str, body: Value) -> Result<T> {
    serde_json::from_value(body).context(JsonSnafu { what })
}

/// 64 hex digits of `seed`'s digest.
fn hex_of(seed: &str) -> String {
    hex::encode(Sha256::digest(seed))
}

/// The name of the object made from `seed`.
pub fn object(seed: &str) -> String {
    format!("sha256:{}", hex_of(seed))
}

/// The copy that is uploaded of the object `name`.
pub fn copy(name: &str) -> String {
    let hex = hex_of(name);
    format!("01900000{}7{}8{}", &hex[..4], &hex[4..7], &hex[7..22])
}

fn node(instance: &NodeInstanceKey) -> Value {
    json!({"node_id": instance.node_id, "instance_uid": instance.instance_uid.to_string()})
}

pub fn node_record(instance: &NodeInstanceKey, tag: &str) -> Result<NodeRecord> {
    let host = format!("https://{}.cell", instance.node_id);
    typed(
        "a node's record",
        json!({
            "instance": node(instance), "node_tag": tag,
            "control_address": format!("{host}:7001"),
            "data_plane_address": format!("{host}:7002"), "fact_address": null,
            "admitted": true, "beat_interval_secs": 5, "updated_at": 0,
            "catalog": {"revision": 1, "descriptors": ["cpu_millis"]}, "capabilities": [],
            "allocatable": {"cpu_millis": 8000},
            "network": {
                "egress_connect_v4": true, "egress_connect_v6": false, "nat64": false,
                "native_guest_families": ["ipv4"], "dns": true, "mtu": 1500,
                "probe_generation": 1, "observed_at": 0, "valid_until": 0
            },
            "cpu": {
                "vendor": "bench", "family": "6", "model": "1", "current_template": "t1",
                "qualified_templates": ["t1"]
            },
            "restore_format": null, "remote_memory": [], "rootfs": []
        }),
    )
}

/// The pause of `sandbox`, whose archive settles it.
pub fn pause(tenant: &str, sandbox: &str, id: Uuid, now: i64) -> Result<OperationCreateRequest> {
    typed(
        "a pause",
        json!({
            "operation_id": id.to_string(), "tenant_id": tenant,
            "idempotency_key": id.to_string(), "request_digest": object("pause"),
            "sandbox_id": sandbox, "kind": "pause", "requested_completion": "archive_committed",
            "coordinator_plan": null, "artifact_stage": null, "children": [],
            "deadline": now + AHEAD_MS
        }),
    )
}

/// An archive of `sandbox` at its first tenancy by `owner`: a checkpoint of `objects` objects
/// that no other names.
pub fn archive(
    owner: &NodeInstanceKey,
    sandbox: SandboxId,
    pause: Uuid,
    settles: bool,
    objects: usize,
    now: i64,
) -> Result<(StoreArchiveCommit, String)> {
    let artifact = ArtifactId::archive(sandbox, 0, OperationId::from_uuid(pause)).to_string();
    let manifest = json!({
        "version": 1, "artifact_id": artifact, "kind": "snapshot",
        "tenant_id": sandbox.tenant().to_string(), "parent": null,
        "blobs": [{
            "name": "state", "digest": hex_of(&artifact), "size": 4096,
            "media_type": "application/octet-stream"
        }]
    });
    let model: ArtifactManifest = typed("a manifest", manifest.clone())?;
    let digest =
        artifacts::manifest_digest(&model).map_err(part("naming an archive's manifest"))?;
    // The first is the one of its manifest.
    let others = (1..objects).map(|n| object(&format!("{artifact}-{n}")));
    let names: Vec<String> = std::iter::once(object(&artifact)).chain(others).collect();
    let copies: Vec<Value> = names
        .iter()
        .map(|name| json!({"name": name, "copy": copy(name), "new": true}))
        .collect();
    let root = object(&format!("{artifact}-root"));
    let commit = typed(
        "an archive",
        json!({
            "caller": node(owner),
            "commit": {
                "sandbox_id": sandbox.to_string(),
                "operation_id": settles.then(|| pause.to_string()),
                "tenancy": "0", "archive_attempt_id": Uuid::now_v7().to_string(),
                "commit_not_after": now + AHEAD_MS,
                "artifact": {
                    "artifact_id": artifact, "pause_operation_id": pause.to_string(),
                    "manifest": manifest, "manifest_digest": digest,
                    "compatibility_fingerprint": "fp", "cpu_template": "t1",
                    "restore_format": {"family": "firecracker", "revision": 1},
                    "agent_wire": "1.0", "memory_base": null, "boot_fingerprint": object("boot"),
                    "vcpus": 1, "mem_mib": 512, "disk_mib": 1024,
                    "durable_locations": [format!("origin://o1/roots/{root}.{}", copy(&root))],
                    "memory_chain": null, "rootfs_chain": null, "copies": copies,
                    "object_digests": names, "object_count": names.len()
                },
                "resume_mode": "memory_restore", "restore_spec": restore_spec(),
                "expires_at": now + AHEAD_MS
            }
        }),
    )?;
    Ok((commit, artifact))
}

fn restore_spec() -> Value {
    json!({
        "template_ref": "bench001/base", "backend": "firecracker", "cpu_template": "t1",
        "resources": {"vcpus": 1, "mem_mib": 512, "disk_mib": 1024}, "class": "best_effort",
        "limits": {"disk": null, "egress": null}, "labels": {},
        "effective_lifecycle": {"ttl_secs": null},
        "effective_network": {
            "egress_mode": "native", "policy_digest": object("policy"),
            "required_capabilities": [], "adapter_profile_version": 1, "inspection": "packet",
            "policy": {"mandatory_epoch": 0, "restrictions": []}, "binding_revision": 1
        },
        "created_at": 1
    })
}

/// The resume of an archive on `target`.
pub fn resume(
    target: &NodeInstanceKey,
    artifact: &str,
    id: Uuid,
    now: i64,
) -> Result<AnchorCommand> {
    typed(
        "a resume",
        json!({
            "command": "resume", "expect_artifact_id": artifact, "expect_tenancy": "0",
            "target": node(target), "operation_id": id.to_string(), "lease_until": now + AHEAD_MS
        }),
    )
}

/// The target's word that the resume `id` runs.
pub fn confirm(target: &NodeInstanceKey, id: Uuid) -> Result<AnchorCommand> {
    typed(
        "a confirm",
        json!({
            "command": "confirm", "owner": node(target), "tenancy": "1",
            "operation_id": id.to_string()
        }),
    )
}

/// The kill of a sandbox: one that `owner` resumed, or one that no archive was ever made of.
pub fn kill(owner: Option<&NodeInstanceKey>, id: Uuid) -> Result<AnchorCommand> {
    let expect = match owner {
        Some(owner) => json!({"kind": "active", "owner": node(owner), "tenancy": "1"}),
        None => json!({"kind": "absent"}),
    };
    typed(
        "a kill",
        json!({
            "command": "delete", "expect": expect, "reason": "killed",
            "operation_id": id.to_string(), "source": null, "restore_spec": null, "expires_at": 0
        }),
    )
}

/// The first version of the public template `owner`/`name`.
pub fn template(owner: &str, name: &str, id: Uuid) -> Result<StoreTemplateRegistration> {
    let artifact = format!("art1-{owner}-{}", id);
    let root = object(&format!("{artifact}-chain"));
    let objects = [root.clone(), object(&format!("{artifact}-layer"))];
    let copies: Vec<Value> = objects
        .iter()
        .map(|name| json!({"name": name, "copy": copy(name), "new": true}))
        .collect();
    typed(
        "a template",
        json!({
            "runtime": {
                "platform": {"os": "linux", "architecture": "x86_64"},
                "boot": {"kind": "linux_kernel"}
            },
            "artifact_id": artifact, "owner": owner, "name": name, "created_by": "operator",
            "backend": "simulated", "manifest_digest": object(&format!("{artifact}-manifest")),
            "origin": "o1",
            "durable_location": format!("origin://o1/objects/{root}.{}", copy(&root)),
            "copies": copies, "object_digests": objects, "virtual_size": 1024
        }),
    )
}

/// A condemnation of `names`, and the decision of `nodes`, who claim every second one.
pub struct Collection {
    pub record: agentrun_internal_api::models::CondemnationRecordRequest,
    pub decision: agentrun_internal_api::models::CondemnationDecisionRequest,
    pub purge: agentrun_internal_api::models::CondemnationPurgeRequest,
}

pub fn collection(
    holder: &str,
    fence: u64,
    names: &[String],
    nodes: &[NodeInstanceKey],
    now: i64,
) -> Result<Collection> {
    let candidates: Vec<Value> = names
        .iter()
        .map(|name| json!({"key": format!("blobs/{name}"), "copies": [copy(name)]}))
        .collect();
    let claimed: Vec<String> = names
        .iter()
        .step_by(2)
        .map(|name| format!("blobs/{name}"))
        .collect();
    let acknowledged: Vec<Value> = nodes.iter().map(node).collect();
    Ok(Collection {
        record: typed(
            "a condemnation",
            json!({
                "holder": holder, "fence": fence, "mode": "enforce", "listed_at": now,
                "candidates": candidates
            }),
        )?,
        decision: typed(
            "a decision",
            json!({
                "holder": holder, "fence": fence, "acknowledged": acknowledged,
                "claimed": claimed
            }),
        )?,
        purge: typed(
            "a purge",
            json!({"holder": holder, "fence": fence, "deleted": true}),
        )?,
    })
}

/// A release of the guest's tools for both of its flavors.
pub fn tools() -> Result<ToolsReleaseStage> {
    let image = |flavor: &str| {
        let mut image = json!({
            "system": "linux", "architecture": "x86_64", "flavor": flavor,
            "digest": object(flavor), "size_bytes": 1024, "format": "tools-erofs",
            "agent_wire": "1.0"
        });
        if flavor == "envd" {
            image["envd_version"] = json!("0.1.0");
            image["envd_commit"] = json!("1".repeat(40));
        }
        image
    };
    typed(
        "a tools release",
        json!({"images": [image("plain"), image("envd")]}),
    )
}
