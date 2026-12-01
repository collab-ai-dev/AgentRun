// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// GuestDiagnosticGuard : What the agent's memory guard did since the guest booted. rescues counts the times it raised the workload's limit because nothing was left to kill; rescued says the limit is raised now.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuestDiagnosticGuard {
    #[serde(rename = "early_kills")]
    pub early_kills: u64,
    #[serde(rename = "rescues")]
    pub rescues: u64,
    #[serde(rename = "rescued")]
    pub rescued: bool,
    #[serde(rename = "early_kill")]
    pub early_kill: bool,
}

impl GuestDiagnosticGuard {
    /// What the agent's memory guard did since the guest booted. rescues counts the times it raised the workload's limit because nothing was left to kill; rescued says the limit is raised now.
    pub fn new(
        early_kills: u64,
        rescues: u64,
        rescued: bool,
        early_kill: bool,
    ) -> GuestDiagnosticGuard {
        GuestDiagnosticGuard {
            early_kills,
            rescues,
            rescued,
            early_kill,
        }
    }
}
