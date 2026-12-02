// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A restored guest's clock continues from its saved value.
//!
//! With `clock_continues`, a restore keeps the guest's saved clock as it was
//! saved: on x86_64 the saved kvm-clock is set without its wall-time flag,
//! so KVM neither advances the clock nor the restore the TSC by the time the
//! snapshot lay stored; on aarch64 the virtual counter takes its saved value.
//! A guest whose agent sets the wall clock itself then serves its devices at
//! once instead of first running the timers of the hours it slept.

#[cfg(all(target_arch = "x86_64", feature = "kvm"))]
use hypervisor::ClockData;
use hypervisor::ClockState;
#[cfg(all(target_arch = "x86_64", feature = "kvm"))]
use hypervisor::kvm::kvm_bindings::KVM_CLOCK_REALTIME;
use log::info;

use crate::restore_options;

/// The saved clock a restore sets.
pub(super) fn adjust(state: ClockState) -> ClockState {
    if restore_options::with(|o| o.named.clock_continues) != Some(true) {
        return state;
    }
    info!("Restore: the guest's clock continues from its saved value");
    continue_from_saved(state)
}

#[cfg(target_arch = "x86_64")]
fn continue_from_saved(mut state: ClockState) -> ClockState {
    #[cfg(feature = "kvm")]
    #[allow(irrefutable_let_patterns)]
    if let ClockData::Kvm(data) = &mut state.data {
        data.flags &= !KVM_CLOCK_REALTIME;
    }
    state
}

#[cfg(all(target_arch = "aarch64", feature = "kvm"))]
fn continue_from_saved(mut state: ClockState) -> ClockState {
    // The restore advances the counter by the wall time since this instant:
    // none, so the counter takes its saved value.
    state.host_realtime_ns = u64::MAX;
    state
}

#[cfg(not(any(target_arch = "x86_64", all(target_arch = "aarch64", feature = "kvm"))))]
fn continue_from_saved(state: ClockState) -> ClockState {
    state
}
