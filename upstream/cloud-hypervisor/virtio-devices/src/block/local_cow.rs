// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! The update of a drive served by the local COW engine: seal its writer, or
//! move it to a child delta made over the writer.
//!
//! The drive's workers are parked when the change is served: the VMM thread
//! puts it in the slot the drive's queues share and wakes them; each queue's
//! engine joins it from its worker, and the drive's own engine applies it.
//! A drive of a paused VM is updated as it is.
//!
//! A drive of a running guest is paused alone, with the device's own pause:
//! it waits for the drive's active requests (at most 30 s), syncs its
//! metadata and parks its workers. The update is then served (its queues
//! join within 10 s) and the drive always resumes; the vCPUs never stop, and
//! the guest's new requests wait in the available ring meanwhile. A drain or
//! a join that does not end within its bound refuses the update, and the
//! drive keeps its writer.

use std::sync::atomic::Ordering;

use anyhow::anyhow;
use block::formats::local_cow::{DriveChange, JOIN_BOUND};
use log::info;
use vm_migration::Pausable;

use super::Block;

impl Block {
    /// Applies `change` to this drive's local COW engine.
    pub fn local_cow_update(&mut self, change: &DriveChange) -> anyhow::Result<()> {
        if self.common.paused.load(Ordering::SeqCst) {
            return self.local_cow_update_parked(change);
        }
        info!("Pausing the drive {} alone for its update", self.id);
        let updated = Pausable::pause(self)
            .map_err(|e| anyhow!("the drive {} did not pause for its update: {e}", self.id))
            .and_then(|()| self.local_cow_update_parked(change));
        let resumed = Pausable::resume(self)
            .map_err(|e| anyhow!("the drive {} did not resume after its update: {e}", self.id));
        updated.and(resumed)
    }

    /// Serves `change` while the drive's workers are parked.
    fn local_cow_update_parked(&self, change: &DriveChange) -> anyhow::Result<()> {
        let drive = self.disk_image.local_cow().ok_or_else(|| {
            anyhow!(
                "the drive {} is not served by the local COW engine",
                self.id
            )
        })?;
        let workers = self.common.workers.as_ref();
        let wake = || {
            if let Some(workers) = workers {
                workers.unpark();
            }
        };
        drive
            .update(change, &wake, JOIN_BOUND)
            .map_err(|why| anyhow!("the drive {} was not updated: {why}", self.id))
    }
}
