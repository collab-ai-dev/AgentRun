// Generated from specs/openapi/public.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// CreateSandboxRequest : Create a sandbox. Every create mints a fresh sandbox ID, so it takes no idempotency key.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateSandboxRequest {
    #[serde(rename = "source")]
    pub source: models::CreateSource,
    #[serde(rename = "delivery", skip_serializing_if = "Option::is_none")]
    pub delivery: Option<models::Delivery>,
    /// Replace the template's application after a restore or a take.
    #[serde(
        rename = "restart_application",
        skip_serializing_if = "Option::is_none"
    )]
    pub restart_application: Option<bool>,
    #[serde(rename = "lifecycle", skip_serializing_if = "Option::is_none")]
    pub lifecycle: Option<models::LifecycleRequest>,
    #[serde(rename = "network", skip_serializing_if = "Option::is_none")]
    pub network: Option<models::NetworkInput>,
    /// At most 128 string labels.
    #[serde(rename = "labels", skip_serializing_if = "Option::is_none")]
    pub labels: Option<std::collections::HashMap<String, String>>,
    #[serde(rename = "class", skip_serializing_if = "Option::is_none")]
    pub class: Option<models::SandboxClass>,
    #[serde(rename = "limits", skip_serializing_if = "Option::is_none")]
    pub limits: Option<models::LimitsRequest>,
    /// At most 128 names and 131,072 bytes of names and values. Never answered back.
    #[serde(rename = "env", skip_serializing_if = "Option::is_none")]
    pub env: Option<std::collections::HashMap<String, String>>,
    /// How long the caller waits for ready; the deployment's ceiling is the default.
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
    #[serde(rename = "diagnostics", skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<models::SandboxDiagnosticsRequest>,
    #[serde(rename = "memory_guard", skip_serializing_if = "Option::is_none")]
    pub memory_guard: Option<models::SandboxMemoryGuardRequest>,
    #[serde(rename = "source_policy", skip_serializing_if = "Option::is_none")]
    pub source_policy: Option<models::SourcePolicy>,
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
            diagnostics: None,
            memory_guard: None,
            source_policy: None,
        }
    }
}
