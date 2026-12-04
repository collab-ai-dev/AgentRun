// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! The KVM VM a process creates ahead of its build.
//!
//! Creating a KVM VM registers its MMU notifier, and the kernel then takes every lock of the
//! process's mappings under one host-wide mutex. A VM created after the memory file is mapped
//! waits for that file's lock while it holds the mutex. So a restore first makes sure a VM with
//! its snapshot's capability modifiers is kept, replacing a kept VM of other modifiers, and only
//! then maps its memory; the build takes the kept VM. One process-wide slot owns the `/dev/kvm`
//! and VM descriptors until the build takes them. A VM that cannot be created ahead is left to
//! the build, which reports the upstream error.
//!
//! A process started with `--create-vm-ahead` creates its VM as it starts, with no capability
//! modifier, before its API serves a request, so a pooled process does that work off the request's
//! path; a boot or a restore takes it where the modifiers are equal.

use std::sync::Mutex;

use crate::cpu_config::templates::KvmCapability;
use crate::logger::warn;
use crate::vstate::kvm::Kvm;
use crate::vstate::vm::KvmVm;

/// The VM kept for the build, with the capability modifiers it was created with.
static KEPT: Mutex<Option<(Vec<KvmCapability>, KvmVm)>> = Mutex::new(None);

fn create(modifiers: &[KvmCapability]) -> Option<KvmVm> {
    let kvm = match Kvm::new(modifiers.to_vec()) {
        Ok(kvm) => kvm,
        Err(err) => {
            warn!("Cannot open KVM ahead of the build: {err}");
            return None;
        }
    };
    match KvmVm::new(kvm) {
        Ok(vm) => {
            // On x86_64 the VM made ahead has its in-kernel interrupt controllers; where they
            // cannot be made, the build makes them.
            #[cfg(target_arch = "x86_64")]
            if let Err(err) = vm.setup_irqchip() {
                warn!("Cannot create the interrupt controllers ahead of the build: {err}");
            }
            Some(vm)
        }
        Err(err) => {
            warn!("Cannot create the KVM VM ahead of the build: {err}");
            None
        }
    }
}

/// Makes sure a VM of `modifiers` is kept: an equal kept VM stays, one of other modifiers is
/// replaced. A VM that cannot be created is left to the build.
pub fn keep_for(modifiers: &[KvmCapability]) {
    let mut kept = KEPT.lock().expect("Poisoned lock");
    if kept.as_ref().is_some_and(|(kept, _)| kept == modifiers) {
        return;
    }
    // The VM of other modifiers is closed before the new one is created.
    *kept = None;
    *kept = create(modifiers).map(|vm| (modifiers.to_vec(), vm));
}

/// Takes the kept VM where it was created with `modifiers`; a kept VM of other modifiers stays.
pub fn take(modifiers: &[KvmCapability]) -> Option<KvmVm> {
    let mut kept = KEPT.lock().expect("Poisoned lock");
    if kept.as_ref().is_some_and(|(kept, _)| kept == modifiers) {
        return kept.take().map(|(_, vm)| vm);
    }
    None
}

/// `--create-vm-ahead`: creates the process's VM as it starts, with no capability modifier. A VM
/// that cannot be created is left to the build; the process goes on.
pub fn create_ahead() {
    keep_for(&[]);
}

/// Whether a VM is kept.
pub fn is_kept() -> bool {
    KEPT.lock().expect("Poisoned lock").is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_keep_and_take() {
        assert!(take(&[]).is_none());
        keep_for(&[]);
        assert!(is_kept());
        // A VM of other modifiers is not taken, and stays kept.
        let other = [KvmCapability::Remove(kvm_bindings::KVM_CAP_IOEVENTFD)];
        assert!(take(&other).is_none());
        assert!(is_kept());
        let vm = take(&[]).unwrap();
        assert!(!is_kept());
        drop(vm);

        // A restore of other modifiers replaces the kept VM.
        keep_for(&[]);
        keep_for(&other);
        assert!(take(&[]).is_none());
        take(&other).unwrap();
    }
}
