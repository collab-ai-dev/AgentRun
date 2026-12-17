//! Reads that never wait on the disk (`RWF_NOWAIT`): a thread that serves guests reads what the
//! page cache holds and leaves the rest to a thread that may wait.
//!
//! A read answers `false` (or `None`) where the kernel says it would wait, or where the file
//! system cannot say so at all: then no read here asks the kernel again, and every read goes the
//! waiting way. It never falls back to a read that may wait: its caller is the thread that
//! answers guests.

use std::fs::File;
use std::io;

/// Fills `buf` from `offset` of `file` where the page cache holds every byte of it, without
/// waiting on the disk or on a lock a writer holds; `false` where the read would wait. A read
/// past the file's end is `UnexpectedEof`. On `false` the bytes of `buf` are unspecified.
pub fn read_exact_nowait(file: &File, offset: u64, buf: &mut [u8]) -> io::Result<bool> {
    let mut done = 0;
    while done < buf.len() {
        let at = offset.saturating_add(done as u64);
        let rest = buf.get_mut(done..).unwrap_or_default();
        match read_once(file, at, rest)? {
            None => return Ok(false),
            Some(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Some(read) => done += read,
        }
    }
    Ok(true)
}

/// Reads up to `buf.len()` bytes from `offset` of `file` where the page cache holds them, without
/// waiting: the bytes read (fewer only at the file's end), or `None` where the read would wait.
pub fn read_up_to_nowait(file: &File, offset: u64, buf: &mut [u8]) -> io::Result<Option<usize>> {
    let mut done = 0;
    while done < buf.len() {
        let at = offset.saturating_add(done as u64);
        let rest = buf.get_mut(done..).unwrap_or_default();
        match read_once(file, at, rest)? {
            None => return Ok(None),
            Some(0) => break,
            Some(read) => done += read,
        }
    }
    Ok(Some(done))
}

/// Whether a file system refused `RWF_NOWAIT`. Process-wide: once one did, no read asks the
/// kernel again.
#[cfg(target_os = "linux")]
static UNSUPPORTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether reads that may not wait are refused at once.
#[cfg(target_os = "linux")]
pub(crate) fn nowait_unsupported() -> bool {
    UNSUPPORTED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Every read that may not wait is refused here.
#[cfg(all(test, not(target_os = "linux")))]
pub(crate) fn nowait_unsupported() -> bool {
    true
}

#[cfg(target_os = "linux")]
fn note_unsupported() {
    if !UNSUPPORTED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        tracing::warn!(
            "the file system cannot refuse to wait for a read: every local read of a guest's \
             bytes goes to a thread that may wait"
        );
    }
}

/// One read without waiting: the bytes read, or `None` where it would wait.
#[cfg(target_os = "linux")]
fn read_once(file: &File, offset: u64, buf: &mut [u8]) -> io::Result<Option<usize>> {
    use rustix::io::{Errno, ReadWriteFlags, preadv2};

    if nowait_unsupported() {
        return Ok(None);
    }
    loop {
        match preadv2(
            file,
            &mut [io::IoSliceMut::new(buf)],
            offset,
            ReadWriteFlags::NOWAIT,
        ) {
            Ok(read) => return Ok(Some(read)),
            Err(Errno::INTR) => {}
            Err(Errno::AGAIN) => return Ok(None),
            Err(Errno::OPNOTSUPP | Errno::INVAL | Errno::NOSYS) => {
                note_unsupported();
                return Ok(None);
            }
            Err(error) => return Err(error.into()),
        }
    }
}

/// No read here can say it would wait: every read goes where waiting holds up nothing.
#[cfg(not(target_os = "linux"))]
fn read_once(_file: &File, _offset: u64, _buf: &mut [u8]) -> io::Result<Option<usize>> {
    Ok(None)
}

#[cfg(test)]
#[path = "nowait.test.rs"]
mod tests;
