// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! The in-kernel interrupt controllers of a VM created ahead.
//!
//! On Linux 6.18 and later each registration on a VM's I/O bus frees the old bus after an SRCU
//! grace period the kernel does not hurry, and the next change of the VM's memory slots waits one
//! to three host ticks behind it: the four registrations of the interrupt controllers held a
//! restore's first vCPU 2.0 to 2.8 ms. A VM created ahead of its build therefore has its
//! interrupt controllers too, and the build creates them only where the VM has none.

use kvm_bindings::{KVM_IRQCHIP_PIC_MASTER, kvm_irqchip};

use crate::arch::KvmVmError;
use crate::vstate::vm::KvmVm;

/// Whether the VM has its in-kernel interrupt controllers: `KVM_GET_IRQCHIP` of the master PIC
/// answers.
pub fn has_irqchip(vm: &KvmVm) -> bool {
    let mut chip = kvm_irqchip {
        chip_id: KVM_IRQCHIP_PIC_MASTER,
        ..Default::default()
    };
    vm.fd().get_irqchip(&mut chip).is_ok()
}

/// Creates the VM's in-kernel interrupt controllers where it has none.
pub fn setup_irqchip_where_absent(vm: &KvmVm) -> Result<(), KvmVmError> {
    if has_irqchip(vm) {
        return Ok(());
    }
    vm.setup_irqchip()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vstate::vm::tests::setup_vm;

    #[test]
    fn test_irqchip_created_once() {
        let vm = setup_vm();
        assert!(!has_irqchip(&vm));
        setup_irqchip_where_absent(&vm).unwrap();
        assert!(has_irqchip(&vm));
        // A second build step finds it and creates none.
        setup_irqchip_where_absent(&vm).unwrap();
    }
}
