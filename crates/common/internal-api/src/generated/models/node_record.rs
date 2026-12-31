// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeRecord {
    #[serde(rename = "instance")]
    pub instance: models::NodeInstanceKey,
    #[serde(rename = "node_tag")]
    pub node_tag: String,
    #[serde(rename = "control_address")]
    pub control_address: String,
    #[serde(rename = "data_plane_address")]
    pub data_plane_address: String,
    #[serde(rename = "fact_address", deserialize_with = "Option::deserialize")]
    pub fact_address: Option<String>,
    #[serde(rename = "admitted")]
    pub admitted: bool,
    /// Declared by the admitted node and validated against the cell placement freshness policy.
    #[serde(rename = "beat_interval_secs")]
    pub beat_interval_secs: u64,
    /// When the row last changed. A contact does not change it (see NodeContactState).
    #[serde(rename = "updated_at")]
    pub updated_at: i64,
    #[serde(rename = "catalog")]
    pub catalog: models::NodeResourceCatalog,
    /// What the node states that it can do, by name: `backend.<vmm>`, `virt.<kind>`, `guest.<system>` and `guest.<system>.<architecture>` for the guests that it boots, `capture.disk` where it takes the disk of a guest that runs on apart from its memory, `guest-link.<name>` for the network link that it gives its guests, `build.toolkit` where it builds toolkit images, and each of NodeNetworkRequirement that its network reaches. A sender that needs one asks no node that does not state it.
    #[serde(rename = "capabilities")]
    pub capabilities: Vec<String>,
    #[serde(rename = "allocatable")]
    pub allocatable: std::collections::HashMap<String, u64>,
    #[serde(rename = "network")]
    pub network: models::NetworkCapability,
    #[serde(rename = "cpu")]
    pub cpu: models::NodeCpuLabel,
    #[serde(rename = "restore_format", deserialize_with = "Option::deserialize")]
    pub restore_format: Option<models::RestoreFormat>,
    #[serde(rename = "remote_memory")]
    pub remote_memory: Vec<models::RemoteMemoryBackend>,
    #[serde(rename = "rootfs")]
    pub rootfs: Vec<models::RootfsRealization>,
    #[serde(rename = "peer", skip_serializing_if = "Option::is_none")]
    pub peer: Option<models::NodePeerEndpoint>,
}

impl NodeRecord {
    pub fn new(
        instance: models::NodeInstanceKey,
        node_tag: String,
        control_address: String,
        data_plane_address: String,
        fact_address: Option<String>,
        admitted: bool,
        beat_interval_secs: u64,
        updated_at: i64,
        catalog: models::NodeResourceCatalog,
        capabilities: Vec<String>,
        allocatable: std::collections::HashMap<String, u64>,
        network: models::NetworkCapability,
        cpu: models::NodeCpuLabel,
        restore_format: Option<models::RestoreFormat>,
        remote_memory: Vec<models::RemoteMemoryBackend>,
        rootfs: Vec<models::RootfsRealization>,
    ) -> NodeRecord {
        NodeRecord {
            instance,
            node_tag,
            control_address,
            data_plane_address,
            fact_address,
            admitted,
            beat_interval_secs,
            updated_at,
            catalog,
            capabilities,
            allocatable,
            network,
            cpu,
            restore_format,
            remote_memory,
            rootfs,
            peer: None,
        }
    }
}
