// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! The TSC rate of a restored VM where KVM cannot scale it.
//!
//! A host without `KVM_CAP_TSC_CONTROL` (a PVM host among them) refuses `KVM_SET_TSC_KHZ`, so a
//! restore whose snapshot's TSC frequency differs from the host's beyond the tolerance failed.
//! There the vCPUs keep the host's rate; the guest keeps time through kvm-clock.

use std::sync::Once;

use kvm_ioctls::{Cap, Kvm as KvmFd};

use crate::logger::warn;

static WARNED: Once = Once::new();

/// Whether `KVM_SET_TSC_KHZ` may scale the TSC on this host. Where it may not, warns once that
/// the restored vCPUs keep the host's rate.
pub fn may_scale_tsc(kvm: &KvmFd, state_tsc_khz: u32) -> bool {
    if kvm.check_extension(Cap::TscControl) {
        return true;
    }
    WARNED.call_once(|| {
        warn!(
            "KVM cannot scale the TSC (no KVM_CAP_TSC_CONTROL): the restored vCPUs keep the \
             host's TSC rate instead of the snapshot's {state_tsc_khz} kHz"
        );
    });
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_may_scale_tsc_follows_the_capability() {
        let kvm = KvmFd::new().unwrap();
        assert_eq!(
            may_scale_tsc(&kvm, 1_000_000),
            kvm.check_extension(Cap::TscControl)
        );
    }
}
