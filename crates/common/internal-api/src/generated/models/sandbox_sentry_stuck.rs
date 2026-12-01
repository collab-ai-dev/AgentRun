// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxSentryStuck {
    #[serde(rename = "stuck_ms")]
    pub stuck_ms: u64,
    #[serde(rename = "pid", skip_serializing_if = "Option::is_none")]
    pub pid: Option<i64>,
    #[serde(rename = "tid", skip_serializing_if = "Option::is_none")]
    pub tid: Option<i64>,
    #[serde(rename = "host_tid", skip_serializing_if = "Option::is_none")]
    pub host_tid: Option<i64>,
    #[serde(rename = "comm", skip_serializing_if = "Option::is_none")]
    pub comm: Option<String>,
    #[serde(rename = "call", skip_serializing_if = "Option::is_none")]
    pub call: Option<u64>,
    #[serde(rename = "request", skip_serializing_if = "Option::is_none")]
    pub request: Option<String>,
}

impl SandboxSentryStuck {
    pub fn new(stuck_ms: u64) -> SandboxSentryStuck {
        SandboxSentryStuck {
            stuck_ms,
            pid: None,
            tid: None,
            host_tid: None,
            comm: None,
            call: None,
            request: None,
        }
    }
}
