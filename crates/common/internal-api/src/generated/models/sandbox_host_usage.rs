// Generated from specs/openapi/internal.yaml by `npm run codegen`. Never edit by hand.

use serde::{Deserialize, Serialize};

/// SandboxHostUsage : The sandbox's VMM as its cgroup on the node counts it. memory_bytes includes page cache the VMM read in first, which other sandboxes may share. The io counters are absent on a node whose cgroups do not delegate the io controller.
#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxHostUsage {
    #[serde(rename = "cpu_usec")]
    pub cpu_usec: u64,
    #[serde(rename = "memory_bytes")]
    pub memory_bytes: u64,
    #[serde(rename = "memory_peak_bytes", skip_serializing_if = "Option::is_none")]
    pub memory_peak_bytes: Option<u64>,
    #[serde(rename = "io_read_bytes", skip_serializing_if = "Option::is_none")]
    pub io_read_bytes: Option<u64>,
    #[serde(rename = "io_write_bytes", skip_serializing_if = "Option::is_none")]
    pub io_write_bytes: Option<u64>,
}

impl SandboxHostUsage {
    /// The sandbox's VMM as its cgroup on the node counts it. memory_bytes includes page cache the VMM read in first, which other sandboxes may share. The io counters are absent on a node whose cgroups do not delegate the io controller.
    pub fn new(cpu_usec: u64, memory_bytes: u64) -> SandboxHostUsage {
        SandboxHostUsage {
            cpu_usec,
            memory_bytes,
            memory_peak_bytes: None,
            io_read_bytes: None,
            io_write_bytes: None,
        }
    }
}
