// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// SandboxIdleReclaimRequest : When a Linux guest that rests gives back what its kernel caches for the workload: file names, inodes and clean pages. Absent, or after_secs 0, it never does. The next command that walks many files reads them again, which takes some 0.1 to 0.4 s longer for 100,000 files. A pause, a resume, a move and a fork keep the setting; a sandbox created from a snapshot has its own create's.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxIdleReclaimRequest {
    /// How long the workload rests before its caches go, and the least time between two reclaims. 0 is never.
    #[serde(rename = "after_secs")]
    pub after_secs: u32,
    /// How far the caches must have grown since the guest started, was restored or last gave back. Absent: 32.
    #[serde(rename = "min_growth_mib", skip_serializing_if = "Option::is_none")]
    pub min_growth_mib: Option<u32>,
    /// The most CPU that a resting workload uses, over each look: 10 s, or after_secs where that is less. Absent: 50.
    #[serde(rename = "max_cpu_millicores", skip_serializing_if = "Option::is_none")]
    pub max_cpu_millicores: Option<u32>,
}

impl SandboxIdleReclaimRequest {
    /// When a Linux guest that rests gives back what its kernel caches for the workload: file names, inodes and clean pages. Absent, or after_secs 0, it never does. The next command that walks many files reads them again, which takes some 0.1 to 0.4 s longer for 100,000 files. A pause, a resume, a move and a fork keep the setting; a sandbox created from a snapshot has its own create's.
    pub fn new(after_secs: u32) -> SandboxIdleReclaimRequest {
        SandboxIdleReclaimRequest {
            after_secs,
            min_growth_mib: None,
            max_cpu_millicores: None,
        }
    }
}
