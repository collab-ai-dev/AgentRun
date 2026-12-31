// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! The end of a turn of the VMM's event loop, which the devices that batch their work take.
//!
//! The VMM's loops tell the devices after every turn, before any request acts on the VM, so a
//! pause or a snapshot finds no event a device left unserved.

use std::sync::{Arc, Mutex};

use event_manager::{SubscriberId, SubscriberOps};

use super::{DeviceManager, VirtioDevices};
use crate::devices::virtio::device::{VirtioDevice, VirtioDeviceType};
use crate::devices::virtio::vsock::{Vsock, VsockUnixBackend, turn_is_owed};
use crate::{EventManager, Vmm};

impl DeviceManager {
    /// The vsock devices and their subscriber in the loop.
    fn turn_takers(&self) -> Vec<(Arc<Mutex<dyn VirtioDevice>>, SubscriberId)> {
        let mut takers = Vec::new();
        match &self.virtio_devices {
            VirtioDevices::Mmio(mmio) => {
                for ((kind, _), device) in &mmio.virtio_devices {
                    if *kind == VirtioDeviceType::Vsock
                        && let Some(sub_id) = device.sub_id
                    {
                        takers.push((device.inner.lock().expect("Poisoned lock").device(), sub_id));
                    }
                }
            }
            VirtioDevices::Pci(pci) => {
                for ((kind, _), device) in &pci.virtio_devices {
                    if *kind != VirtioDeviceType::Vsock {
                        continue;
                    }
                    let device = device.lock().expect("Poisoned lock");
                    if let Some(sub_id) = device.sub_id {
                        takers.push((device.virtio_device(), sub_id));
                    }
                }
            }
            VirtioDevices::Enclave(_) => {}
        }
        takers
    }

    /// Tells each device that batches its work that the loop's turn ended.
    pub fn end_turn(&self, event_manager: &mut EventManager) {
        for (device, sub_id) in self.turn_takers() {
            let Ok(mut ops) = event_manager.event_ops(sub_id) else {
                continue;
            };
            let mut device = device.lock().expect("Poisoned lock");
            if let Some(vsock) = device
                .as_mut_any()
                .downcast_mut::<Vsock<VsockUnixBackend>>()
            {
                vsock.end_turn(&mut ops);
            }
        }
    }
}

impl Vmm {
    /// The loop's turn ended: the devices that batch their work serve it now, where the turn left
    /// them any.
    pub fn end_turn(&self, event_manager: &mut EventManager) {
        if turn_is_owed() {
            self.device_manager.end_turn(event_manager);
        }
    }
}

#[cfg(test)]
mod tests {
    use vmm_sys_util::tempdir::TempDir;

    use super::*;
    use crate::builder::tests::{
        default_kernel_cmdline, default_vmm, default_vmm_with_pci, insert_vsock_device,
    };
    use crate::vmm_config::vsock::VsockDeviceConfig;

    /// Whether the device of `vmm` serves its queues at turn ends.
    fn takes_turns(vmm: &Vmm) -> bool {
        let mut takers = vmm.device_manager.turn_takers();
        assert_eq!(takers.len(), 1);
        let (device, _) = takers.remove(0);
        let mut device = device.lock().unwrap();
        device
            .as_mut_any()
            .downcast_mut::<Vsock<VsockUnixBackend>>()
            .unwrap()
            .takes_turns()
    }

    #[test]
    fn test_the_vsock_device_is_told_on_both_transports() {
        for mut vmm in [default_vmm(), default_vmm_with_pci()] {
            let dir = TempDir::new().unwrap();
            let path = dir.as_path().join("v.sock");
            let config = VsockDeviceConfig {
                vsock_id: None,
                guest_cid: 3,
                uds_path: path.to_str().unwrap().to_string(),
                dmb_size_mib: None,
            };
            let mut event_manager = EventManager::new().unwrap();
            let mut cmdline = default_kernel_cmdline();
            insert_vsock_device(&mut vmm, &mut cmdline, &mut event_manager, config);
            assert!(!takes_turns(&vmm));
            vmm.device_manager.end_turn(&mut event_manager);
            assert!(takes_turns(&vmm));
        }
    }
}
