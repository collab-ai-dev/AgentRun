//! An owned descriptor registered with the runtime's reactor for readability: what stands in for
//! a `userfaultfd` where a pager's fault source is not one.

use std::io;
use std::os::fd::OwnedFd;

use tokio::io::Interest;
use tokio::io::unix::AsyncFd;

/// Registers `fd` with the current runtime's reactor for readability. Must run inside a
/// runtime.
#[allow(unsafe_code)]
pub fn register_readable_fd(fd: OwnedFd) -> io::Result<AsyncFd<OwnedFd>> {
    // SAFETY: the registration owns the descriptor: it stays open and names the same file for as
    // long as the `AsyncFd` lives, and `as_raw_fd` always answers that one number.
    unsafe { AsyncFd::register_with_interest(fd, Interest::READABLE) }.map_err(|e| e.into_parts().1)
}

#[cfg(test)]
#[path = "ready.test.rs"]
mod tests;
