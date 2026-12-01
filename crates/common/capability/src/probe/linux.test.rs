//! These tests call the running Linux kernel: they need Linux system calls, `/proc` and `/sys`.

use super::*;
use crate::probe::{ProbeContext, Prober};

#[test]
fn a_system_call_that_answers_is_present() {
    assert!(syscall_exists("x", 0, &[]).present);
    assert!(syscall_exists("x", 5, &[]).present);
}

#[test]
fn every_probe_answers_without_panicking() {
    let prober = HostProber::new(ProbeContext::default());
    for &capability in crate::HostCapability::ALL {
        let outcome = prober.probe(capability);
        assert!(!outcome.found.is_empty(), "{capability}");
    }
    let _ = prober.warnings();
}

#[test]
fn the_interfaces_every_supported_kernel_has_are_present() {
    // close_range is old enough that no qualified kernel lacks it; seccomp filters of a
    // container may refuse the newer calls, so only this one is asserted.
    let outcome = close_range();
    assert!(outcome.present, "{outcome}");
    let pagemap = pagemap_scan();
    assert!(!pagemap.found.is_empty());
}

#[test]
fn a_supplied_proof_answers_a_proof_only_capability() {
    let prober = HostProber::new(ProbeContext::default()).with_proof(
        C::FirecrackerMemoryRuns,
        ProbeOutcome::present("the VMM refused the file"),
    );
    assert_eq!(
        prober.probe(C::FirecrackerMemoryRuns),
        ProbeOutcome::present("the VMM refused the file")
    );
    assert!(
        !HostProber::new(ProbeContext::default())
            .probe(C::FirecrackerMemoryRuns)
            .present
    );
}
