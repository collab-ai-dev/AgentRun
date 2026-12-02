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
use crate::devices::virtio::vsock::{Vsock, VsockUnixBackend};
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
    /// The loop's turn ended: the devices that batch their work serve it now.
    pub fn end_turn(&self, event_manager: &mut EventManager) {
        self.device_manager.end_turn(event_manager);
    }
}
