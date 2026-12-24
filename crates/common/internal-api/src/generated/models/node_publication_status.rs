// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodePublicationStatus {
    #[serde(rename = "artifact_id")]
    pub artifact_id: String,
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "manifest", deserialize_with = "Option::deserialize")]
    pub manifest: Option<models::ArtifactManifest>,
    #[serde(rename = "manifest_digest", deserialize_with = "Option::deserialize")]
    pub manifest_digest: Option<String>,
    #[serde(rename = "fence")]
    pub fence: u64,
    #[serde(rename = "phase")]
    pub phase: models::NodePublicationPhase,
    #[serde(rename = "vcpus", deserialize_with = "Option::deserialize")]
    pub vcpus: Option<u32>,
    #[serde(rename = "mem_mib", deserialize_with = "Option::deserialize")]
    pub mem_mib: Option<u64>,
    #[serde(rename = "disk_mib", deserialize_with = "Option::deserialize")]
    pub disk_mib: Option<u64>,
    #[serde(rename = "durable_location", deserialize_with = "Option::deserialize")]
    pub durable_location: Option<String>,
    #[serde(rename = "memory_chain", deserialize_with = "Option::deserialize")]
    pub memory_chain: Option<models::MemoryChainRef>,
    #[serde(rename = "rootfs_chain", deserialize_with = "Option::deserialize")]
    pub rootfs_chain: Option<models::RootfsChainRef>,
    /// The copy of each object the publication stored or reused, as its root binds it. Absent where the root is not stored yet.
    #[serde(rename = "copies", skip_serializing_if = "Option::is_none")]
    pub copies: Option<Vec<models::ObjectCopyRef>>,
    #[serde(rename = "object_digests")]
    pub object_digests: Vec<String>,
    /// The objects the publication encoded; null until it has.
    #[serde(rename = "object_count", deserialize_with = "Option::deserialize")]
    pub object_count: Option<u64>,
    #[serde(rename = "failure", deserialize_with = "Option::deserialize")]
    pub failure: Option<models::NodePublicationFailure>,
    #[serde(rename = "holder", skip_serializing_if = "Option::is_none")]
    pub holder: Option<models::PeerHolder>,
}

impl NodePublicationStatus {
    pub fn new(
        artifact_id: String,
        operation_id: agentrun_identity::Uuid,
        manifest: Option<models::ArtifactManifest>,
        manifest_digest: Option<String>,
        fence: u64,
        phase: models::NodePublicationPhase,
        vcpus: Option<u32>,
        mem_mib: Option<u64>,
        disk_mib: Option<u64>,
        durable_location: Option<String>,
        memory_chain: Option<models::MemoryChainRef>,
        rootfs_chain: Option<models::RootfsChainRef>,
        object_digests: Vec<String>,
        object_count: Option<u64>,
        failure: Option<models::NodePublicationFailure>,
    ) -> NodePublicationStatus {
        NodePublicationStatus {
            artifact_id,
            operation_id,
            manifest,
            manifest_digest,
            fence,
            phase,
            vcpus,
            mem_mib,
            disk_mib,
            durable_location,
            memory_chain,
            rootfs_chain,
            copies: None,
            object_digests,
            object_count,
            failure,
            holder: None,
        }
    }
}
