// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchiveArtifact {
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "pause_operation_id")]
    pub pause_operation_id: agentrun_identity::Uuid,
    #[serde(rename = "manifest")]
    pub manifest: models::ArtifactManifest,
    #[serde(rename = "manifest_digest")]
    pub manifest_digest: String,
    #[serde(rename = "compatibility_fingerprint")]
    pub compatibility_fingerprint: String,
    #[serde(rename = "cpu_template")]
    pub cpu_template: String,
    #[serde(rename = "restore_format")]
    pub restore_format: models::RestoreFormat,
    #[serde(rename = "agent_wire")]
    pub agent_wire: String,
    #[serde(rename = "memory_base", deserialize_with = "Option::deserialize")]
    pub memory_base: Option<String>,
    #[serde(rename = "boot_fingerprint")]
    pub boot_fingerprint: String,
    #[serde(rename = "vcpus")]
    pub vcpus: u32,
    #[serde(rename = "mem_mib")]
    pub mem_mib: u64,
    #[serde(rename = "disk_mib")]
    pub disk_mib: u64,
    #[serde(rename = "durable_locations")]
    pub durable_locations: Vec<String>,
    #[serde(rename = "memory_chain", deserialize_with = "Option::deserialize")]
    pub memory_chain: Option<models::MemoryChainRef>,
    #[serde(rename = "rootfs_chain", deserialize_with = "Option::deserialize")]
    pub rootfs_chain: Option<models::RootfsChainRef>,
    /// The copy of each object the publication stored or reused, as its root binds it, exactly the objects of `object_digests`. The store binds each; a new one gets its row, and one that is not `present` refuses the transition. Absent only where peers hold the checkpoint.
    #[serde(rename = "copies", skip_serializing_if = "Option::is_none")]
    pub copies: Option<Vec<models::ObjectCopyRef>>,
    #[serde(rename = "object_digests")]
    pub object_digests: Vec<String>,
    /// The objects the publication encoded; a list that names another number is refused. Where peers hold the checkpoint, the number they hold.
    #[serde(rename = "object_count")]
    pub object_count: u64,
}

impl ArchiveArtifact {
    pub fn new(
        artifact_id: String,
        pause_operation_id: agentrun_identity::Uuid,
        manifest: models::ArtifactManifest,
        manifest_digest: String,
        compatibility_fingerprint: String,
        cpu_template: String,
        restore_format: models::RestoreFormat,
        agent_wire: String,
        memory_base: Option<String>,
        boot_fingerprint: String,
        vcpus: u32,
        mem_mib: u64,
        disk_mib: u64,
        durable_locations: Vec<String>,
        memory_chain: Option<models::MemoryChainRef>,
        rootfs_chain: Option<models::RootfsChainRef>,
        object_digests: Vec<String>,
        object_count: u64,
    ) -> ArchiveArtifact {
        ArchiveArtifact {
            artifact_id,
            pause_operation_id,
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
            durable_locations,
            memory_chain,
            rootfs_chain,
            copies: None,
            object_digests,
            object_count,
        }
    }
}
