//! The start of each of the sentry's own threads: on a stack of the size its caller names, and,
//! on x86_64 Linux, with the thread's stack bounds recorded first, for the frames of its fault
//! record (the fault handler cannot ask the C library for them) and of its panic record.

use std::io;
use std::thread::{Builder, JoinHandle};

/// Starts a thread on a stack of `stack` bytes; it records its stack bounds, then runs `f`.
pub fn spawn<F, T>(stack: usize, f: F) -> io::Result<JoinHandle<T>>
where
    F: FnOnce() -> T + Send + 'static,
    T: Send + 'static,
{
    Builder::new().stack_size(stack).spawn(move || {
        started();
        f()
    })
}

/// Records the new thread's stack bounds.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn started() {
    crate::linux::frames::record_stack();
}

/// Another host keeps no stack bounds: its threads write no fault record.
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn started() {}

#[cfg(test)]
#[path = "spawn.test.rs"]
mod tests;
