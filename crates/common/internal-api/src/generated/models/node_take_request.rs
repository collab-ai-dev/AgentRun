// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeTakeRequest {
    #[serde(
        rename = "restart_application",
        skip_serializing_if = "Option::is_none"
    )]
    pub restart_application: Option<bool>,
    #[serde(rename = "env", skip_serializing_if = "Option::is_none")]
    pub env: Option<std::collections::HashMap<String, String>>,
    #[serde(rename = "budget_ms", skip_serializing_if = "Option::is_none")]
    pub budget_ms: Option<u64>,
    #[serde(rename = "request_id")]
    pub request_id: agentrun_identity::Uuid,
    #[serde(rename = "expected_instance", skip_serializing_if = "Option::is_none")]
    pub expected_instance: Option<models::NodeInstanceKey>,
    #[serde(rename = "operation_id")]
    pub operation_id: agentrun_identity::Uuid,
    #[serde(rename = "tenant_id")]
    pub tenant_id: String,
    #[serde(rename = "key")]
    pub key: String,
    #[serde(rename = "resources")]
    pub resources: models::ResourceRequest,
    #[serde(rename = "effective_lifecycle")]
    pub effective_lifecycle: models::LifecyclePolicy,
    #[serde(rename = "network")]
    pub network: models::NodeNetworkInput,
    #[serde(rename = "labels")]
    pub labels: std::collections::HashMap<String, String>,
    #[serde(
        rename = "replica_period_secs",
        skip_serializing_if = "Option::is_none"
    )]
    pub replica_period_secs: Option<u64>,
    #[serde(rename = "diagnostics", skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<models::SandboxDiagnosticsRequest>,
    #[serde(rename = "memory_guard", skip_serializing_if = "Option::is_none")]
    pub memory_guard: Option<models::SandboxMemoryGuardRequest>,
    #[serde(rename = "idle_reclaim", skip_serializing_if = "Option::is_none")]
    pub idle_reclaim: Option<models::SandboxIdleReclaimRequest>,
    #[serde(rename = "mounts", skip_serializing_if = "Option::is_none")]
    pub mounts: Option<Vec<models::NodeMountDeclaration>>,
    #[serde(rename = "live_fs", skip_serializing_if = "Option::is_none")]
    pub live_fs: Option<models::NodeLiveFs>,
    #[serde(rename = "toolkit_mounts", skip_serializing_if = "Option::is_none")]
    pub toolkit_mounts: Option<Vec<models::NodeToolkitMount>>,
    #[serde(rename = "export_path", skip_serializing_if = "Option::is_none")]
    pub export_path: Option<String>,
}

impl std::fmt::Debug for NodeTakeRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NodeTakeRequest")
            .field("restart_application", &self.restart_application)
            .field("env", &self.env.as_ref().map(|_| "(secret)"))
            .field("budget_ms", &self.budget_ms)
            .field("request_id", &self.request_id)
            .field("expected_instance", &self.expected_instance)
            .field("operation_id", &self.operation_id)
            .field("tenant_id", &self.tenant_id)
            .field("key", &self.key)
            .field("resources", &self.resources)
            .field("effective_lifecycle", &self.effective_lifecycle)
            .field("network", &self.network)
            .field("labels", &self.labels)
            .field("replica_period_secs", &self.replica_period_secs)
            .field("diagnostics", &self.diagnostics)
            .field("memory_guard", &self.memory_guard)
            .field("idle_reclaim", &self.idle_reclaim)
            .field("mounts", &self.mounts)
            .field("live_fs", &self.live_fs)
            .field("toolkit_mounts", &self.toolkit_mounts)
            .field("export_path", &self.export_path)
            .finish()
    }
}

impl NodeTakeRequest {
    pub fn new(
        request_id: agentrun_identity::Uuid,
        operation_id: agentrun_identity::Uuid,
        tenant_id: String,
        key: String,
        resources: models::ResourceRequest,
        effective_lifecycle: models::LifecyclePolicy,
        network: models::NodeNetworkInput,
        labels: std::collections::HashMap<String, String>,
    ) -> NodeTakeRequest {
        NodeTakeRequest {
            restart_application: None,
            env: None,
            budget_ms: None,
            request_id,
            expected_instance: None,
            operation_id,
            tenant_id,
            key,
            resources,
            effective_lifecycle,
            network,
            labels,
            replica_period_secs: None,
            diagnostics: None,
            memory_guard: None,
            idle_reclaim: None,
            mounts: None,
            live_fs: None,
            toolkit_mounts: None,
            export_path: None,
        }
    }
}
