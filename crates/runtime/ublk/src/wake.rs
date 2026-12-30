//! A thread's wake descriptor: what its ring polls. On Linux an eventfd, which a notify and a
//! drain use alike; a test may pair two ends of a socket instead.

use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// A non-blocking, close-on-exec eventfd.
#[cfg(target_os = "linux")]
pub(crate) fn eventfd() -> crate::error::Result<OwnedFd> {
    use rustix::event::EventfdFlags;
    use snafu::ResultExt;

    rustix::event::eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)
        .map_err(std::io::Error::from)
        .context(crate::error::IoSnafu { op: "eventfd" })
}

/// How a ring thread is told that something waits for it. Whoever has something for it puts it
/// where the thread looks, then notifies; the thread acknowledges, then looks. The descriptor is
/// written once for all that comes before the thread acknowledges.
#[derive(Debug)]
pub(crate) struct Wake {
    /// What a notify writes.
    notify: Arc<OwnedFd>,
    /// What the ring polls.
    poll: Arc<OwnedFd>,
    /// The descriptor was written, and the thread has not acknowledged it yet.
    pending: AtomicBool,
}

impl Wake {
    pub(crate) fn new(notify: Arc<OwnedFd>, poll: Arc<OwnedFd>) -> Self {
        Wake {
            notify,
            poll,
            pending: AtomicBool::new(false),
        }
    }

    /// What the thread's ring polls.
    pub(crate) fn poll(&self) -> &Arc<OwnedFd> {
        &self.poll
    }

    /// Wakes the thread, unless it was woken already and has yet to look.
    pub(crate) fn notify(&self) {
        if !self.pending.swap(true, Ordering::AcqRel) {
            // A full counter already wakes the poller.
            let _ = rustix::io::write(&*self.notify, &1u64.to_ne_bytes());
        }
    }

    /// Clears the descriptor after its poll completed. The descriptor is cleared first: a notify
    /// that comes in between writes nothing, and what it announces is there for the look that
    /// follows. The swap reads what that notify wrote.
    pub(crate) fn acknowledge(&self) {
        let mut count = [0u8; 8];
        let _ = rustix::io::read(&*self.poll, &mut count);
        self.pending.swap(false, Ordering::AcqRel);
    }
}

#[cfg(test)]
#[path = "wake.test.rs"]
mod tests;
