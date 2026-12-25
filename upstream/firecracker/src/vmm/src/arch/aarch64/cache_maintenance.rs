// Copyright 2026 The AgentRun Authors.
// SPDX-License-Identifier: Apache-2.0

//! A guest's cache maintenance by address on read-only memory that no stage 2 entry maps yet.
//!
//! A guest that maps a page as executable invalidates the instruction cache for it (`IC IVAU`), and
//! on a page of a read-only pmem device this may be the first access to the page. The architecture
//! reports a cache maintenance fault as a write, so KVM takes it for a write to a read-only slot,
//! finds no syndrome to decode it by, and fails `KVM_RUN` with `ENOSYS`: the guest is lost. (KVM
//! skips the same instruction itself where no slot holds the address.)
//!
//! With `KVM_CAP_ARM_NISV_TO_USER` KVM hands such an access to the VMM instead, which skips the
//! instruction. Nothing is lost by that: the guest cannot have written the page, so there is
//! nothing to clean, and KVM invalidates the instruction cache itself when it first maps a page as
//! executable. A CPU whose instruction fetches see data writes (`CTR_EL0.DIC`) has a guest that
//! issues none of these.

use kvm_bindings::{KVM_CAP_ARM_NISV_TO_USER, KVM_EXIT_ARM_NISV, KVMIO, kvm_enable_cap};
use kvm_ioctls::{VcpuFd, VmFd};
use vmm_sys_util::errno;
use vmm_sys_util::ioctl::ioctl_with_ref;
use vmm_sys_util::ioctl_iow_nr;

use super::regs::PC;
use crate::logger::{IncMetric, METRICS, error, warn};
use crate::vcpu::VcpuError;
use crate::vstate::vcpu::VcpuEmulation;

#[allow(missing_docs)]
mod ioctls {
    use super::*;
    ioctl_iow_nr!(KVM_ENABLE_CAP, KVMIO, 0xa3, kvm_enable_cap);
}

/// The exit of an access that KVM found no syndrome to decode by.
pub const EXIT: u32 = KVM_EXIT_ARM_NISV;

/// The syndrome's CM bit: the fault came from a cache maintenance or address translation
/// instruction. KVM keeps it in the syndrome it hands over; `DC ZVA`, which writes, never sets it.
const SYNDROME_CM: u64 = 1 << 8;

/// The length of an A64 instruction.
const INSTRUCTION_BYTES: u64 = 4;

/// Has KVM hand the accesses it cannot decode to the VMM. A KVM without the capability fails
/// `KVM_RUN` for them, as before.
pub fn hand_over(vm: &VmFd) {
    if vm.check_extension_raw(u64::from(KVM_CAP_ARM_NISV_TO_USER)) <= 0 {
        return;
    }
    let cap = kvm_enable_cap {
        cap: KVM_CAP_ARM_NISV_TO_USER,
        ..Default::default()
    };
    // SAFETY: The descriptor is a VM's, and the kernel only reads the struct, which outlives the
    // call.
    if unsafe { ioctl_with_ref(vm, ioctls::KVM_ENABLE_CAP(), &cap) } != 0 {
        warn!(
            "Failed to enable KVM_CAP_ARM_NISV_TO_USER: {}",
            errno::Error::last()
        );
    }
}

/// Handles [`EXIT`]: skips a cache maintenance instruction; any other access is an error.
pub fn skip(vcpu: &mut VcpuFd) -> Result<VcpuEmulation, VcpuError> {
    // SAFETY: KVM filled this member of the union: the exit reason says so.
    let access = unsafe { vcpu.get_kvm_run().__bindgen_anon_1.arm_nisv };
    if access.esr_iss & SYNDROME_CM == 0 {
        return Err(failed(format!(
            "KVM cannot decode the guest's access to {:#x} (syndrome {:#x})",
            access.fault_ipa, access.esr_iss
        )));
    }
    let mut pc = [0u8; 8];
    vcpu.get_one_reg(PC, &mut pc)
        .map_err(|err| failed(format!("Failed to read the PC: {err}")))?;
    let next = u64::from_le_bytes(pc).wrapping_add(INSTRUCTION_BYTES);
    vcpu.set_one_reg(PC, &next.to_le_bytes())
        .map_err(|err| failed(format!("Failed to set the PC: {err}")))?;
    Ok(VcpuEmulation::Handled)
}

fn failed(what: String) -> VcpuError {
    METRICS.vcpu.failures.inc();
    error!("{what}");
    VcpuError::FaultyKvmExit(what)
}

