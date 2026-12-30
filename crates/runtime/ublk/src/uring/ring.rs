//! The ring of Linux under a ring thread: an `io_uring` of fetches and commits, and each
//! queue's descriptors mapped from its character device.

use std::os::fd::{AsFd, OwnedFd};
use std::sync::Arc;

use agentrun_ublk_sys::{IoCompletion, IoDescriptors, IoRing, UblkIoCommand, UblkIoDescriptor};
use snafu::ResultExt;

use crate::error::{IoSnafu, Result};
use crate::wake::eventfd;
use crate::worker::{QueueRing, QueueThread, ReadPool};

/// Submissions of a ring thread's ring.
pub const RING_ENTRIES: u32 = 1024;

impl QueueRing for IoRing {
    type Descriptors = IoDescriptors;

    fn map_descriptors(
        &self,
        device: &Arc<OwnedFd>,
        q_id: u16,
        depth: u16,
    ) -> std::io::Result<IoDescriptors> {
        IoDescriptors::map(device.as_fd(), q_id, depth)
    }

    fn descriptor(descriptors: &IoDescriptors, tag: u16) -> Option<UblkIoDescriptor> {
        descriptors.get(tag)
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
}

impl QueueThread {
    /// Starts a ring thread named `name` over a new ring of its own; reads no backing detaches
    /// go to `pool`.
    pub fn spawn(name: String, pool: Arc<ReadPool>) -> Result<Self> {
        let ring = IoRing::new(RING_ENTRIES).context(IoSnafu {
            op: "set up a ublk ring",
        })?;
        let wake = Arc::new(eventfd()?);
        QueueThread::start(ring, Arc::clone(&wake), wake, name, pool)
    }
}
