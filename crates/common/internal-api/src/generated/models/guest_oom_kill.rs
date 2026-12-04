// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// GuestOomKill : A process the guest's OOM handling ended, at at_unix_ms by the guest's clock. scope cgroup: the workload reached the limit of its cgroup, the guest's memory less a reserve. scope guest: the guest as a whole ran out of memory. scope early: the guest's agent ended it before the kernel would, at that limit or while the workload's file pages churned.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuestOomKill {
    #[serde(rename = "pid")]
    pub pid: u64,
    #[serde(rename = "process")]
    pub process: String,
    #[serde(rename = "at_unix_ms")]
    pub at_unix_ms: u64,
    #[serde(rename = "scope")]
    pub scope: Scope,
    #[serde(rename = "rss_bytes", skip_serializing_if = "Option::is_none")]
    pub rss_bytes: Option<u64>,
}

impl GuestOomKill {
    /// A process the guest's OOM handling ended, at at_unix_ms by the guest's clock. scope cgroup: the workload reached the limit of its cgroup, the guest's memory less a reserve. scope guest: the guest as a whole ran out of memory. scope early: the guest's agent ended it before the kernel would, at that limit or while the workload's file pages churned.
    pub fn new(pid: u64, process: String, at_unix_ms: u64, scope: Scope) -> GuestOomKill {
        GuestOomKill {
            pid,
            process,
            at_unix_ms,
            scope,
            rss_bytes: None,
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
pub enum Scope {
    #[serde(rename = "cgroup")]
    Cgroup,
    #[serde(rename = "guest")]
    Guest,
    #[serde(rename = "early")]
    Early,
}

impl Default for Scope {
    fn default() -> Scope {
        Self::Cgroup
    }
}
