//! One byte of a file, mapped shared: a mark one store sets or clears, which survives a kill of
//! the process that stores it and which a successor reads from the file.

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU8, Ordering};

/// The first byte of a file, mapped shared and read and written as an atomic.
#[derive(Debug)]
pub struct SharedFlag {
    byte: NonNull<AtomicU8>,
}

// SAFETY: the mapping is accessed only through atomic operations on its one byte.
#[allow(unsafe_code)]
unsafe impl Send for SharedFlag {}
// SAFETY: as for `Send`: every access is atomic.
#[allow(unsafe_code)]
unsafe impl Sync for SharedFlag {}

impl SharedFlag {
    /// Maps the first byte of `file`, open for reading and writing and at least one byte long.
    #[allow(unsafe_code)]
    pub fn map(file: &File) -> io::Result<Self> {
        if file.metadata()?.len() == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "a mark file of no byte",
            ));
        }
        // SAFETY: a fresh shared mapping of the file's first byte (rounded up to a page by the
        // kernel); nothing else refers to the address it returns, and the file holds the byte.
        let at = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                1,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if at == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let byte = NonNull::new(at.cast::<AtomicU8>())
            .ok_or_else(|| io::Error::other("mmap returned a null mapping"))?;
        Ok(SharedFlag { byte })
    }

    fn atom(&self) -> &AtomicU8 {
        // SAFETY: the mapping lives as long as `self`, is page-aligned (so aligned for a u8),
        // and is only ever accessed atomically.
        #[allow(unsafe_code)]
        unsafe {
            self.byte.as_ref()
        }
    }

    /// Sets the byte to 1.
    pub fn set(&self) {
        self.atom().store(1, Ordering::SeqCst);
    }

    /// Sets the byte to 0.
    pub fn clear(&self) {
        self.atom().store(0, Ordering::SeqCst);
    }

    /// Whether the byte is not 0.
    pub fn is_set(&self) -> bool {
        self.atom().load(Ordering::SeqCst) != 0
    }
}

impl Drop for SharedFlag {
    #[allow(unsafe_code)]
    fn drop(&mut self) {
        // SAFETY: the mapping is this handle's own, of one byte, and no reference into it
        // outlives the handle.
        unsafe {
            libc::munmap(self.byte.as_ptr().cast(), 1);
        }
    }
}

#[cfg(test)]
#[path = "shared.test.rs"]
mod tests;
