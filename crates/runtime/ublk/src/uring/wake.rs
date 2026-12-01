//! A thread's wake descriptor: an eventfd its ring polls.

use std::os::fd::OwnedFd;

use rustix::event::EventfdFlags;
use snafu::ResultExt;

use crate::error::{IoSnafu, Result};

/// A non-blocking, close-on-exec eventfd.
pub(crate) fn eventfd() -> Result<OwnedFd> {
    rustix::event::eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)
        .map_err(std::io::Error::from)
        .context(IoSnafu { op: "eventfd" })
}

/// Wakes the thread that polls `fd`.
pub(crate) fn notify(fd: &OwnedFd) {
    // A full counter already wakes the poller.
    let _ = rustix::io::write(fd, &1u64.to_ne_bytes());
}

/// Clears `fd`'s count after its poll completed.
pub(crate) fn drain(fd: &OwnedFd) {
    let mut count = [0u8; 8];
    let _ = rustix::io::read(fd, &mut count);
}
