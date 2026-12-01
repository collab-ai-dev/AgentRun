// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadyArtifactDescriptor {
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "kind")]
    pub kind: models::ArtifactKind,
    #[serde(rename = "manifest_digest")]
    pub manifest_digest: String,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "compatibility_fingerprint")]
    pub compatibility_fingerprint: String,
    #[serde(rename = "cpu_template")]
    pub cpu_template: String,
    #[serde(rename = "restore_format")]
    pub restore_format: models::RestoreFormat,
    #[serde(rename = "agent_wire")]
    pub agent_wire: String,
    #[serde(rename = "memory_base", skip_serializing_if = "Option::is_none")]
    pub memory_base: Option<String>,
    #[serde(rename = "boot_fingerprint")]
    pub boot_fingerprint: String,
    #[serde(rename = "vcpus", skip_serializing_if = "Option::is_none")]
    pub vcpus: Option<u32>,
    #[serde(rename = "mem_mib", skip_serializing_if = "Option::is_none")]
    pub mem_mib: Option<u64>,
    #[serde(rename = "disk_mib", skip_serializing_if = "Option::is_none")]
    pub disk_mib: Option<u64>,
    #[serde(rename = "ready_revision")]
    pub ready_revision: u64,
    #[serde(rename = "object_url")]
    pub object_url: String,
    #[serde(rename = "object_access_expires_at")]
    pub object_access_expires_at: i64,
    #[serde(rename = "memory_chain", skip_serializing_if = "Option::is_none")]
    pub memory_chain: Option<models::MemoryChainRef>,
    #[serde(rename = "rootfs_chain", skip_serializing_if = "Option::is_none")]
    pub rootfs_chain: Option<models::RootfsChainRef>,
    #[serde(rename = "holders", skip_serializing_if = "Option::is_none")]
    pub holders: Option<Vec<models::PeerHolder>>,
}

impl ReadyArtifactDescriptor {
    pub fn new(
        artifact_id: String,
        kind: models::ArtifactKind,
        manifest_digest: String,
        tenant_id: String,
        compatibility_fingerprint: String,
        cpu_template: String,
        restore_format: models::RestoreFormat,
        agent_wire: String,
        boot_fingerprint: String,
        ready_revision: u64,
        object_url: String,
        object_access_expires_at: i64,
    ) -> ReadyArtifactDescriptor {
        ReadyArtifactDescriptor {
            artifact_id,
            kind,
            manifest_digest,
            tenant_id,
            compatibility_fingerprint,
            cpu_template,
            restore_format,
            agent_wire,
            memory_base: None,
            boot_fingerprint,
            vcpus: None,
            mem_mib: None,
            disk_mib: None,
            ready_revision,
            object_url,
            object_access_expires_at,
            memory_chain: None,
            rootfs_chain: None,
            holders: None,
        }
    }
}
