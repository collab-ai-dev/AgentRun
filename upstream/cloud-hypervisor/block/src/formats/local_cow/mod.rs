// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A drive served by the local COW engine (`agentrun-cow`) over a writable
//! delta and the chain of sealed deltas and the base below it.
//!
//! The drive opens the delta its path names (a link to the writer) on the
//! VMM thread: the engine takes the writer's lock, rebuilds its map and walks
//! the chain below it. That engine is the drive's own: it serves no queue.
//! Each queue's engine attaches to it, shares its files and its map, and runs
//! the queue's requests, up to 128 at once, on the queue's worker thread
//! through an `io_uring` of its own. The engines hold the blocks of their
//! changes in the shared map, so two queues never change one block at once.
//!
//! The delta's header chooses direct I/O and the flush policy, so a drive
//! that asks for direct I/O, a read-only drive and a drive with `io_uring`
//! disabled are refused.
//!
//! The drive's descriptor is its current writer's, the one that holds the
//! writer's lock, and so is its allocation: after a switch both name the new
//! writer, and the drive keeps no descriptor of the writer it left.

mod queue;
mod update;

use std::os::linux::fs::MetadataExt;
use std::os::unix::io::AsRawFd;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use std::{fmt, io};

use agentrun_cow::delta::BLOCK;
use agentrun_cow::engine::HOLD_RETRY;
use agentrun_cow::engine::uring::UringFactory;
use agentrun_cow::{CowEngine, EngineOptions};

use self::queue::LocalCowQueue;
use self::update::UpdateSlot;
pub use self::update::{DriveChange, JOIN_BOUND};
use crate::async_io::{AsyncIo, BorrowedDiskFd, DiskFileError};
use crate::disk_file::{self, AsyncDiskFile};
use crate::error::{BlockError, BlockErrorKind, BlockResult, ErrorOp};
use crate::factory::DiskOpenOptions;
use crate::{DiskTopology, SECTOR_SIZE};

/// The deepest ring a queue asks for: its engine's has this many entries.
pub const MAX_RING_DEPTH: u32 = 128;
/// The requests one queue holds at once, admitted or completed and not yet
/// taken; with every slot held the next request stays in the guest's ring.
pub const QUEUE_SLOTS: usize = 128;
/// The largest request a queue takes: its guest memory is retained whole.
pub const MAX_REQUEST: usize = 64 << 20;

/// What the drive's engines share.
pub(crate) struct Shared {
    /// The drive's own engine, from which each queue's engine attaches.
    anchor: Mutex<CowEngine>,
    /// The disk's logical size in bytes.
    size: u64,
    /// An engine failed in a way no request answers for: the next metadata
    /// sync, and with it the device's pause, fails.
    failed: AtomicBool,
    /// The slot of the drive's updates.
    slot: UpdateSlot,
}

impl Shared {
    fn anchor(&self) -> MutexGuard<'_, CowEngine> {
        self.anchor.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn fail(&self) {
        self.failed.store(true, Ordering::Release);
    }

    pub(crate) fn failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }
}

/// A drive over a local delta.
pub struct LocalCowDisk {
    shared: Arc<Shared>,
}

impl fmt::Debug for LocalCowDisk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LocalCowDisk")
            .field("size", &self.shared.size)
            .finish_non_exhaustive()
    }
}

fn unsupported(why: &str) -> BlockError {
    BlockError::new(
        BlockErrorKind::UnsupportedFeature,
        io::Error::new(io::ErrorKind::Unsupported, format!("LocalCow: {why}")),
    )
}

impl LocalCowDisk {
    /// Opens the drive `options` names. Refuses a read-only drive, direct
    /// I/O and a drive with `io_uring` disabled, and a host without
    /// `io_uring`.
    pub fn open(options: &DiskOpenOptions<'_>) -> BlockResult<Self> {
        check(options).map_err(|e| e.with_path(options.path))?;
        let factory = UringFactory::probe().map_err(|e| {
            BlockError::new(BlockErrorKind::UnsupportedFeature, e).with_path(options.path)
        })?;
        let engine = CowEngine::open(
            options.path,
            EngineOptions {
                factory: Arc::new(factory),
                // The drive shares its image with its queues from the start.
                always_hold: true,
                // Each queue's engine has a ring; the drive's own needs none.
                opener_serves: false,
                hold_retry: HOLD_RETRY,
                lock_wait: Duration::ZERO,
            },
        )
        .map_err(|e| {
            BlockError::new(BlockErrorKind::Io, e)
                .with_op(ErrorOp::Open)
                .with_path(options.path)
        })?;
        Ok(LocalCowDisk {
            shared: Arc::new(Shared {
                size: engine.size(),
                anchor: Mutex::new(engine),
                failed: AtomicBool::new(false),
                slot: UpdateSlot::default(),
            }),
        })
    }
}

