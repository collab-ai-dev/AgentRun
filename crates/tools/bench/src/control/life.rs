//! The calls of one sandbox's life at the store, as the API server sends them: its checkpoint is
//! committed to the archive, its anchor is read, another node resumes it, a second resume is
//! refused, the restore is confirmed, and the sandbox is killed.

use agentrun_cp_store::logic::artifacts;
use agentrun_identity::{ArtifactId, NodeTag, OperationId, SandboxId, TenantId, Uuid};
use agentrun_internal_api::boundary;
use agentrun_internal_api::models::{ArtifactManifest, NodeInstanceKey, NodeRecord};
use serde_json::{Value, json};

use crate::error::{Error, Result, part};

const TENANT: &str = "t0a1b2c3";
/// How long an archive and a lease are good for: longer than any run.
const LATER_MS: i64 = 24 * 3_600_000;

/// A node of the run.
#[derive(Clone, Debug)]
pub(crate) struct Node {
    pub(crate) key: NodeInstanceKey,
    pub(crate) tag: NodeTag,
}

impl Node {
    pub(crate) fn new(index: usize) -> Result<Self> {
        let tag = NodeTag::parse(&format!("node{index:04}")).map_err(part("naming a node"))?;
        Ok(Node {
            key: NodeInstanceKey {
                node_id: format!("node-{index}"),
                instance_uid: uuid(0xe0de, index as u64, 0),
            },
            tag,
        })
    }

    pub(crate) fn json(&self) -> Value {
        json!({"node_id": self.key.node_id, "instance_uid": self.key.instance_uid.to_string()})
    }

    /// What the node registers with.
    pub(crate) fn record(&self) -> Result<NodeRecord> {
        let id = &self.key.node_id;
        let record = json!({
            "instance": self.json(),
            "node_tag": self.tag.to_string(),
            "control_address": format!("https://{id}.cell:7001"),
            "data_plane_address": format!("https://{id}.cell:7002"),
            "fact_address": null,
            "admitted": true,
            "beat_interval_secs": 5,
            "updated_at": 0,
            "catalog": {"revision": 1, "descriptors": ["cpu_millis"]},
            "capabilities": [],
            "allocatable": {"cpu_millis": 8000},
            "network": {
                "egress_connect_v4": true, "egress_connect_v6": false, "nat64": false,
                "native_guest_families": ["ipv4"], "dns": true, "mtu": 1500,
                "probe_generation": 1, "observed_at": 0, "valid_until": 0
            },
            "cpu": {
                "vendor": "bench", "family": "6", "model": "1",
                "current_template": "t1", "qualified_templates": ["t1"]
            },
            "restore_format": null,
            "remote_memory": [],
            "rootfs": []
        });
        boundary::from_value(record).map_err(part("a node's registration"))
    }
}

/// A version 7 UUID of the run's own space: `kind` tells what it names, `n` and `m` which one.
fn uuid(kind: u16, n: u64, m: u8) -> Uuid {
    let mut bytes = [0u8; 16];
    bytes[..6].copy_from_slice(&[0x01, 0x90, 0, 0, 0, 0]);
    bytes[6..8].copy_from_slice(&(0x7000 | (kind & 0x0fff)).to_be_bytes());
    bytes[8..].copy_from_slice(&n.to_be_bytes());
    bytes[8] = 0x80 | m;
    Uuid::from_bytes(bytes)
}

pub(crate) fn digest(seed: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("sha256:{}", hex::encode(Sha256::digest(seed.as_bytes())))
}

/// The bodies of one life's calls, made before any of them is timed.
#[derive(Clone, Debug)]
pub(crate) struct Life {
    pub(crate) sandbox: SandboxId,
    pub(crate) archive: Vec<u8>,
    /// The resume that wins, and one of another operation that comes after it.
    pub(crate) resume: Vec<u8>,
    pub(crate) late_resume: Vec<u8>,
    pub(crate) confirm: Vec<u8>,
    pub(crate) kill: Vec<u8>,
}

/// The sandbox `n` of the run, born on `node`.
pub(crate) fn sandbox(node: &Node, n: u64) -> Result<SandboxId> {
    let tenant = TenantId::parse(TENANT).map_err(part("naming the tenant"))?;
    Ok(SandboxId::from_uuid(tenant, uuid(0x5a4d, n, 0), node.tag))
}

/// An end of a sandbox that never had an anchor: what a kill leaves.
pub(crate) fn tombstone(n: u64) -> Value {
    json!({
        "command": "delete", "expect": {"kind": "absent"}, "reason": "killed",
        "operation_id": uuid(0xde1e, n, 0).to_string(),
        "source": null, "restore_spec": null, "expires_at": 0
    })
}

