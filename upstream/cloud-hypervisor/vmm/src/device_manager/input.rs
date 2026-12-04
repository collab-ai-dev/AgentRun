// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The virtio-input pointer devices the configuration names.

use std::sync::{Arc, Mutex};

use log::info;
pub use virtio_devices::input::Error;
use virtio_devices::{Input, InputKind as DeviceKind, VirtioDevice};
use vm_migration::{Migratable, Snapshot, state_from_id};

use super::{DeviceManager, DeviceManagerError, DeviceManagerResult, MetaVirtioDevice};
use crate::device_node;
use crate::device_tree::DeviceNode;
use crate::vm_config::InputKind;

/// The prefix of a generated pointer device ID.
const INPUT_DEVICE_NAME_PREFIX: &str = "_input";

fn device_kind(kind: InputKind) -> DeviceKind {
    match kind {
        InputKind::Tablet => DeviceKind::Tablet,
        InputKind::Mouse => DeviceKind::Mouse,
    }
}

impl DeviceManager {
    /// Makes a virtio-input device for each pointer of the configuration.
    pub(super) fn make_virtio_input_devices(
        &mut self,
        snapshot: Option<&Snapshot>,
    ) -> DeviceManagerResult<()> {
        let Some(mut inputs) = self.config.lock().unwrap().input.clone() else {
            return Ok(());
        };
        for input in &mut inputs {
            let id = match input.pci_common.id.as_ref() {
                Some(id) => id.clone(),
                None => input
                    .pci_common
                    .id
                    .insert(self.next_device_name(INPUT_DEVICE_NAME_PREFIX)?)
                    .clone(),
            };
            info!("Creating virtio-input device: {input:?}");

            let device = Arc::new(Mutex::new(
                Input::new(
                    id.clone(),
                    device_kind(input.kind),
                    &input.socket,
                    self.force_access_platform | input.pci_common.iommu.attached(),
                    self.seccomp_action.clone(),
                    self.exit_evt
                        .try_clone()
                        .map_err(DeviceManagerError::EventFd)?,
                    state_from_id(snapshot, id.as_str())
                        .map_err(DeviceManagerError::RestoreGetState)?,
                )
                .map_err(DeviceManagerError::CreateVirtioInput)?,
            ));
            self.virtio_devices.push(MetaVirtioDevice {
                virtio_device: Arc::clone(&device) as Arc<Mutex<dyn VirtioDevice>>,
                pci_common: input.pci_common.clone(),
                dma_handler: None,
            });
            self.device_tree
                .lock()
                .unwrap()
                .insert(id.clone(), device_node!(id, device));
        }
        // The configuration keeps the generated IDs.
        self.config.lock().unwrap().input = Some(inputs);
        Ok(())
    }
}