#[cfg(test)]
mod tests {
    use std::mem::offset_of;

    use kvm_bindings::{
        KVM_MEM_READONLY, KVM_REG_ARM_CORE, KVM_REG_ARM64, KVM_REG_SIZE_U64,
        kvm_userspace_memory_region, user_pt_regs,
    };

    use super::*;
    use crate::arch::aarch64::regs::arm64_core_reg_id;
    use crate::vstate::memory::{Bytes, GuestAddress};
    use crate::vstate::vcpu::Vcpu;
    use crate::vstate::vcpu::tests::setup_vcpu;
    use crate::vstate::vm::KvmVm;

    const RAM_SIZE: usize = 0x4000;
    const ENTRY: u64 = 0x1000;
    /// Where the read-only slot starts, outside the RAM.
    const READ_ONLY: u64 = 0x8_0000;
    const SLOT_SIZE: usize = 0x1_0000;

    /// The host memory of the slot.
    struct Mapping(*mut libc::c_void);

    impl Drop for Mapping {
        fn drop(&mut self) {
            // SAFETY: The mapping is this struct's, made with this size.
            unsafe { libc::munmap(self.0, SLOT_SIZE) };
        }
    }

    /// A guest at EL1 with its MMU off that runs `code`, and a read-only slot no one has read.
    fn guest(code: &[u32]) -> (KvmVm, Vcpu, Mapping) {
        let (vm, vcpu) = setup_vcpu(RAM_SIZE);
        // SAFETY: A new anonymous mapping at an address of the kernel's choice.
        let host = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                SLOT_SIZE,
                libc::PROT_READ,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )
        };
        assert_ne!(host, libc::MAP_FAILED);
        vm.set_user_memory_region(kvm_userspace_memory_region {
            slot: 20,
            flags: KVM_MEM_READONLY,
            guest_phys_addr: READ_ONLY,
            memory_size: SLOT_SIZE as u64,
            userspace_addr: host as u64,
        })
        .unwrap();
        let bytes: Vec<u8> = code.iter().flat_map(|word| word.to_le_bytes()).collect();
        vm.guest_memory()
            .write_slice(&bytes, GuestAddress(ENTRY))
            .unwrap();
        vcpu.kvm_vcpu
            .fd
            .set_one_reg(PC, &ENTRY.to_le_bytes())
            .unwrap();
        (vm, vcpu, Mapping(host))
    }

    fn register(vcpu: &Vcpu, index: usize) -> u64 {
        let id = arm64_core_reg_id!(
            KVM_REG_SIZE_U64,
            offset_of!(user_pt_regs, regs) + index * 8
        );
        let mut value = [0u8; 8];
        vcpu.kvm_vcpu.fd.get_one_reg(id, &mut value).unwrap();
        u64::from_le_bytes(value)
    }

    #[test]
    fn a_guest_maintains_the_caches_of_a_read_only_page_it_never_read() {
        let (_vm, mut vcpu, _mapping) = guest(&[
            0xd2a0_0100, // mov x0, #0x80000
            0xd280_0002, // mov x2, #0
            0xd50b_7520, // ic ivau, x0
            0x9100_0442, // add x2, x2, #1
            0xd50b_7b20, // dc cvau, x0
            0x9100_0442, // add x2, x2, #1
            0xd50b_7e20, // dc civac, x0
            0x9100_0442, // add x2, x2, #1
            0xd290_0003, // mov x3, #0x8000 (outside every slot)
            0x3900_0062, // strb w2, [x3]
            0x1400_0000, // b .
        ]);
        // At most one exit for each instruction, then the store's.
        for _ in 0..4 {
            assert_eq!(vcpu.run_emulation().unwrap(), VcpuEmulation::Handled);
            if register(&vcpu, 2) == 3 {
                return;
            }
        }
        panic!("the guest passed {} instructions of 3", register(&vcpu, 2));
    }

    #[test]
    fn a_store_to_a_read_only_page_that_kvm_cannot_decode_ends_the_vcpu() {
        let (_vm, mut vcpu, _mapping) = guest(&[
            0xd2a0_0100, // mov x0, #0x80000
            0xa900_0801, // stp x1, x2, [x0]
            0x1400_0000, // b .
        ]);
        let err = vcpu.run_emulation().unwrap_err().to_string();
        assert!(err.contains("access to 0x80000"), "{err}");
    }
}
