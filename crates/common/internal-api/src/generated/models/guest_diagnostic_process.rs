// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuestDiagnosticProcess {
    #[serde(rename = "pid")]
    pub pid: u64,
    #[serde(rename = "ppid")]
    pub ppid: u64,
    #[serde(rename = "state")]
    pub state: String,
    #[serde(rename = "comm")]
    pub comm: String,
    #[serde(rename = "rss_bytes")]
    pub rss_bytes: u64,
    #[serde(rename = "cpu_ms")]
    pub cpu_ms: u64,
    #[serde(rename = "threads")]
    pub threads: u64,
    #[serde(rename = "oom_score_adj")]
    pub oom_score_adj: i32,
    #[serde(rename = "cmdline", skip_serializing_if = "Option::is_none")]
    pub cmdline: Option<String>,
}

impl GuestDiagnosticProcess {
    pub fn new(
        pid: u64,
        ppid: u64,
        state: String,
        comm: String,
        rss_bytes: u64,
        cpu_ms: u64,
        threads: u64,
        oom_score_adj: i32,
    ) -> GuestDiagnosticProcess {
        GuestDiagnosticProcess {
            pid,
            ppid,
            state,
            comm,
            rss_bytes,
            cpu_ms,
            threads,
            oom_score_adj,
            cmdline: None,
        }
    }
}
