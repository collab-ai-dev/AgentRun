// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeMaterializeRequest {
    #[serde(rename = "request_id")]
    pub request_id: agentrun_identity::Uuid,
    #[serde(rename = "expected_instance")]
    pub expected_instance: models::NodeInstanceKey,
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "operation_digest")]
    pub operation_digest: String,
    #[serde(rename = "slot")]
    pub slot: u32,
    #[serde(rename = "sandbox_id")]
    pub sandbox_id: String,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "source")]
    pub source: models::AuthorizedArtifactDescriptor,
    #[serde(rename = "virt")]
    pub virt: models::TenantVirt,
    #[serde(rename = "resources")]
    pub resources: models::ResourceRequest,
    #[serde(rename = "class")]
    pub class: models::SandboxClass,
    #[serde(rename = "limits")]
    pub limits: models::SandboxLimits,
    #[serde(rename = "memory_guard", skip_serializing_if = "Option::is_none")]
    pub memory_guard: Option<models::SandboxMemoryGuardRequest>,
    #[serde(rename = "idle_reclaim", skip_serializing_if = "Option::is_none")]
    pub idle_reclaim: Option<models::SandboxIdleReclaimRequest>,
    #[serde(rename = "effective_lifecycle")]
    pub effective_lifecycle: models::LifecyclePolicy,
    #[serde(rename = "network")]
    pub network: models::NodeNetworkInput,
    #[serde(rename = "labels")]
    pub labels: std::collections::HashMap<String, String>,
    #[serde(rename = "remote_memory")]
    pub remote_memory: Vec<models::RemoteMemoryBackend>,
    #[serde(rename = "rootfs")]
    pub rootfs: Vec<models::RootfsRealization>,
    #[serde(rename = "archive_target")]
    pub archive_target: models::ArchiveTarget,
    /// How long after a pause of its own the node archives the sandbox: 0 at once, absent never.
    #[serde(rename = "archive_after_secs", skip_serializing_if = "Option::is_none")]
    pub archive_after_secs: Option<u64>,
    #[serde(
        rename = "replica_period_secs",
        skip_serializing_if = "Option::is_none"
    )]
    pub replica_period_secs: Option<u64>,
}

impl NodeMaterializeRequest {
    pub fn new(
        request_id: agentrun_identity::Uuid,
        expected_instance: models::NodeInstanceKey,
        operation_id: agentrun_identity::Uuid,
        operation_digest: String,
        slot: u32,
        sandbox_id: String,
        tenant_id: String,
        source: models::AuthorizedArtifactDescriptor,
        virt: models::TenantVirt,
        resources: models::ResourceRequest,
        class: models::SandboxClass,
        limits: models::SandboxLimits,
        effective_lifecycle: models::LifecyclePolicy,
        network: models::NodeNetworkInput,
        labels: std::collections::HashMap<String, String>,
        remote_memory: Vec<models::RemoteMemoryBackend>,
        rootfs: Vec<models::RootfsRealization>,
        archive_target: models::ArchiveTarget,
    ) -> NodeMaterializeRequest {
        NodeMaterializeRequest {
            request_id,
            expected_instance,
            operation_id,
            operation_digest,
            slot,
            sandbox_id,
            tenant_id,
            source,
            virt,
            resources,
            class,
            limits,
            memory_guard: None,
            idle_reclaim: None,
            effective_lifecycle,
            network,
            labels,
            remote_memory,
            rootfs,
            archive_target,
            archive_after_secs: None,
            replica_period_secs: None,
        }
    }
}
