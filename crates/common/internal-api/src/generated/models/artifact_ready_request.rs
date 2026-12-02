// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArtifactReadyRequest {
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "manifest")]
    pub manifest: models::ArtifactManifest,
    #[serde(rename = "manifest_digest")]
    pub manifest_digest: String,
    #[serde(rename = "durable_locations")]
    pub durable_locations: Vec<String>,
    #[serde(rename = "memory_chain", deserialize_with = "Option::deserialize")]
    pub memory_chain: Option<models::MemoryChainRef>,
    #[serde(rename = "rootfs_chain", deserialize_with = "Option::deserialize")]
    pub rootfs_chain: Option<models::RootfsChainRef>,
    /// The copy of each object the publication stored or reused, as its root binds it; the store binds each, inserting a `present` row for a new one and refusing a reused one that is not `present`. Absent binds no copy.
    #[serde(rename = "copies", skip_serializing_if = "Option::is_none")]
    pub copies: Option<Vec<models::ObjectCopyRef>>,
    #[serde(rename = "object_digests")]
    pub object_digests: Vec<String>,
    #[serde(rename = "vcpus", deserialize_with = "Option::deserialize")]
    pub vcpus: Option<u32>,
    #[serde(rename = "mem_mib", deserialize_with = "Option::deserialize")]
    pub mem_mib: Option<u64>,
    #[serde(rename = "disk_mib", deserialize_with = "Option::deserialize")]
    pub disk_mib: Option<u64>,
}

impl ArtifactReadyRequest {
    pub fn new(
        operation_id: agentrun_identity::Uuid,
        manifest: models::ArtifactManifest,
        manifest_digest: String,
        durable_locations: Vec<String>,
        memory_chain: Option<models::MemoryChainRef>,
        rootfs_chain: Option<models::RootfsChainRef>,
        object_digests: Vec<String>,
        vcpus: Option<u32>,
        mem_mib: Option<u64>,
        disk_mib: Option<u64>,
    ) -> ArtifactReadyRequest {
        ArtifactReadyRequest {
            operation_id,
            manifest,
            manifest_digest,
            durable_locations,
            memory_chain,
            rootfs_chain,
            copies: None,
            object_digests,
            vcpus,
            mem_mib,
            disk_mib,
        }
    }
}
