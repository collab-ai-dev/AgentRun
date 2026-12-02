// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! The vCPU IDs of a VM, limited to its vCPU count.
//!
//! Without a limit KVM sizes a VM's per-VM tables for `KVM_MAX_VCPU_IDS` IDs. With IPI
//! virtualization the first vCPU allocates a physically contiguous table for all of them (128
//! KiB, order 5), which fails with `ENOMEM` on a fragmented host. With the limit the table is one
//! page.

use kvm_bindings::{KVM_CAP_MAX_VCPU_ID, kvm_enable_cap};
use kvm_ioctls::VmFd;

/// Enables `KVM_CAP_MAX_VCPU_ID` with `count`, before the VM's first vCPU exists.
///
/// A kernel without the capability (before 5.19) answers `EINVAL`, which is accepted: the VM then
/// pays the larger tables. Any other error is the caller's.
pub fn limit_vcpu_ids(fd: &VmFd, count: u8) -> Result<(), kvm_ioctls::Error> {
    let mut cap = kvm_enable_cap {
        cap: KVM_CAP_MAX_VCPU_ID,
        ..Default::default()
    };
    cap.args[0] = u64::from(count);
    match fd.enable_cap(&cap) {
        Ok(()) => Ok(()),
        Err(err) if err.errno() == libc::EINVAL => Ok(()),
        Err(err) => Err(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vstate::kvm::Kvm;
    use crate::vstate::vm::KvmVm;

    #[test]
    fn test_limit_vcpu_ids_before_the_first_vcpu() {
        let kvm = Kvm::new(vec![]).unwrap();
        let vm = KvmVm::new(kvm).unwrap();
        limit_vcpu_ids(vm.fd(), 2).unwrap();
        // The same limit again is accepted.
        limit_vcpu_ids(vm.fd(), 2).unwrap();
    }

    #[test]
    fn test_create_vcpus_within_the_limit() {
        // `create_vcpus` limits the IDs to the count before the first vCPU, and every vCPU of the
        // count is still created.
        let kvm = Kvm::new(vec![]).unwrap();
        let mut vm = KvmVm::new(kvm).unwrap();
        assert_eq!(vm.create_vcpus(2).unwrap().len(), 2);
    }
}
