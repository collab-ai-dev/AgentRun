//! The ring of Linux under a ring thread: an `io_uring` of fetches and commits, and each
//! queue's descriptors mapped from its character device.

use std::os::fd::{AsFd, OwnedFd};
use std::sync::Arc;

use agentrun_ublk_sys::{IoCompletion, IoDescriptors, IoRing, UblkIoCommand, UblkIoDescriptor};
use snafu::ResultExt;

use crate::error::{IoSnafu, Result};
use crate::wake::eventfd;
use crate::worker::{Descriptors, MapDescriptors, QueueRing, QueueThread, ReadPool};

/// Submissions of a ring thread's ring.
pub const RING_ENTRIES: u32 = 1024;

/// Submissions and completions of a ring thread's spare ring, which waits for the other to break:
/// 24 KiB, made with the thread, since what breaks a ring may be that the kernel has no memory.
const SPARE_ENTRIES: u32 = 128;
const SPARE_COMPLETIONS: u32 = 1_024;

/// Completions of a ring thread's ring: each tag of each of its queues may complete at once, as
/// when many devices stop together. 4,096 devices of 4 queues of 64 tags are as many on each of 64
/// threads. Past it the kernel allocates a place for each completion, and one it has no memory for
/// is lost, and with it the ring.
const RING_COMPLETIONS: u32 = 16_384;

impl Descriptors for IoDescriptors {
    fn get(&self, tag: u16) -> Option<UblkIoDescriptor> {
        IoDescriptors::get(self, tag)
    }
}

impl QueueRing for IoRing {
    fn maps(&self) -> MapDescriptors {
        Box::new(|device, q_id, depth| {
            let mapped = IoDescriptors::map(device.as_fd(), q_id, depth)?;
            Ok(Box::new(mapped) as Box<dyn Descriptors>)
        })
    }

    fn room(&mut self) -> usize {
        IoRing::room(self)
    }

    fn queued(&mut self) -> usize {
        IoRing::queued(self)
    }

    fn push_command(
        &mut self,
        device: &Arc<OwnedFd>,
        op: u32,
        cmd: &UblkIoCommand,
        user_data: u64,
    ) -> std::io::Result<()> {
        IoRing::push_command(self, device, op, cmd, user_data)
    }

    fn push_poll(&mut self, fd: &Arc<OwnedFd>, user_data: u64) -> std::io::Result<()> {
        IoRing::push_poll(self, fd, user_data)
    }

    fn submit_and_wait(&mut self, want: usize) -> std::io::Result<usize> {
        IoRing::submit_and_wait(self, want)
    }

    fn reap(&mut self, out: &mut Vec<IoCompletion>) {
        IoRing::reap(self, out)
    }

    fn has_overflowed(&mut self) -> bool {
        IoRing::has_overflowed(self)
    }

    fn forget_queued(&mut self) {
        IoRing::forget_queued(self)
    }
}

impl QueueThread {
    /// Starts a ring thread named `name` over new rings of its own; reads no backing detaches
    /// go to `pool`.
    pub fn spawn(name: String, pool: Arc<ReadPool>) -> Result<Self> {
        let ring = IoRing::new(RING_ENTRIES, RING_COMPLETIONS).context(IoSnafu {
            op: "set up a ublk ring",
        })?;
        let spare = IoRing::new(SPARE_ENTRIES, SPARE_COMPLETIONS).context(IoSnafu {
            op: "set up a ring thread's spare ring",
        })?;
        let wake = Arc::new(eventfd()?);
        QueueThread::start(ring, spare, Arc::clone(&wake), wake, name, pool)
    }
}
