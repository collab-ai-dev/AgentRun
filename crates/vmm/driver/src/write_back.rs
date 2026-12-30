//! The write-back of one file's dirty pages, waited for.

use std::fs::File;
use std::io;

/// Writes every page of `file` that is dirty in the page cache to the disk and waits for them, so
/// that the kernel can take the pages back. It is no sync: neither the file's length and extents
/// nor the disk's own cache are made durable. Elsewhere than on Linux it does nothing.
pub fn write_back(file: &File) -> io::Result<()> {
    platform::write_back(file)
}

#[cfg(target_os = "linux")]
mod platform {
    use std::fs::File;
    use std::io;
    use std::os::fd::AsRawFd;

    #[allow(unsafe_code)]
    pub(super) fn write_back(file: &File) -> io::Result<()> {
        const WHOLE: libc::c_uint = libc::SYNC_FILE_RANGE_WAIT_BEFORE
            | libc::SYNC_FILE_RANGE_WRITE
            | libc::SYNC_FILE_RANGE_WAIT_AFTER;
        // SAFETY: the call takes a descriptor that is open for as long as `file` is borrowed, and
        // no pointer. No bytes given means up to the file's end.
        match unsafe { libc::sync_file_range(file.as_raw_fd(), 0, 0, WHOLE) } {
            0 => Ok(()),
            _ => Err(io::Error::last_os_error()),
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    use std::fs::File;
    use std::io;

    pub(super) fn write_back(_file: &File) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
#[path = "write_back.test.rs"]
mod tests;
