//! The engine's I/O through `io_uring`: one ring of 128 entries for each thread that serves a
//! queue, no polling thread, no registered files, no restriction. Each call is one submission,
//! waited for until the kernel completes it, so a request has one kernel operation in flight and
//! its buffer is never released while a submission names it. A completion that answers `EAGAIN`
//! (some kernels do for direct I/O on a busy inode) is issued once more with `IOSQE_ASYNC`.

use std::cell::RefCell;
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::sync::Arc;
use std::time::Duration;

use io_uring::{IoUring, opcode, squeue, types};
use rustix::fs::FallocateFlags;

use super::io::{FileIo, FileRole, IoFactory};

/// The depth of each thread's ring.
pub const RING_DEPTH: u32 = 128;

/// The user data of the one submission a thread has in flight.
const IN_FLIGHT: u64 = 0x4152_434F_5701;

thread_local! {
    static RING: RefCell<Option<IoUring>> = const { RefCell::new(None) };
}

/// A factory of [`UringIo`] for every file.
#[derive(Clone, Copy, Debug, Default)]
pub struct UringFactory;

impl UringFactory {
    /// The factory, after a ring was set up on this thread: a kernel without `io_uring` refuses.
    pub fn probe() -> io::Result<Self> {
        with_ring(|_| Ok(()))?;
        Ok(UringFactory)
    }
}

impl IoFactory for UringFactory {
    fn wrap(&self, file: File, _role: FileRole) -> Arc<dyn FileIo> {
        Arc::new(UringIo { file })
    }
}

/// The I/O of one file through the calling thread's ring.
#[derive(Debug)]
pub struct UringIo {
    file: File,
}

impl UringIo {
    fn fd(&self) -> types::Fd {
        types::Fd(self.file.as_raw_fd())
    }

    /// Runs `entry`, once more with `IOSQE_ASYNC` after an `EAGAIN`; returns its result.
    fn run(&self, entry: &squeue::Entry) -> io::Result<u32> {
        let mut result = submit_and_complete(entry)?;
        if result == -rustix::io::Errno::AGAIN.raw_os_error() {
            result = submit_and_complete(&entry.clone().flags(squeue::Flags::ASYNC))?;
        }
        u32::try_from(result).map_err(|_| io::Error::from_raw_os_error(-result))
    }
}

/// Runs `f` with the calling thread's ring, set up at its first use.
fn with_ring<T>(f: impl FnOnce(&mut IoUring) -> io::Result<T>) -> io::Result<T> {
    RING.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            *slot = Some(IoUring::new(RING_DEPTH)?);
        }
        match slot.as_mut() {
            Some(ring) => f(ring),
            None => Err(io::Error::other("the ring is not set up")),
        }
    })
}

/// Submits `entry` on the calling thread's ring and waits for its completion; returns the
/// completion's result (a negative errno on failure).
#[allow(unsafe_code)]
fn submit_and_complete(entry: &squeue::Entry) -> io::Result<i32> {
    with_ring(|ring| {
        let entry = entry.clone().user_data(IN_FLIGHT);
        // SAFETY: the buffer `entry` names is borrowed by the caller for the whole call, and
        // this function returns only once the kernel completed the entry: after a push, it waits
        // for the completion whatever the wait answers. The thread has no other submission in
        // flight, so the ring has room.
        unsafe { ring.submission().push(&entry) }
            .map_err(|_| io::Error::other("the ring's submission queue is full"))?;
        loop {
            match ring.submit_and_wait(1) {
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                // The submission may be in flight: never return before it completes.
                Err(_) => std::thread::sleep(Duration::from_millis(1)),
            }
            if let Some(completion) = ring.completion().find(|c| c.user_data() == IN_FLIGHT) {
                return Ok(completion.result());
            }
        }
    })
}

impl FileIo for UringIo {
    fn read_at(&self, buf: &mut [u8], offset: u64) -> io::Result<usize> {
        let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        let entry = opcode::Read::new(self.fd(), buf.as_mut_ptr(), len)
            .offset(offset)
            .build();
        self.run(&entry).map(|n| n as usize)
    }

    fn write_at(&self, buf: &[u8], offset: u64) -> io::Result<usize> {
        let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        let entry = opcode::Write::new(self.fd(), buf.as_ptr(), len)
            .offset(offset)
            .build();
        self.run(&entry).map(|n| n as usize)
    }

    fn punch_hole(&self, offset: u64, len: u64) -> io::Result<()> {
        let mode = (FallocateFlags::PUNCH_HOLE | FallocateFlags::KEEP_SIZE).bits();
        let entry = opcode::Fallocate::new(self.fd(), len)
            .offset(offset)
            .mode(mode as i32)
            .build();
        self.run(&entry).map(drop)
    }

    fn allocate(&self, offset: u64, len: u64) -> io::Result<()> {
        let entry = opcode::Fallocate::new(self.fd(), len)
            .offset(offset)
            .mode(FallocateFlags::KEEP_SIZE.bits() as i32)
            .build();
        self.run(&entry).map(drop)
    }

    fn sync_data(&self) -> io::Result<()> {
        let entry = opcode::Fsync::new(self.fd())
            .flags(types::FsyncFlags::DATASYNC)
            .build();
        self.run(&entry).map(drop)
    }
}

#[cfg(test)]
#[path = "uring.test.rs"]
mod tests;
