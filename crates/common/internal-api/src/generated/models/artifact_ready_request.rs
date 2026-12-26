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
    /// The copy of each object the publication stored or reused, as its root binds it, exactly the objects of `object_digests`. The store binds each; a new one gets its row, and one that is not `present` refuses the transition.
    #[serde(rename = "copies")]
    pub copies: Vec<models::ObjectCopyRef>,
    #[serde(rename = "object_digests")]
    pub object_digests: Vec<String>,
    /// The objects the publication encoded; a list that names another number is refused.
    #[serde(rename = "object_count")]
    pub object_count: u64,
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
        copies: Vec<models::ObjectCopyRef>,
        object_digests: Vec<String>,
        object_count: u64,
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
            copies,
            object_digests,
            object_count,
            vcpus,
            mem_mib,
            disk_mib,
        }
    }
}
