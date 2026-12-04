// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The virtio-block device a drive update names.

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
}
