// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// SandboxMemoryGuardRequest : Whether the guest's memory guard ends a process before the kernel would: at the workload's limit, or while its file pages churn. Absent means the node's default. Off, the guard only raises the limit where nothing is left to end, and the kernel alone ends processes.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxMemoryGuardRequest {
    #[serde(rename = "early_kill")]
    pub early_kill: bool,
}

impl SandboxMemoryGuardRequest {
    /// Whether the guest's memory guard ends a process before the kernel would: at the workload's limit, or while its file pages churn. Absent means the node's default. Off, the guard only raises the limit where nothing is left to end, and the kernel alone ends processes.
    pub fn new(early_kill: bool) -> SandboxMemoryGuardRequest {
        SandboxMemoryGuardRequest { early_kill }
    }
}
