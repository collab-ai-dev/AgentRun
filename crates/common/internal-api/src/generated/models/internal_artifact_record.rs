// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InternalArtifactRecord {
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "created_by")]
    pub created_by: String,
    #[serde(rename = "kind")]
    pub kind: models::ArtifactKind,
    #[serde(rename = "state")]
    pub state: models::ArtifactState,
    #[serde(rename = "manifest", deserialize_with = "Option::deserialize")]
    pub manifest: Option<models::ArtifactManifest>,
    #[serde(rename = "manifest_digest", deserialize_with = "Option::deserialize")]
    pub manifest_digest: Option<String>,
    #[serde(
        rename = "compatibility_fingerprint",
        deserialize_with = "Option::deserialize"
    )]
    pub compatibility_fingerprint: Option<String>,
    #[serde(rename = "cpu_template", deserialize_with = "Option::deserialize")]
    pub cpu_template: Option<String>,
    #[serde(rename = "restore_format", deserialize_with = "Option::deserialize")]
    pub restore_format: Option<models::RestoreFormat>,
    #[serde(rename = "agent_wire", deserialize_with = "Option::deserialize")]
    pub agent_wire: Option<String>,
    #[serde(rename = "memory_base", deserialize_with = "Option::deserialize")]
    pub memory_base: Option<String>,
    #[serde(rename = "boot_fingerprint", deserialize_with = "Option::deserialize")]
    pub boot_fingerprint: Option<String>,
    #[serde(rename = "vcpus", deserialize_with = "Option::deserialize")]
    pub vcpus: Option<u32>,
    #[serde(rename = "mem_mib", deserialize_with = "Option::deserialize")]
    pub mem_mib: Option<u64>,
    #[serde(rename = "disk_mib", deserialize_with = "Option::deserialize")]
    pub disk_mib: Option<u64>,
    #[serde(rename = "parent_id", deserialize_with = "Option::deserialize")]
    pub parent_id: Option<String>,
    #[serde(rename = "refcount")]
    pub refcount: u64,
    #[serde(rename = "durable_locations")]
    pub durable_locations: Vec<String>,
    #[serde(rename = "held", skip_serializing_if = "Option::is_none")]
    pub held: Option<models::PeerHeld>,
    #[serde(rename = "toolkit", skip_serializing_if = "Option::is_none")]
    pub toolkit: Option<models::StoreToolkitBody>,
    #[serde(rename = "memory_chain", deserialize_with = "Option::deserialize")]
    pub memory_chain: Option<models::MemoryChainRef>,
    #[serde(rename = "rootfs_chain", deserialize_with = "Option::deserialize")]
    pub rootfs_chain: Option<models::RootfsChainRef>,
    #[serde(rename = "object_digests")]
    pub object_digests: Vec<String>,
    #[serde(rename = "grants")]
    pub grants: Vec<String>,
    #[serde(rename = "operation_id", deserialize_with = "Option::deserialize")]
    pub operation_id: Option<agentrun_identity::Uuid>,
    #[serde(rename = "origin", deserialize_with = "Option::deserialize")]
    pub origin: Option<models::NodeInstanceKey>,
    #[serde(rename = "recovery", deserialize_with = "Option::deserialize")]
    pub recovery: Option<models::RecoveryBinding>,
    #[serde(rename = "ready_revision", deserialize_with = "Option::deserialize")]
    pub ready_revision: Option<u64>,
    #[serde(rename = "deleted_at", deserialize_with = "Option::deserialize")]
    pub deleted_at: Option<i64>,
    #[serde(rename = "purges")]
    pub purges: Vec<models::ArtifactPurge>,
    #[serde(rename = "created_at")]
    pub created_at: i64,
    #[serde(rename = "updated_at")]
    pub updated_at: i64,
}

impl InternalArtifactRecord {
    pub fn new(
        artifact_id: String,
        tenant_id: String,
        created_by: String,
        kind: models::ArtifactKind,
        state: models::ArtifactState,
        manifest: Option<models::ArtifactManifest>,
        manifest_digest: Option<String>,
        compatibility_fingerprint: Option<String>,
        cpu_template: Option<String>,
        restore_format: Option<models::RestoreFormat>,
        agent_wire: Option<String>,
        memory_base: Option<String>,
        boot_fingerprint: Option<String>,
        vcpus: Option<u32>,
        mem_mib: Option<u64>,
        disk_mib: Option<u64>,
        parent_id: Option<String>,
        refcount: u64,
        durable_locations: Vec<String>,
        memory_chain: Option<models::MemoryChainRef>,
        rootfs_chain: Option<models::RootfsChainRef>,
        object_digests: Vec<String>,
        grants: Vec<String>,
        operation_id: Option<agentrun_identity::Uuid>,
        origin: Option<models::NodeInstanceKey>,
        recovery: Option<models::RecoveryBinding>,
        ready_revision: Option<u64>,
        deleted_at: Option<i64>,
        purges: Vec<models::ArtifactPurge>,
        created_at: i64,
        updated_at: i64,
    ) -> InternalArtifactRecord {
        InternalArtifactRecord {
            artifact_id,
            tenant_id,
            created_by,
            kind,
            state,
            manifest,
            manifest_digest,
            compatibility_fingerprint,
            cpu_template,
            restore_format,
            agent_wire,
            memory_base,
            boot_fingerprint,
            vcpus,
            mem_mib,
            disk_mib,
            parent_id,
            refcount,
            durable_locations,
            held: None,
            toolkit: None,
            memory_chain,
            rootfs_chain,
            object_digests,
            grants,
            operation_id,
            origin,
            recovery,
            ready_revision,
            deleted_at,
            purges,
            created_at,
            updated_at,
        }
    }
}
