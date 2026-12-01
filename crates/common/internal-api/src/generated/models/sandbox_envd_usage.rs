// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// SandboxEnvdUsage : The e2b daemon's own figures, for a sandbox whose template runs it: what e2b's metrics answer. A figure the daemon did not report is absent.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxEnvdUsage {
    #[serde(rename = "cpu_count")]
    pub cpu_count: u32,
    #[serde(rename = "cpu_used_pct")]
    pub cpu_used_pct: f32,
    #[serde(rename = "mem_total")]
    pub mem_total: u64,
    #[serde(rename = "mem_used")]
    pub mem_used: u64,
    #[serde(rename = "mem_cache", skip_serializing_if = "Option::is_none")]
    pub mem_cache: Option<u64>,
    #[serde(rename = "disk_used", skip_serializing_if = "Option::is_none")]
    pub disk_used: Option<u64>,
    #[serde(rename = "disk_total", skip_serializing_if = "Option::is_none")]
    pub disk_total: Option<u64>,
}

impl SandboxEnvdUsage {
    /// The e2b daemon's own figures, for a sandbox whose template runs it: what e2b's metrics answer. A figure the daemon did not report is absent.
    pub fn new(
        cpu_count: u32,
        cpu_used_pct: f32,
        mem_total: u64,
        mem_used: u64,
    ) -> SandboxEnvdUsage {
        SandboxEnvdUsage {
            cpu_count,
            cpu_used_pct,
            mem_total,
            mem_used,
            mem_cache: None,
            disk_used: None,
            disk_total: None,
        }
    }
}
