//! A file's write-back: its start, with nothing waited for, and the whole of it.

use std::os::fd::AsFd;

use crate::error::Result;

/// Gives the delayed writes of `file` their blocks and hands them to the disk: it waits for
/// none of them, and it is no sync. Answers whether the filesystem has such delayed writes: one
/// that has not (every one but ext4) is asked for nothing.
///
/// ext4 does the same inside a rename over a file that exists, so that a program that replaces
/// a file without a sync finds the old bytes or the new ones after a crash. For a large file
/// that takes as long as its blocks take to find and to submit. Whoever renames under a lock
/// begins here, before the lock.
pub fn begin_write_back(file: &impl AsFd) -> Result<bool> {
    platform::begin_write_back(file)
}

/// Writes every page of `file` that is dirty in the page cache to the disk and waits for them, so
/// that the kernel can take the pages back. It is no sync: neither the file's length and extents
/// nor the disk's own cache are made durable. Elsewhere than on Linux it does nothing.
pub fn write_back(file: &impl AsFd) -> Result<()> {
    platform::write_back(file)
}

#[cfg(target_os = "linux")]
mod platform {
    use std::os::fd::{AsFd, AsRawFd};

    use rustix::io::Errno;
    use rustix::ioctl::{NoArg, Opcode, opcode};
    use snafu::ResultExt;

    use crate::error::{IoSnafu, Result, os};

    /// `EXT4_IOC_ALLOC_DA_BLKS`: `_IO('f', 12)`.
    const EXT4_IOC_ALLOC_DA_BLKS: Opcode = opcode::none(b'f', 12);

    #[allow(unsafe_code)]
    pub(super) fn begin_write_back(file: &impl AsFd) -> Result<bool> {
        // SAFETY: `EXT4_IOC_ALLOC_DA_BLKS` takes no argument and writes nothing to the caller's
        // memory. A filesystem that does not know the number refuses it.
        let begun =
            unsafe { rustix::ioctl::ioctl(file.as_fd(), NoArg::<EXT4_IOC_ALLOC_DA_BLKS>::new()) };
        match begun {
            Ok(()) => Ok(true),
            Err(Errno::NOTTY | Errno::OPNOTSUPP | Errno::INVAL | Errno::NOSYS) => Ok(false),
            Err(error) => Err(os(error)).context(IoSnafu {
                op: "EXT4_IOC_ALLOC_DA_BLKS",
            }),
        }
    }

    #[allow(unsafe_code)]
    pub(super) fn write_back(file: &impl AsFd) -> Result<()> {
        const WHOLE: libc::c_uint = libc::SYNC_FILE_RANGE_WAIT_BEFORE
            | libc::SYNC_FILE_RANGE_WRITE
            | libc::SYNC_FILE_RANGE_WAIT_AFTER;
        // SAFETY: the call takes a descriptor that is open for as long as `file` is borrowed, and
        // no pointer.
        let done = unsafe { libc::sync_file_range(file.as_fd().as_raw_fd(), 0, 0, WHOLE) };
        match done {
            0 => Ok(()),
            _ => Err(std::io::Error::last_os_error()).context(IoSnafu {
                op: "sync_file_range",
            }),
        }
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    use std::os::fd::AsFd;

    use crate::error::Result;

    pub(super) fn begin_write_back(_file: &impl AsFd) -> Result<bool> {
        Ok(false)
    }

    pub(super) fn write_back(_file: &impl AsFd) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
#[path = "write_back.test.rs"]
mod tests;
