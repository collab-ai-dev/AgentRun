// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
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
    #[serde(rename = "idle_reclaim", skip_serializing_if = "Option::is_none")]
    pub idle_reclaim: Option<models::SandboxIdleReclaimRequest>,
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

impl std::fmt::Debug for NodeWorkload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeWorkload")
            .field("restart_application", &self.restart_application)
            .field("tenant_id", &self.tenant_id)
            .field("start", &self.start)
            .field("budget_ms", &self.budget_ms)
            .field("effective_lifecycle", &self.effective_lifecycle)
            .field("network", &self.network)
            .field("labels", &self.labels)
            .field("class", &self.class)
            .field("limits", &self.limits)
            .field("diagnostics", &self.diagnostics)
            .field("memory_guard", &self.memory_guard)
            .field("idle_reclaim", &self.idle_reclaim)
            .field("remote_memory", &self.remote_memory)
            .field("rootfs", &self.rootfs)
            .field("archive_target", &self.archive_target)
            .field("archive_after_secs", &self.archive_after_secs)
            .field("replica_period_secs", &self.replica_period_secs)
            .field("env", &self.env.as_ref().map(|_| "(secret)"))
            .finish()
    }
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
            idle_reclaim: None,
            remote_memory,
            rootfs,
            archive_target,
            archive_after_secs: None,
            replica_period_secs: None,
            env: None,
        }
    }
}
