// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// CreateSandboxRequest : Create a sandbox. Every create mints a fresh sandbox ID, so it takes no idempotency key.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateSandboxRequest {
    #[serde(rename = "source")]
    pub source: models::CreateSource,
    #[serde(rename = "delivery", skip_serializing_if = "Option::is_none")]
    pub delivery: Option<models::Delivery>,
    /// The application runs with this create's environment: a restore or a take of warm stock stops the template's application and starts it again. A boot starts it once with that environment, so the flag changes nothing there. A template that declares no application refuses it.
    #[serde(
        rename = "restart_application",
        skip_serializing_if = "Option::is_none"
    )]
    pub restart_application: Option<bool>,
    #[serde(rename = "lifecycle", skip_serializing_if = "Option::is_none")]
    pub lifecycle: Option<models::LifecycleRequest>,
    #[serde(rename = "network", skip_serializing_if = "Option::is_none")]
    pub network: Option<models::NetworkInput>,
    /// At most 128 string labels, and 16,384 bytes of names and values.
    #[serde(rename = "labels", skip_serializing_if = "Option::is_none")]
    pub labels: Option<std::collections::HashMap<String, String>>,
    #[serde(rename = "class", skip_serializing_if = "Option::is_none")]
    pub class: Option<models::SandboxClass>,
    #[serde(rename = "limits", skip_serializing_if = "Option::is_none")]
    pub limits: Option<models::LimitsRequest>,
    /// At most 128 names and 131,072 bytes of names and values. Never answered back.
    #[serde(rename = "env", skip_serializing_if = "Option::is_none")]
    pub env: Option<std::collections::HashMap<String, String>>,
    /// How long the caller waits for ready. Absent or above the ceiling: the ceiling, which is the deployment's wait budget and what the start is known to need: a boot, the template's readiness timeout; a restore, a synchronous after_restore hook, and with `restart_application` the application's stop and readiness timeouts.
    #[serde(rename = "timeout_secs", skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u64>,
    #[serde(rename = "mounts", skip_serializing_if = "Option::is_none")]
    pub mounts: Option<Vec<models::MountDeclaration>>,
    #[serde(rename = "live_fs", skip_serializing_if = "Option::is_none")]
    pub live_fs: Option<models::LiveFs>,
    #[serde(rename = "toolkits", skip_serializing_if = "Option::is_none")]
    pub toolkits: Option<Vec<models::ToolkitMountRequest>>,
    /// The export path.
    #[serde(rename = "exports", skip_serializing_if = "Option::is_none")]
    pub exports: Option<String>,
    #[serde(rename = "data_disk", skip_serializing_if = "Option::is_none")]
    pub data_disk: Option<models::DataDisk>,
    #[serde(rename = "disk_versions", skip_serializing_if = "Option::is_none")]
    pub disk_versions: Option<models::DiskVersionsRequest>,
    #[serde(rename = "diagnostics", skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<models::SandboxDiagnosticsRequest>,
    #[serde(rename = "memory_guard", skip_serializing_if = "Option::is_none")]
    pub memory_guard: Option<models::SandboxMemoryGuardRequest>,
    #[serde(rename = "idle_reclaim", skip_serializing_if = "Option::is_none")]
    pub idle_reclaim: Option<models::SandboxIdleReclaimRequest>,
    #[serde(rename = "source_policy", skip_serializing_if = "Option::is_none")]
    pub source_policy: Option<models::SourcePolicy>,
}

impl std::fmt::Debug for CreateSandboxRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CreateSandboxRequest")
            .field("source", &self.source)
            .field("delivery", &self.delivery)
            .field("restart_application", &self.restart_application)
            .field("lifecycle", &self.lifecycle)
            .field("network", &self.network)
            .field("labels", &self.labels)
            .field("class", &self.class)
            .field("limits", &self.limits)
            .field("env", &self.env.as_ref().map(|_| "(secret)"))
            .field("timeout_secs", &self.timeout_secs)
            .field("mounts", &self.mounts)
            .field("live_fs", &self.live_fs)
            .field("toolkits", &self.toolkits)
            .field("exports", &self.exports)
            .field("data_disk", &self.data_disk)
            .field("disk_versions", &self.disk_versions)
            .field("diagnostics", &self.diagnostics)
            .field("memory_guard", &self.memory_guard)
            .field("idle_reclaim", &self.idle_reclaim)
            .field("source_policy", &self.source_policy)
            .finish()
    }
}

impl CreateSandboxRequest {
    /// Create a sandbox. Every create mints a fresh sandbox ID, so it takes no idempotency key.
    pub fn new(source: models::CreateSource) -> CreateSandboxRequest {
        CreateSandboxRequest {
            source,
            delivery: None,
            restart_application: None,
            lifecycle: None,
            network: None,
            labels: None,
            class: None,
            limits: None,
            env: None,
            timeout_secs: None,
            mounts: None,
            live_fs: None,
            toolkits: None,
            exports: None,
            data_disk: None,
            disk_versions: None,
            diagnostics: None,
            memory_guard: None,
            idle_reclaim: None,
            source_policy: None,
        }
    }
}
