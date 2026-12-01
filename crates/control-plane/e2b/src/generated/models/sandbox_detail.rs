// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct SandboxDetail {
    /// The template version's artifact ID.
    #[serde(rename = "templateID")]
    pub template_id: String,
    #[serde(rename = "sandboxID")]
    pub sandbox_id: String,
    /// Always empty.
    #[serde(rename = "clientID")]
    pub client_id: String,
    /// RFC 3339 in UTC.
    #[serde(rename = "startedAt")]
    pub started_at: String,
    /// RFC 3339 in UTC.
    #[serde(rename = "endAt")]
    pub end_at: String,
    #[serde(rename = "cpuCount")]
    pub cpu_count: u64,
    #[serde(rename = "memoryMB")]
    pub memory_mb: u64,
    #[serde(rename = "diskSizeMB")]
    pub disk_size_mb: u64,
    /// The sandbox's labels. An empty map is absent.
    #[serde(rename = "metadata")]
    pub metadata: std::collections::HashMap<String, String>,
    #[serde(rename = "state")]
    pub state: models::SandboxState,
    #[serde(rename = "envdVersion")]
    pub envd_version: String,
    /// A fresh data-plane ticket for port 49983.
    #[serde(rename = "envdAccessToken")]
    pub envd_access_token: String,
    #[serde(rename = "domain")]
    pub domain: String,
    #[serde(rename = "lifecycle")]
    pub lifecycle: models::SandboxLifecycle,
}

impl SandboxDetail {
    pub fn new(
        template_id: String,
        sandbox_id: String,
        client_id: String,
        started_at: String,
        end_at: String,
        cpu_count: u64,
        memory_mb: u64,
        disk_size_mb: u64,
        metadata: std::collections::HashMap<String, String>,
        state: models::SandboxState,
        envd_version: String,
        envd_access_token: String,
        domain: String,
        lifecycle: models::SandboxLifecycle,
    ) -> SandboxDetail {
        SandboxDetail {
            template_id,
            sandbox_id,
            client_id,
            started_at,
            end_at,
            cpu_count,
            memory_mb,
            disk_size_mb,
            metadata,
            state,
            envd_version,
            envd_access_token,
            domain,
            lifecycle,
        }
    }
}
