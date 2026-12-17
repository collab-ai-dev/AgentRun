//! Reads that never wait on the disk (`RWF_NOWAIT`): a thread that serves guests reads what the
//! page cache holds and leaves the rest to a thread that may wait.
//!
//! A read answers `false` (or `None`) where the kernel says it would wait, or where the file's
//! file system cannot say so at all (a tmpfs on some kernels): every read of such a file goes
//! the waiting way, the kernel refusing each at once, while files of other file systems are still
//! read here. It never falls back to a read that may wait: its caller is the thread that answers
//! guests.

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

/// Whether `file`'s file system can refuse to wait for a read, so that a read here may answer:
/// `false` where it cannot, and off Linux. Reads at most one byte, at the file's start.
pub fn refuses_waits(file: &File) -> io::Result<bool> {
    #[cfg(target_os = "linux")]
    {
        use rustix::io::{Errno, ReadWriteFlags, preadv2};

        // A read of no bytes answers before the kernel looks at its flags: one byte is asked.
        let mut byte = [0u8; 1];
        loop {
            match preadv2(
                file,
                &mut [io::IoSliceMut::new(&mut byte)],
                0,
                ReadWriteFlags::NOWAIT,
            ) {
                Ok(_) | Err(Errno::AGAIN) => return Ok(true),
                Err(Errno::INTR) => {}
                Err(Errno::OPNOTSUPP | Errno::INVAL | Errno::NOSYS) => return Ok(false),
                Err(error) => return Err(error.into()),
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = file;
        Ok(false)
    }
}

/// Logs, once a process, that a file system refused to say whether a read would wait.
#[cfg(target_os = "linux")]
fn note_unsupported() {
    static WARNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if !WARNED.swap(true, std::sync::atomic::Ordering::Relaxed) {
        tracing::warn!(
            "a file system cannot refuse to wait for a read: every local read of a guest's bytes \
             from it goes to a thread that may wait"
        );
    }
}

/// One read without waiting: the bytes read, or `None` where it would wait or the file system
/// cannot say. A refusal is the file's alone: the kernel answers it before any work, so asking
/// again costs one call, and a file elsewhere is still read here.
#[cfg(target_os = "linux")]
fn read_once(file: &File, offset: u64, buf: &mut [u8]) -> io::Result<Option<usize>> {
    use rustix::io::{Errno, ReadWriteFlags, preadv2};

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

/// A temporary directory whose file system can refuse to wait for a read, so a test's reads that
/// may not wait can answer: the system's temporary directory where it can (a tmpfs may not),
/// else `/var/tmp`, else the running test binary's directory. Off Linux, the system's.
#[cfg(test)]
pub(crate) fn nowait_tempdir() -> tempfile::TempDir {
    #[cfg(target_os = "linux")]
    {
        let beside_binary = std::env::current_exe()
            .ok()
            .and_then(|binary| binary.parent().map(std::path::Path::to_path_buf));
        let candidates = [
            Some(std::env::temp_dir()),
            Some("/var/tmp".into()),
            beside_binary,
        ];
        for base in candidates.into_iter().flatten() {
            let Ok(dir) = tempfile::tempdir_in(&base) else {
                continue;
            };
            let probe = dir.path().join("probe");
            let refuses = std::fs::write(&probe, b"probe")
                .and_then(|()| File::open(&probe))
                .and_then(|file| refuses_waits(&file));
            if matches!(refuses, Ok(true)) {
                return dir;
            }
        }
        panic!(
            "no file system here can refuse to wait for a read: set TMPDIR to a directory of a \
             disk file system"
        );
    }
    #[cfg(not(target_os = "linux"))]
    tempfile::tempdir().unwrap_or_else(|error| panic!("no temporary directory: {error}"))
}

#[cfg(test)]
#[path = "nowait.test.rs"]
mod tests;
