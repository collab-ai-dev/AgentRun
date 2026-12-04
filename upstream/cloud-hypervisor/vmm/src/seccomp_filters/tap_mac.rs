// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! No filter of the VMM lets a thread set a network interface's hardware
//! address. A manager lends the VMM a queue of a TAP it reuses for later
//! guests, and the tun driver checks no capability for `SIOCSIFHWADDR` on an
//! attached queue, so a VMM taken over by its guest could otherwise change
//! the address of a TAP that outlives it. Threads the VMM thread starts
//! inherit its filter.

use hypervisor::HypervisorType;
use seccompiler::SeccompAction;

use super::{Thread, get_seccomp_filter};

// BPF_JMP | BPF_JEQ | BPF_K: a comparison of the accumulator with a constant.
const JEQ_K: u16 = 0x15;

fn compares_with(thread: Thread, value: u32) -> bool {
    #[cfg(feature = "kvm")]
    let hypervisor = Some(HypervisorType::Kvm);
    #[cfg(all(not(feature = "kvm"), feature = "mshv"))]
    let hypervisor = Some(HypervisorType::Mshv);
    let filter = get_seccomp_filter(&SeccompAction::Trap, thread, hypervisor).unwrap();
    filter
        .iter()
        .any(|insn| insn.code == JEQ_K && insn.k == value)
}

#[test]
fn no_thread_may_set_a_hardware_address() {
    let siocsifhwaddr = libc::SIOCSIFHWADDR as u32;
    for thread in [
        Thread::Main,
        Thread::HttpApi,
        Thread::EventMonitor,
        Thread::MigrationWorker,
        Thread::MigrationTcpWorker,
        Thread::SignalHandler,
        Thread::Vcpu,
        Thread::Vmm,
        Thread::PtyForeground,
        Thread::SerialManager,
        Thread::MigrateSendPostcopy,
    ] {
        assert!(
            !compares_with(thread, siocsifhwaddr),
            "a filter lets SIOCSIFHWADDR through"
        );
    }
}

#[test]
fn the_vmm_thread_still_reads_a_hardware_address() {
    // The scan finds ioctl numbers the filter does name.
    assert!(compares_with(Thread::Vmm, libc::SIOCGIFHWADDR as u32));
}