impl Life {
    /// The life of the sandbox `n`, which leaves `from` for `to`.
    pub(crate) fn new(n: u64, from: &Node, to: &Node, now_ms: i64) -> Result<Self> {
        let sandbox = sandbox(from, n)?;
        let pause = uuid(0xba5e, n, 0);
        let artifact = ArtifactId::archive(sandbox, 0, OperationId::from_uuid(pause));
        let artifact = artifact.to_string();
        let resume = |m: u8| {
            json!({
                "command": "resume", "expect_artifact_id": artifact, "expect_tenancy": "0",
                "target": to.json(), "operation_id": uuid(0x4e50, n, m).to_string(),
                "lease_until": now_ms + LATER_MS
            })
        };
        let confirm = json!({
            "command": "confirm", "owner": to.json(), "tenancy": "1",
            "operation_id": uuid(0x4e50, n, 0).to_string()
        });
        let kill = json!({
            "command": "delete",
            "expect": {"kind": "active", "owner": to.json(), "tenancy": "1"},
            "reason": "killed", "operation_id": uuid(0xde1e, n, 0).to_string(),
            "source": null, "restore_spec": null, "expires_at": 0
        });
        let commit = json!({
            "sandbox_id": sandbox.to_string(),
            "operation_id": null,
            "tenancy": "0",
            "archive_attempt_id": uuid(0xa77e, n, 0).to_string(),
            "commit_not_after": now_ms + LATER_MS,
            "artifact": checkpoint(&artifact, pause)?,
            "resume_mode": "memory_restore",
            "restore_spec": restore_spec(),
            "expires_at": now_ms + LATER_MS
        });
        let archive = json!({"caller": from.json(), "commit": commit});
        Ok(Life {
            sandbox,
            archive: bytes(&archive),
            resume: bytes(&resume(0)),
            late_resume: bytes(&resume(1)),
            confirm: bytes(&confirm),
            kill: bytes(&kill),
        })
    }

    /// `callers` resumes of the archived sandbox, each of an operation of its own.
    pub(crate) fn resumes(
        n: u64,
        from: &Node,
        to: &Node,
        now_ms: i64,
        callers: u8,
    ) -> Result<Vec<Vec<u8>>> {
        let sandbox = sandbox(from, n)?;
        let artifact = ArtifactId::archive(sandbox, 0, OperationId::from_uuid(uuid(0xba5e, n, 0)));
        let resume = |m: u8| {
            bytes(&json!({
                "command": "resume", "expect_artifact_id": artifact.to_string(),
                "expect_tenancy": "0", "target": to.json(),
                "operation_id": uuid(0x4e50, n, m).to_string(), "lease_until": now_ms + LATER_MS
            }))
        };
        Ok((0..callers).map(resume).collect())
    }
}

fn bytes(value: &Value) -> Vec<u8> {
    value.to_string().into_bytes()
}

fn restore_spec() -> Value {
    json!({
        "template_ref": format!("{TENANT}/base"),
        "backend": "firecracker",
        "cpu_template": "t1",
        "resources": {"vcpus": 1, "mem_mib": 512, "disk_mib": 1024},
        "class": "best_effort",
        "limits": {"disk": null, "egress": null},
        "labels": {},
        "effective_lifecycle": {"ttl_secs": null},
        "effective_network": {
            "egress_mode": "native",
            "policy_digest": digest("policy"),
            "required_capabilities": [],
            "adapter_profile_version": 1,
            "inspection": "packet",
            "policy": {"mandatory_epoch": 0, "restrictions": []},
            "binding_revision": 1
        },
        "created_at": 1
    })
}

/// The copy that an object was written as: a version 7 UUID as one spells it in a key.
pub(crate) fn object_copy(name: &str) -> String {
    let hex = digest(name);
    let hex = hex.trim_start_matches("sha256:");
    format!("01900000{}7{}8{}", &hex[..4], &hex[4..7], &hex[7..22])
}

/// The checkpoint of a sandbox, of two objects and a root of its own.
fn checkpoint(artifact: &str, pause: Uuid) -> Result<Value, Error> {
    let manifest = json!({
        "version": 1, "artifact_id": artifact, "kind": "snapshot", "tenant_id": TENANT,
        "parent": null,
        "blobs": [{
            "name": "state", "digest": digest(artifact).trim_start_matches("sha256:"),
            "size": 4096, "media_type": "application/octet-stream"
        }]
    });
    let model: ArtifactManifest =
        boundary::from_value(manifest.clone()).map_err(part("a checkpoint's manifest"))?;
    let manifest_digest =
        artifacts::manifest_digest(&model).map_err(part("a checkpoint's manifest"))?;
    let objects = [digest(artifact), digest(&format!("object {artifact}"))];
    let root = digest(&format!("root {artifact}"));
    let copies: Vec<Value> = objects
        .iter()
        .map(|name| json!({"name": name, "copy": object_copy(name), "new": true}))
        .collect();
    Ok(json!({
        "artifact_id": artifact,
        "pause_operation_id": pause.to_string(),
        "manifest": manifest,
        "manifest_digest": manifest_digest,
        "compatibility_fingerprint": "fp",
        "cpu_template": "t1",
        "restore_format": {"family": "firecracker", "revision": 1},
        "agent_wire": "1.0",
        "memory_base": null,
        "boot_fingerprint": digest("boot"),
        "vcpus": 1, "mem_mib": 512, "disk_mib": 1024,
        "durable_locations": [format!("origin://o1/roots/{root}.{}", object_copy(&root))],
        "memory_chain": null,
        "rootfs_chain": null,
        "copies": copies,
        "object_digests": objects,
        "object_count": 2
    }))
}
