// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeResumeRequest {
    #[serde(
        rename = "restart_application",
        skip_serializing_if = "Option::is_none"
    )]
    pub restart_application: Option<bool>,
    #[serde(rename = "request_id")]
    pub request_id: agentrun_identity::Uuid,
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "operation_digest")]
    pub operation_digest: String,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "remote_memory")]
    pub remote_memory: Vec<models::RemoteMemoryBackend>,
    #[serde(rename = "rootfs")]
    pub rootfs: Vec<models::RootfsRealization>,
    #[serde(rename = "network_authority")]
    pub network_authority: models::NodeNetworkAuthority,
    #[serde(rename = "vcpus", skip_serializing_if = "Option::is_none")]
    pub vcpus: Option<u32>,
    #[serde(rename = "mem_mib", skip_serializing_if = "Option::is_none")]
    pub mem_mib: Option<u64>,
    #[serde(rename = "limits", skip_serializing_if = "Option::is_none")]
    pub limits: Option<models::SandboxLimits>,
}

impl NodeResumeRequest {
    pub fn new(
        request_id: agentrun_identity::Uuid,
        operation_id: agentrun_identity::Uuid,
        operation_digest: String,
        tenant_id: String,
        remote_memory: Vec<models::RemoteMemoryBackend>,
        rootfs: Vec<models::RootfsRealization>,
        network_authority: models::NodeNetworkAuthority,
    ) -> NodeResumeRequest {
        NodeResumeRequest {
            restart_application: None,
            request_id,
            operation_id,
            operation_digest,
            tenant_id,
            remote_memory,
            rootfs,
            network_authority,
            vcpus: None,
            mem_mib: None,
            limits: None,
        }
    }
}