impl LocalCowDisk {
    /// Applies `change` with every engine of the drive joined: each queue's
    /// from its parked worker, which `wake` wakes, and the drive's own last.
    /// The queues have `bound` to join; then the change is withdrawn.
    pub fn update(
        &self,
        change: &DriveChange,
        wake: &dyn Fn(),
        bound: Duration,
    ) -> Result<(), String> {
        let mut anchor = self.shared.anchor();
        self.shared.slot.apply(&mut anchor, change, wake, bound)
    }
}

/// Refuses the options a local delta does not take.
fn check(options: &DiskOpenOptions<'_>) -> BlockResult<()> {
    if options.readonly {
        return Err(unsupported("a delta drive is writable"));
    }
    if options.direct {
        return Err(unsupported("the delta's header chooses direct I/O"));
    }
    if options.disable_io_uring {
        return Err(unsupported("the engine runs on io_uring"));
    }
    if !options.backing_files {
        return Err(unsupported(
            "a delta reads its parents: backing_files is required",
        ));
    }
    Ok(())
}

impl disk_file::DiskSize for LocalCowDisk {
    fn logical_size(&self) -> BlockResult<u64> {
        Ok(self.shared.size)
    }
}

impl disk_file::PhysicalSize for LocalCowDisk {
    fn physical_size(&self) -> BlockResult<u64> {
        self.shared
            .anchor()
            .writer_file()
            .metadata()
            .map(|m| m.st_blocks() * SECTOR_SIZE)
            .map_err(|e| BlockError::new(BlockErrorKind::Io, DiskFileError::Size(e)))
    }
}

impl disk_file::DiskFd for LocalCowDisk {
    /// The descriptor stays open while the drive serves this writer: a
    /// caller uses it before the next update.
    fn fd(&self) -> BorrowedDiskFd<'_> {
        BorrowedDiskFd::new(self.shared.anchor().writer_file().as_raw_fd())
    }
}

impl disk_file::Geometry for LocalCowDisk {
    fn topology(&self) -> DiskTopology {
        // A request may be of any sector; the engine copies what is not a
        // whole block. A whole block costs no read.
        DiskTopology {
            logical_block_size: SECTOR_SIZE,
            physical_block_size: BLOCK,
            minimum_io_size: BLOCK,
            optimal_io_size: 0,
        }
    }
}

impl disk_file::SparseCapable for LocalCowDisk {
    fn supports_sparse_operations(&self) -> bool {
        true
    }
}

impl disk_file::Resizable for LocalCowDisk {
    fn resize(&mut self, _size: u64) -> BlockResult<()> {
        Err(unsupported("a delta's size is fixed").with_op(ErrorOp::Resize))
    }
}

impl disk_file::MetadataSync for LocalCowDisk {
    /// The engine writes no metadata late: a write is recorded by its
    /// allocation and a zero by its map bytes as it runs. What a sync can
    /// still report is an engine that failed with no request to answer for
    /// it.
    fn sync_metadata(&self) -> BlockResult<()> {
        if self.shared.failed() {
            return Err(BlockError::new(
                BlockErrorKind::Io,
                DiskFileError::SyncMetadata(io::Error::other("Local COW I/O failed")),
            ));
        }
        Ok(())
    }
}

impl disk_file::DiskFile for LocalCowDisk {}

impl AsyncDiskFile for LocalCowDisk {
    fn local_cow(&self) -> Option<&LocalCowDisk> {
        Some(self)
    }

    fn try_clone(&self) -> BlockResult<Box<dyn AsyncDiskFile>> {
        Ok(Box::new(LocalCowDisk {
            shared: Arc::clone(&self.shared),
        }))
    }

    fn create_async_io(&self, ring_depth: u32) -> BlockResult<Box<dyn AsyncIo>> {
        if !(1..=MAX_RING_DEPTH).contains(&ring_depth) {
            return Err(unsupported("a queue's ring is 1 to 128 entries deep"));
        }
        let engine = self
            .shared
            .anchor()
            .attach()
            .map_err(|e| BlockError::new(BlockErrorKind::Io, e))?;
        let queue = LocalCowQueue::new(engine, Arc::clone(&self.shared))
            .map_err(|e| BlockError::new(BlockErrorKind::Io, DiskFileError::NewAsyncIo(e)))?;
        Ok(Box::new(queue))
    }
}

#[cfg(test)]
mod tests;
