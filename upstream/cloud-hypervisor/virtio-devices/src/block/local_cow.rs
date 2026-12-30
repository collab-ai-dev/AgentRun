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
//! A drive of a running guest is paused alone. It first waits for the
//! drive's active requests, for as long as the caller says; then the device's
//! own pause syncs its metadata and parks its workers. The update is then
//! served (its queues join within 10 s) and the drive always resumes; the
//! vCPUs never stop, and the guest's new requests wait in the available ring
//! meanwhile. A drain or a join that does not end within its bound refuses
//! the update, and the drive keeps its writer.

use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::anyhow;
use block::formats::local_cow::{DriveChange, JOIN_BOUND};
use log::info;
use vm_migration::Pausable;

use super::Block;

/// How long an update waits for the drive's active requests where its caller
/// does not say: as long as a pause of the whole VM does.
pub const SETTLE_BOUND: Duration = Duration::from_secs(30);

impl Block {
    /// Applies `change` to this drive's local COW engine. A drive of a running
    /// guest that still has active requests after `settle` keeps its writer.
    pub fn local_cow_update(
        &mut self,
        change: &DriveChange,
        settle: Duration,
    ) -> anyhow::Result<()> {
        if self.common.paused.load(Ordering::SeqCst) {
            return self.local_cow_update_parked(change);
        }
        info!("Pausing the drive {} alone for its update", self.id);
        let updated = self
            .drain_within(settle)
            .and_then(|()| {
                Pausable::pause(self)
                    .map_err(|e| anyhow!("the drive {} did not pause for its update: {e}", self.id))
            })
            .and_then(|()| self.local_cow_update_parked(change));
        let resumed = Pausable::resume(self)
            .map_err(|e| anyhow!("the drive {} did not resume after its update: {e}", self.id));
        updated.and(resumed)
    }

    /// Has the workers take no new request, and waits for the active ones. The
    /// drive's resume lets the workers take requests again, and wakes them for
    /// those that came meanwhile, also where this wait ended without success.
    fn drain_within(&self, settle: Duration) -> anyhow::Result<()> {
        self.draining_active_requests.store(true, Ordering::SeqCst);
        let started = Instant::now();
        while self.active_request_count.load(Ordering::SeqCst) > 0 {
            if started.elapsed() >= settle {
                return Err(anyhow!(
                    "the drive {} still has requests after {settle:?}",
                    self.id
                ));
            }
            thread::yield_now();
        }
        Ok(())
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::Path;

    use block::ImageType;
    use block::factory::{DiskOpenOptions, open_disk};
    use block::fcntl::LockGranularityChoice;
    use seccompiler::SeccompAction;
    use vmm_sys_util::eventfd::EventFd;
    use vmm_sys_util::tempdir::TempDir;

    use super::*;

    fn make_block(dir: &Path) -> Block {
        let path = dir.join("update.raw");
        fs::write(&path, vec![0u8; 1 << 20]).unwrap();
        let options = DiskOpenOptions {
            path: &path,
            readonly: false,
            direct: false,
            sparse: true,
            backing_files: false,
            disable_io_uring: true,
            disable_aio: true,
        };
        Block::new(
            "update".to_string(),
            open_disk(&options, ImageType::Raw).unwrap(),
            path,
            false,
            false,
            1,
            128,
            None,
            SeccompAction::Allow,
            None,
            EventFd::new(0).unwrap(),
            None,
            BTreeMap::new(),
            true,
            LockGranularityChoice::default(),
            None,
        )
        .unwrap()
    }

    #[test]
    fn an_update_waits_for_active_requests_as_long_as_its_caller_says() {
        let dir = TempDir::new_with_prefix("/dev/shm/ch-update").unwrap();
        let mut block = make_block(dir.as_path());
        block.active_request_count.store(1, Ordering::SeqCst);
        let bound = Duration::from_millis(50);
        let started = Instant::now();
        let refused = block
            .local_cow_update(&DriveChange::Seal, bound)
            .unwrap_err();
        let waited = started.elapsed();
        assert!(waited >= bound && waited < SETTLE_BOUND, "{waited:?}");
        assert!(refused.to_string().contains("still has requests"));
        // The drive serves its guest again, with the writer that it had.
        assert!(!block.draining_active_requests.load(Ordering::SeqCst));
        assert!(!block.common.paused.load(Ordering::SeqCst));

        // With none it goes on to the engine, which this drive does not have.
        block.active_request_count.store(0, Ordering::SeqCst);
        let refused = block
            .local_cow_update(&DriveChange::Seal, Duration::ZERO)
            .unwrap_err();
        assert!(refused.to_string().contains("local COW engine"));
        assert!(!block.draining_active_requests.load(Ordering::SeqCst));
        assert!(!block.common.paused.load(Ordering::SeqCst));
    }
}
