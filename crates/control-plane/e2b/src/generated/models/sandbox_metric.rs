// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct SandboxMetric {
    /// RFC 3339 in UTC with `Z`, whole seconds.
    #[serde(rename = "timestamp")]
    pub timestamp: String,
    /// The same second.
    #[serde(rename = "timestampUnix")]
    pub timestamp_unix: u64,
    #[serde(rename = "cpuCount")]
    pub cpu_count: u64,
    #[serde(rename = "cpuUsedPct")]
    pub cpu_used_pct: f64,
    #[serde(rename = "memUsed")]
    pub mem_used: u64,
    #[serde(rename = "memTotal")]
    pub mem_total: u64,
    /// 0 where the daemon did not report it.
    #[serde(rename = "memCache")]
    pub mem_cache: u64,
    /// 0 where the daemon did not report it.
    #[serde(rename = "diskUsed")]
    pub disk_used: u64,
    /// 0 where the daemon did not report it.
    #[serde(rename = "diskTotal")]
    pub disk_total: u64,
}

impl SandboxMetric {
    pub fn new(
        timestamp: String,
        timestamp_unix: u64,
        cpu_count: u64,
        cpu_used_pct: f64,
        mem_used: u64,
        mem_total: u64,
        mem_cache: u64,
        disk_used: u64,
        disk_total: u64,
    ) -> SandboxMetric {
        SandboxMetric {
            timestamp,
            timestamp_unix,
            cpu_count,
            cpu_used_pct,
            mem_used,
            mem_total,
            mem_cache,
            disk_used,
            disk_total,
        }
    }
}
