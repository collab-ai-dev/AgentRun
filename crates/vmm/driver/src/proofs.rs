//! The host proofs a node's decided capabilities give: what the capability matrix offers only
//! after a proof at start.

use agentrun_capability::{HostCapabilities, HostCapability};
use agentrun_vmm_ir::HostProofs;

/// The proofs of a Firecracker node: the vCPU cgroup proof, a plugged and an unplugged memory
/// step, a memory device, and pmem over a served block device. A feature the process did not
/// decide, or decided off, is unproved, so each VM that needs it is refused `unsupported`.
pub fn firecracker_proofs(capabilities: &HostCapabilities) -> HostProofs {
    let on = |capability| capabilities.is_enabled(capability);
    let grow = on(HostCapability::FirecrackerMemoryHotplug);
    HostProofs {
        vcpu_cgroup: on(HostCapability::FirecrackerVcpuResize),
        memory_grow: grow,
        memory_shrink: grow && on(HostCapability::FirecrackerMemoryUnplug),
        memory_device: on(HostCapability::FirecrackerMemoryDevice),
        pmem_over_served_device: on(HostCapability::FirecrackerPmemDevice),
    }
}

#[cfg(test)]
#[path = "proofs.test.rs"]
mod tests;
