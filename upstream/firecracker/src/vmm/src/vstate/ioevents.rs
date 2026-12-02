// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! The order of a restore's KVM registrations: every memory slot before any ioeventfd.
//!
//! On Linux 6.18 and later each registration on a VM's I/O bus frees the old bus after an SRCU
//! grace period the kernel does not hurry, and the next change of the VM's memory slots waits one
//! to three host ticks behind it: pmem slots waited 0.3 to 2.9 ms behind earlier ioeventfds. While
//! a restore brings its devices back, the VMM keeps each MMIO ioeventfd a PCI transport asks for
//! (a duplicate of its eventfd), and registers them all, in request order, after the last device;
//! the duplicates close once registered. No vCPU runs before the restore ends, so no guest write to
//! a notify address is lost. Outside a restore (boot, hotplug) each registers at once. A
//! registration error fails the restore; a failed restore drops what it kept.

use std::sync::Mutex;

use kvm_ioctls::{IoEventAddress, NoDatamatch};
use vmm_sys_util::errno;
use vmm_sys_util::eventfd::EventFd;

use crate::vstate::vm::KvmVm;

/// The ioeventfds kept while a restore brings its devices back; none outside a restore.
static KEPT: Mutex<Option<Vec<(EventFd, IoEventAddress)>>> = Mutex::new(None);

/// Registers the ioeventfd of `evt` at `addr`, or keeps a duplicate of it while a restore brings
/// its devices back.
pub fn register_or_keep(
    vm: &KvmVm,
    evt: &EventFd,
    addr: &IoEventAddress,
) -> Result<(), errno::Error> {
    let mut kept = KEPT.lock().expect("Poisoned lock");
    match kept.as_mut() {
        Some(kept) => {
            let duplicate = evt
                .try_clone()
                .map_err(|err| errno::Error::new(err.raw_os_error().unwrap_or(libc::EBADF)))?;
            kept.push((duplicate, *addr));
            Ok(())
        }
        None => vm.fd().register_ioevent(evt, addr, NoDatamatch),
    }
}

/// The ioeventfds of a restore's devices, registered after the last device.
#[derive(Debug)]
pub struct KeptIoevents(());

impl KeptIoevents {
    /// Starts keeping the ioeventfds the devices of a restore ask for.
    pub fn begin() -> Self {
        *KEPT.lock().expect("Poisoned lock") = Some(Vec::new());
        KeptIoevents(())
    }

    /// Registers every kept ioeventfd, in request order; each duplicate closes once registered.
    pub fn register(self, vm: &KvmVm) -> Result<(), errno::Error> {
        let kept = KEPT
            .lock()
            .expect("Poisoned lock")
            .take()
            .unwrap_or_default();
        for (evt, addr) in kept {
            vm.fd().register_ioevent(&evt, &addr, NoDatamatch)?;
        }
        Ok(())
    }
}

impl Drop for KeptIoevents {
    fn drop(&mut self) {
        // A restore that failed drops what it kept; one that registered has nothing left.
        *KEPT.lock().expect("Poisoned lock") = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vstate::vm::tests::setup_vm_with_memory;

    #[test]
    fn test_kept_until_the_last_device() {
        let vm = setup_vm_with_memory(0x1000);
        let evt = EventFd::new(libc::EFD_NONBLOCK).unwrap();
        let addr = IoEventAddress::Mmio(0x1_0000_0000);

        let kept = KeptIoevents::begin();
        register_or_keep(&vm, &evt, &addr).unwrap();
        // Not registered yet: unregistering it fails.
        vm.fd()
            .unregister_ioevent(&evt, &addr, NoDatamatch)
            .unwrap_err();
        kept.register(&vm).unwrap();
        // Registered now: the original eventfd unregisters it.
        vm.fd()
            .unregister_ioevent(&evt, &addr, NoDatamatch)
            .unwrap();

        // Outside a restore it registers at once.
        register_or_keep(&vm, &evt, &addr).unwrap();
        vm.fd()
            .unregister_ioevent(&evt, &addr, NoDatamatch)
            .unwrap();
    }

    #[test]
    fn test_a_failed_restore_drops_what_it_kept() {
        let vm = setup_vm_with_memory(0x1000);
        let evt = EventFd::new(libc::EFD_NONBLOCK).unwrap();
        let kept = KeptIoevents::begin();
        register_or_keep(&vm, &evt, &IoEventAddress::Mmio(0x2000_0000)).unwrap();
        drop(kept);
        assert!(KEPT.lock().unwrap().is_none());
    }
}
