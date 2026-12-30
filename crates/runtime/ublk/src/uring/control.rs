//! The control ring of Linux under the control thread.

use std::sync::Arc;

use agentrun_ublk_sys::{ControlCompletion, ControlRing, UblkControlCommand};
use snafu::ResultExt;

use crate::control::{ControlClient, ControlRingOps, ThreadCall};
use crate::error::{IoSnafu, Result};
use crate::wake::eventfd;

/// The control ring's depth.
pub const CONTROL_RING_ENTRIES: u32 = 4096;

impl ControlRingOps for ControlRing {
    fn has_room(&mut self) -> bool {
        ControlRing::has_room(self)
    }

    fn push(
        &mut self,
        op: u32,
        cmd: UblkControlCommand,
        buffer: Option<Vec<u8>>,
        token: u64,
    ) -> std::io::Result<()> {
        ControlRing::push(self, op, cmd, buffer, token)
    }

    fn push_poll(&mut self, fd: &Arc<std::os::fd::OwnedFd>, token: u64) -> std::io::Result<()> {
        ControlRing::push_poll(self, fd, token)
    }

    fn submit_and_wait(&mut self, want: usize) -> std::io::Result<usize> {
        ControlRing::submit_and_wait(self, want)
    }

    fn reap(&mut self) -> Option<ControlCompletion> {
        ControlRing::reap(self)
    }
}

impl ControlClient<ThreadCall> {
    /// Opens the control ring and starts its thread. `max_workers` bounds the ring's io-wq
    /// workers (`remote.device_control_workers`; none leaves the kernel's bound).
    pub fn spawn(max_workers: Option<u32>) -> Result<Self> {
        let open = move || ControlRing::open(CONTROL_RING_ENTRIES, max_workers);
        let ring = open().context(IoSnafu {
            op: "open the ublk control ring",
        })?;
        let wake = Arc::new(eventfd()?);
        ControlClient::start(ring, Arc::clone(&wake), wake, open)
    }
}
