// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use crate::models;
use serde::{Deserialize, Serialize};

/// SandboxGuestUsage : The guest's own view of itself, as its agent reads it. oom_kills counts the processes the guest kernel's OOM killer ended since the guest booted; recent_oom_kills holds the latest of them, oldest first. supervised holds what the agent did with each application it keeps alive. hooks holds the latest run of each of the template's hooks.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxGuestUsage {
    #[serde(rename = "uptime_us")]
    pub uptime_us: u64,
    #[serde(rename = "process_count")]
    pub process_count: u64,
    #[serde(rename = "load1_milli")]
    pub load1_milli: u64,
    #[serde(rename = "mem_total_bytes")]
    pub mem_total_bytes: u64,
    #[serde(rename = "mem_available_bytes")]
    pub mem_available_bytes: u64,
    #[serde(rename = "oom_kills")]
    pub oom_kills: u64,
    #[serde(rename = "recent_oom_kills")]
    pub recent_oom_kills: Vec<models::GuestOomKill>,
    #[serde(rename = "supervised")]
    pub supervised: Vec<models::GuestSupervisedCommand>,
    #[serde(rename = "hooks", skip_serializing_if = "Option::is_none")]
    pub hooks: Option<Vec<models::GuestHookRun>>,
}

impl SandboxGuestUsage {
    /// The guest's own view of itself, as its agent reads it. oom_kills counts the processes the guest kernel's OOM killer ended since the guest booted; recent_oom_kills holds the latest of them, oldest first. supervised holds what the agent did with each application it keeps alive. hooks holds the latest run of each of the template's hooks.
    pub fn new(
        uptime_us: u64,
        process_count: u64,
        load1_milli: u64,
        mem_total_bytes: u64,
        mem_available_bytes: u64,
        oom_kills: u64,
        recent_oom_kills: Vec<models::GuestOomKill>,
        supervised: Vec<models::GuestSupervisedCommand>,
    ) -> SandboxGuestUsage {
        SandboxGuestUsage {
            uptime_us,
            process_count,
            load1_milli,
            mem_total_bytes,
            mem_available_bytes,
            oom_kills,
            recent_oom_kills,
            supervised,
            hooks: None,
        }
    }
}
