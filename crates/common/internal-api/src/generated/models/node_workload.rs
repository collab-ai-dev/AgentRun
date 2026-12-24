// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeWorkload {
    #[serde(
        rename = "restart_application",
        skip_serializing_if = "Option::is_none"
    )]
    pub restart_application: Option<bool>,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "start")]
    pub start: models::NodeStart,
    #[serde(rename = "budget_ms")]
    pub budget_ms: u64,
    #[serde(rename = "effective_lifecycle")]
    pub effective_lifecycle: models::LifecyclePolicy,
    #[serde(rename = "network")]
    pub network: models::NodeNetworkInput,
    #[serde(rename = "labels")]
    pub labels: std::collections::HashMap<String, String>,
    #[serde(rename = "class")]
    pub class: models::SandboxClass,
    #[serde(rename = "limits")]
    pub limits: models::SandboxLimits,
    #[serde(rename = "diagnostics", skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<models::SandboxDiagnosticsRequest>,
    #[serde(rename = "memory_guard", skip_serializing_if = "Option::is_none")]
    pub memory_guard: Option<models::SandboxMemoryGuardRequest>,
    /// The memory backends the start accepts; none where the create's source policy keeps it local.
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
    #[serde(rename = "env", skip_serializing_if = "Option::is_none")]
    pub env: Option<std::collections::HashMap<String, String>>,
}

impl NodeWorkload {
    pub fn new(
        tenant_id: String,
        start: models::NodeStart,
        budget_ms: u64,
        effective_lifecycle: models::LifecyclePolicy,
        network: models::NodeNetworkInput,
        labels: std::collections::HashMap<String, String>,
        class: models::SandboxClass,
        limits: models::SandboxLimits,
        remote_memory: Vec<models::RemoteMemoryBackend>,
        rootfs: Vec<models::RootfsRealization>,
        archive_target: models::ArchiveTarget,
    ) -> NodeWorkload {
        NodeWorkload {
            restart_application: None,
            tenant_id,
            start,
            budget_ms,
            effective_lifecycle,
            network,
            labels,
            class,
            limits,
            diagnostics: None,
            memory_guard: None,
            remote_memory,
            rootfs,
            archive_target,
            archive_after_secs: None,
            replica_period_secs: None,
            env: None,
        }
    }
}
