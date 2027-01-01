// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The virtio-block devices: the one a drive update names, and all that a
//! pause waits for.

use std::sync::{Arc, Mutex};

use virtio_devices::Block;
use vm_migration::Snapshottable;

use super::DeviceManager;

impl DeviceManager {
    /// The virtio-block device of id `id`.
    pub(crate) fn block_device(&self, id: &str) -> Option<Arc<Mutex<Block>>> {
        self.block_devices
            .iter()
            .find(|device| device.lock().is_ok_and(|device| device.id() == id))
            .map(Arc::clone)
    }

    /// Every virtio-block device.
    pub(crate) fn block_devices(&self) -> Vec<Arc<Mutex<Block>>> {
        self.block_devices.clone()
    }
}
