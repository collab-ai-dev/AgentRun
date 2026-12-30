//! A read-only shared mapping of a file that never changes: every process that maps it reads the
//! one copy the kernel's page cache holds.

use std::fs::File;
use std::io;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU8, Ordering};

use rustix::mm::{MapFlags, ProtFlags, mmap, munmap};

/// The mapping of one file, whole.
#[derive(Debug)]
pub(crate) struct Mapping {
    base: NonNull<u8>,
    len: usize,
}

// SAFETY: the mapping is owned by the value, read-only, and valid from any thread until the drop
// unmaps it.
#[allow(unsafe_code)]
unsafe impl Send for Mapping {}
// SAFETY: as above; every access is an atomic load.
#[allow(unsafe_code)]
unsafe impl Sync for Mapping {}

impl Mapping {
    /// Maps the first `len` bytes of `file`, which must be its whole length: a byte past the
    /// file's end ends the process that reads it.
    #[allow(unsafe_code)]
    pub(crate) fn of(file: &File, len: u64) -> io::Result<Self> {
        let len = usize::try_from(len).map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        // SAFETY: a new mapping at an address the kernel chooses replaces no other one.
        let base = unsafe {
            mmap(
                std::ptr::null_mut(),
                len,
                ProtFlags::READ,
                MapFlags::SHARED,
                file,
                0,
            )
        }?;
        let base = NonNull::new(base.cast::<u8>())
            .ok_or_else(|| io::Error::other("a mapping at address zero"))?;
        Ok(Mapping { base, len })
    }

    /// The byte at `at`, or none past the mapping's end.
    #[allow(unsafe_code)]
    pub(crate) fn byte(&self, at: u64) -> Option<u8> {
        let at = usize::try_from(at).ok().filter(|at| *at < self.len)?;
        // SAFETY: `at` is inside the mapping, which lives as long as `self`. The load is atomic,
        // so a file somebody wrote to all the same gives another byte and no undefined value.
        let byte = unsafe { &*self.base.as_ptr().add(at).cast::<AtomicU8>() };
        Some(byte.load(Ordering::Relaxed))
    }
}

impl Drop for Mapping {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the value owns the mapping, and nothing borrows from it any more.
        let _ = unsafe { munmap(self.base.as_ptr().cast(), self.len) };
    }
}

#[cfg(test)]
#[path = "mapping.test.rs"]
mod tests;
