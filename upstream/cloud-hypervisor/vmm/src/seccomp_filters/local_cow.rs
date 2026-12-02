// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The calls the local COW engine makes on the VMM thread, where a drive
//! opens its delta and an update opens a child: the writer's lock, the
//! filesystem of the writer, the extents of a writer that allocates ahead,
//! and the identity of a device the chain stands on.

use seccompiler::SeccompCmpOp::Eq;
use seccompiler::{
    BackendError, SeccompCmpArgLen as ArgLen, SeccompCondition as Cond, SeccompRule,
};

/// `_IO(0x12, 94)`: whether a block device is read-only.
const BLKROGET: u64 = 0x125e;
/// `_IOR(0x12, 128, __u64)`: the sequence number of a block device's media.
const BLKGETDISKSEQ: u64 = 0x8008_1280;
/// `_IOR(0x12, 114, size_t)`: a block device's size in bytes.
const BLKGETSIZE64: u64 = 0x8008_1272;
/// `_IOWR('f', 11, struct fiemap)`: a file's extents.
const FS_IOC_FIEMAP: u64 = 0xc020_660b;

/// The ioctls the engine adds to the VMM thread.
pub(super) fn ioctl_rules() -> Result<Vec<SeccompRule>, BackendError> {
    [BLKROGET, BLKGETDISKSEQ, BLKGETSIZE64, FS_IOC_FIEMAP]
        .into_iter()
        .map(|request| SeccompRule::new(vec![Cond::new(1, ArgLen::Dword, Eq, request)?]))
        .collect()
}

#[cfg(test)]
mod tests {
    use hypervisor::HypervisorType;
    use seccompiler::SeccompAction;

    use super::*;
    use crate::seccomp_filters::{Thread, get_seccomp_filter};

    // BPF_JMP | BPF_JEQ | BPF_K: a comparison of the accumulator with a constant.
    const JEQ_K: u16 = 0x15;

    #[test]
    fn the_vmm_thread_names_what_the_engine_calls() {
        #[cfg(feature = "kvm")]
        let hypervisor = Some(HypervisorType::Kvm);
        #[cfg(all(not(feature = "kvm"), feature = "mshv"))]
        let hypervisor = Some(HypervisorType::Mshv);
        let filter = get_seccomp_filter(&SeccompAction::Trap, Thread::Vmm, hypervisor).unwrap();
        let names = |value: u64| {
            filter
                .iter()
                .any(|insn| insn.code == JEQ_K && u64::from(insn.k) == value)
        };
        for value in [BLKROGET, BLKGETDISKSEQ, BLKGETSIZE64, FS_IOC_FIEMAP] {
            assert!(names(value), "ioctl {value:#x} is not named");
        }
        for number in [libc::SYS_flock, libc::SYS_fstatfs] {
            assert!(names(number as u64), "system call {number} is not named");
        }
    }
}
