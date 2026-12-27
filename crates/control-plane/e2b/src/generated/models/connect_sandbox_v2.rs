// Generated from specs/openapi/e2b.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectSandboxV2 {
    /// Seconds from now; 0 changes nothing. At most 604,800 where it extends.
    #[serde(rename = "timeout", skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,
    /// False resumes a paused sandbox by a boot of its disk: refused where the pause kept the memory. A running sandbox goes on.
    #[serde(rename = "memory", skip_serializing_if = "Option::is_none")]
    pub memory: Option<bool>,
    /// The vCPUs a paused sandbox resumes with; a running one goes on with its own.
    #[serde(rename = "cpuCount", skip_serializing_if = "Option::is_none")]
    pub cpu_count: Option<u64>,
    /// The memory in MiB a paused sandbox resumes with; a running one goes on with its own.
    #[serde(rename = "memoryMB", skip_serializing_if = "Option::is_none")]
    pub memory_mb: Option<u64>,
}

impl ConnectSandboxV2 {
    pub fn new() -> ConnectSandboxV2 {
        ConnectSandboxV2 {
            timeout: None,
            memory: None,
            cpu_count: None,
            memory_mb: None,
        }
    }
}
