//! The host proofs a node's decided capabilities give: what the capability matrix offers only
//! after a proof at start.

use agentrun_capability::{HostCapabilities, HostCapability};
use agentrun_vmm_ir::{HostProofs, KvmAbiClass};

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

/// The first host kernel on which a thread moves itself into a threaded cgroup through a
/// `cgroup.threads` another process opened, by writing `0`: how a vCPU thread joins its child.
pub const VCPU_SELF_MOVE_KERNEL: (u32, u32) = (6, 0);

/// What a Cloud Hypervisor node finds at its start of the host, its binary and its kernel: the
/// facts of a vCPU resize, found with no VM, and the answer of the memory resize proof, which
/// boots one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CloudHypervisorFacts {
    /// The qualified binary lists `vcpu_cgroup`: each vCPU thread moves itself into the child
    /// lent to it before its first guest instruction.
    pub vcpu_cgroup_feature: bool,
    /// A leaf of the node's tree takes a threaded `vcpus` child with the `cpu` controller, or why
    /// it does not.
    pub threaded_cpu: Result<(), String>,
    /// The host kernel's KVM ABI class, which names its release.
    pub kvm_abi: KvmAbiClass,
    /// A running guest plugged one memory step.
    pub memory_grow: bool,
    /// It unplugged the step again.
    pub memory_shrink: bool,
}

impl CloudHypervisorFacts {
    /// Whether a resizable VM may start: what was found, or why not.
    pub fn vcpu_resize(&self) -> Result<String, String> {
        if !self.vcpu_cgroup_feature {
            return Err("the binary does not list vcpu_cgroup".to_owned());
        }
        let (major, minor) = match self.kvm_abi {
            KvmAbiClass::Linux { major, minor, .. } => (major, minor),
            KvmAbiClass::None => return Err("the host runs no Linux KVM".to_owned()),
        };
        if (major, minor) < VCPU_SELF_MOVE_KERNEL {
            let (want_major, want_minor) = VCPU_SELF_MOVE_KERNEL;
            return Err(format!(
                "Linux {major}.{minor} moves no thread into a threaded cgroup by writing 0 to its \
                 cgroup.threads; Linux {want_major}.{want_minor} does"
            ));
        }
        if let Err(why) = &self.threaded_cpu {
            return Err(format!("the node's cgroup tree: {why}"));
        }
        Ok(format!(
            "the binary lists vcpu_cgroup, Linux {major}.{minor} moves a thread into a threaded \
             cgroup, and a leaf takes a threaded vcpus child with the cpu controller"
        ))
    }
}

/// The proofs of a Cloud Hypervisor node: the vCPU cgroup from the binary's `vcpu_cgroup`, a
/// threaded `cpu` controller under the node's leaves and the host kernel, with no VM (a vCPU
/// thread whose move fails stops before its first guest instruction, and the VM fails); a grow
/// and a shrink from the memory resize proof, a shrink only with the grow. The backend offers a
/// memory device and pmem over a served device with no proof, so neither is proved here.
pub fn cloud_hypervisor_proofs(facts: &CloudHypervisorFacts) -> HostProofs {
    HostProofs {
        vcpu_cgroup: facts.vcpu_resize().is_ok(),
        memory_grow: facts.memory_grow,
        memory_shrink: facts.memory_grow && facts.memory_shrink,
        memory_device: false,
        pmem_over_served_device: false,
    }
}

#[cfg(test)]
#[path = "proofs.test.rs"]
mod tests;
