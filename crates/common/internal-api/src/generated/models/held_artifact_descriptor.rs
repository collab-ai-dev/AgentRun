// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeldArtifactDescriptor {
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
    #[serde(rename = "vcpus")]
    pub vcpus: u32,
    #[serde(rename = "mem_mib")]
    pub mem_mib: u64,
    #[serde(rename = "disk_mib")]
    pub disk_mib: u64,
    #[serde(rename = "root")]
    pub root: String,
    #[serde(rename = "holders")]
    pub holders: Vec<models::PeerHolder>,
    #[serde(rename = "memory_chain", skip_serializing_if = "Option::is_none")]
    pub memory_chain: Option<models::MemoryChainRef>,
    #[serde(rename = "rootfs_chain", skip_serializing_if = "Option::is_none")]
    pub rootfs_chain: Option<models::RootfsChainRef>,
}

impl HeldArtifactDescriptor {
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
        vcpus: u32,
        mem_mib: u64,
        disk_mib: u64,
        root: String,
        holders: Vec<models::PeerHolder>,
    ) -> HeldArtifactDescriptor {
        HeldArtifactDescriptor {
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
            vcpus,
            mem_mib,
            disk_mib,
            root,
            holders,
            memory_chain: None,
            rootfs_chain: None,
        }
    }
}
