// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// GuestDiagnosticWorkload : The workload's cgroup in the guest. The counters are the guest kernel's, since it booted. kernel_bytes is the kernel memory reclaim cannot free.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GuestDiagnosticWorkload {
    #[serde(rename = "current_bytes")]
    pub current_bytes: u64,
    #[serde(rename = "limit_bytes")]
    pub limit_bytes: u64,
    #[serde(rename = "anon_bytes")]
    pub anon_bytes: u64,
    #[serde(rename = "file_bytes")]
    pub file_bytes: u64,
    #[serde(rename = "shmem_bytes")]
    pub shmem_bytes: u64,
    #[serde(rename = "kernel_bytes")]
    pub kernel_bytes: u64,
    #[serde(rename = "file_refaults")]
    pub file_refaults: u64,
    #[serde(rename = "major_faults")]
    pub major_faults: u64,
    #[serde(rename = "max_events")]
    pub max_events: u64,
    #[serde(rename = "oom_events")]
    pub oom_events: u64,
    #[serde(rename = "oom_kills")]
    pub oom_kills: u64,
}

impl GuestDiagnosticWorkload {
    /// The workload's cgroup in the guest. The counters are the guest kernel's, since it booted. kernel_bytes is the kernel memory reclaim cannot free.
    pub fn new(
        current_bytes: u64,
        limit_bytes: u64,
        anon_bytes: u64,
        file_bytes: u64,
        shmem_bytes: u64,
        kernel_bytes: u64,
        file_refaults: u64,
        major_faults: u64,
        max_events: u64,
        oom_events: u64,
        oom_kills: u64,
    ) -> GuestDiagnosticWorkload {
        GuestDiagnosticWorkload {
            current_bytes,
            limit_bytes,
            anon_bytes,
            file_bytes,
            shmem_bytes,
            kernel_bytes,
            file_refaults,
            major_faults,
            max_events,
            oom_events,
            oom_kills,
        }
    }
}
