//! A thread's wake descriptor: what its ring polls. On Linux an eventfd, which a notify and a
//! drain use alike; a test may pair two ends of a socket instead.

use std::os::fd::OwnedFd;

/// A non-blocking, close-on-exec eventfd.
#[cfg(target_os = "linux")]
pub(crate) fn eventfd() -> crate::error::Result<OwnedFd> {
    use rustix::event::EventfdFlags;
    use snafu::ResultExt;

    rustix::event::eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)
        .map_err(std::io::Error::from)
        .context(crate::error::IoSnafu { op: "eventfd" })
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
