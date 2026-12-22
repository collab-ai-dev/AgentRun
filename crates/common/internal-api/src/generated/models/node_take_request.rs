// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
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
    #[serde(rename = "source_policy", skip_serializing_if = "Option::is_none")]
    pub source_policy: Option<models::SourcePolicy>,
    #[serde(
        rename = "replica_period_secs",
        skip_serializing_if = "Option::is_none"
    )]
    pub replica_period_secs: Option<u64>,
    #[serde(rename = "diagnostics", skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<models::SandboxDiagnosticsRequest>,
    #[serde(rename = "memory_guard", skip_serializing_if = "Option::is_none")]
    pub memory_guard: Option<models::SandboxMemoryGuardRequest>,
    #[serde(rename = "mounts", skip_serializing_if = "Option::is_none")]
    pub mounts: Option<Vec<models::NodeMountDeclaration>>,
    #[serde(rename = "live_fs", skip_serializing_if = "Option::is_none")]
    pub live_fs: Option<models::NodeLiveFs>,
    #[serde(rename = "toolkit_mounts", skip_serializing_if = "Option::is_none")]
    pub toolkit_mounts: Option<Vec<models::NodeToolkitMount>>,
    #[serde(rename = "export_path", skip_serializing_if = "Option::is_none")]
    pub export_path: Option<String>,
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
            source_policy: None,
            replica_period_secs: None,
            diagnostics: None,
            memory_guard: None,
            mounts: None,
            live_fs: None,
            toolkit_mounts: None,
            export_path: None,
        }
    }
}
