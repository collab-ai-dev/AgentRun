// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeRestoreRequest {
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
    #[serde(rename = "tenancy")]
    pub tenancy: String,
    #[serde(rename = "instance_uid")]
    pub instance_uid: agentrun_identity::Uuid,
    #[serde(rename = "execution_id")]
    pub execution_id: agentrun_identity::Uuid,
    #[serde(rename = "resume_mode")]
    pub resume_mode: models::ResumeMode,
    #[serde(rename = "source")]
    pub source: models::AuthorizedArtifactDescriptor,
    #[serde(rename = "restore_spec")]
    pub restore_spec: models::SandboxRestoreSpec,
    #[serde(rename = "virt")]
    pub virt: models::TenantVirt,
    #[serde(rename = "remote_memory")]
    pub remote_memory: Vec<models::RemoteMemoryBackend>,
    #[serde(rename = "rootfs")]
    pub rootfs: Vec<models::RootfsRealization>,
    #[serde(rename = "lease_expires_at")]
    pub lease_expires_at: i64,
    #[serde(rename = "expires_at")]
    pub expires_at: i64,
    /// How long after a pause of its own the node archives the sandbox: 0 at once, absent never.
    #[serde(rename = "archive_after_secs", skip_serializing_if = "Option::is_none")]
    pub archive_after_secs: Option<u64>,
    #[serde(rename = "network_authority")]
    pub network_authority: models::NodeNetworkAuthority,
    #[serde(rename = "archive_target")]
    pub archive_target: models::ArchiveTarget,
    #[serde(
        rename = "replica_period_secs",
        skip_serializing_if = "Option::is_none"
    )]
    pub replica_period_secs: Option<u64>,
    #[serde(rename = "diagnostics", skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<models::SandboxDiagnosticsRequest>,
    #[serde(rename = "expiry", skip_serializing_if = "Option::is_none")]
    pub expiry: Option<models::RestoreExpiry>,
    #[serde(rename = "activation", skip_serializing_if = "Option::is_none")]
    pub activation: Option<models::RestoreActivation>,
    #[serde(rename = "inbound_hold", skip_serializing_if = "Option::is_none")]
    pub inbound_hold: Option<agentrun_identity::Uuid>,
}

impl NodeRestoreRequest {
    pub fn new(
        request_id: agentrun_identity::Uuid,
        operation_id: agentrun_identity::Uuid,
        operation_digest: String,
        tenant_id: String,
        tenancy: String,
        instance_uid: agentrun_identity::Uuid,
        execution_id: agentrun_identity::Uuid,
        resume_mode: models::ResumeMode,
        source: models::AuthorizedArtifactDescriptor,
        restore_spec: models::SandboxRestoreSpec,
        virt: models::TenantVirt,
        remote_memory: Vec<models::RemoteMemoryBackend>,
        rootfs: Vec<models::RootfsRealization>,
        lease_expires_at: i64,
        expires_at: i64,
        network_authority: models::NodeNetworkAuthority,
        archive_target: models::ArchiveTarget,
    ) -> NodeRestoreRequest {
        NodeRestoreRequest {
            restart_application: None,
            request_id,
            operation_id,
            operation_digest,
            tenant_id,
            tenancy,
            instance_uid,
            execution_id,
            resume_mode,
            source,
            restore_spec,
            virt,
            remote_memory,
            rootfs,
            lease_expires_at,
            expires_at,
            archive_after_secs: None,
            network_authority,
            archive_target,
            replica_period_secs: None,
            diagnostics: None,
            expiry: None,
            activation: None,
            inbound_hold: None,
        }
    }
}
