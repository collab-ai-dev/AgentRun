//! The engine's I/O through `io_uring`, with no polling thread, no registered files and no
//! restriction.
//!
//! The requests of a queue run on the ring of the queue's engine ([`Ring`]), 128 entries, one for
//! each job: a drain of the queue enters the kernel once for everything it started. A completion
//! makes the ring's eventfd readable, which the VMM's event loop waits on.
//!
//! What is no request of a guest (a header, a page of the chain index, a seal, the child of a cut)
//! runs one call at a time on a small ring of the calling thread ([`UringIo`]): the call returns
//! once the kernel completed it. It is another ring than the engine's, so it never takes a
//! completion of a request.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::fmt;
use std::fs::File;
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};
use std::sync::Arc;
use std::time::{Duration, Instant};

use io_uring::{IoUring, opcode, squeue, types};
use rustix::event::EventfdFlags;
use rustix::fs::FallocateFlags;

use super::io::{FileIo, FileRole, IoFactory};
use super::submit::{
    Completion, Op, OpKind, Segments, SubmitCounts, Submitter, Wait, refused_for_now,
};

/// The depth of an engine's ring: one entry for each job.
pub const RING_DEPTH: u32 = 128;
/// The depth of a thread's ring for one call at a time.
const CALL_DEPTH: u32 = 2;
/// How long a kernel that refuses a call for now is asked again.
const REFUSED_FOR: Duration = Duration::from_millis(100);

/// The user data of the one submission a thread has in flight.
const IN_FLIGHT: u64 = 0x4152_434F_5701;

thread_local! {
    static RING: RefCell<Option<IoUring>> = const { RefCell::new(None) };
}

/// A factory of [`UringIo`] for every file, and of a [`Ring`] for every engine.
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

    fn submitter(&self) -> io::Result<Box<dyn Submitter>> {
        Ok(Box::new(Ring::new()?))
    }
}

/// The ring of one engine.
pub struct Ring {
    ring: IoUring,
    /// Readable once a request completed: the ring writes it, and the engine for a request that
    /// ended with no operation.
    event: OwnedFd,
    /// The entries pushed and not taken by the kernel, oldest first.
    untaken: VecDeque<u64>,
    /// The entries left in the submission queue never run: the kernel refused them for too long.
    abandoned: bool,
    /// A timer that waits for its entry: it is given one as the ring is entered, where every job
    /// left one over.
    timer: Option<u64>,
    /// Where the kernel reads the timer's length as it takes the entry.
    after: Box<types::Timespec>,
    counts: SubmitCounts,
}

impl fmt::Debug for Ring {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ring")
            .field("untaken", &self.untaken.len())
            .field("abandoned", &self.abandoned)
            .field("counts", &self.counts)
            .finish_non_exhaustive()
    }
}

impl Ring {
    /// A ring of [`RING_DEPTH`] entries and its eventfd.
    pub fn new() -> io::Result<Self> {
        let ring = IoUring::new(RING_DEPTH)?;
        let event = rustix::event::eventfd(0, EventfdFlags::NONBLOCK | EventfdFlags::CLOEXEC)?;
        ring.submitter().register_eventfd(event.as_raw_fd())?;
        Ok(Ring {
            ring,
            event,
            untaken: VecDeque::new(),
            abandoned: false,
            timer: None,
            after: Box::default(),
            counts: SubmitCounts::default(),
        })
    }

    /// Puts `entry` in the submission queue; answers whether it had room.
    #[allow(unsafe_code)]
    fn push_entry(&mut self, user: u64, entry: &squeue::Entry) -> bool {
        let entry = entry.clone().user_data(user);
        // SAFETY: the caller of `push` keeps the memory and the file the entry names valid until its
        // completion was reaped or `abandon` gave it back; a timer names this ring's own box.
        let pushed = unsafe { self.ring.submission().push(&entry) }.is_ok();
        if pushed {
            self.untaken.push_back(user);
        }
        pushed
    }

    /// Waits for a completion with nothing given to the kernel, whatever the submission queue holds.
    #[allow(unsafe_code)]
    fn wait_only(&mut self, wait: Wait) -> io::Result<()> {
        /// `IORING_ENTER_GETEVENTS`.
        const GETEVENTS: u32 = 1;
        match wait {
            Wait::No => Ok(()),
            // SAFETY: the call names no memory: it gives no signal mask.
            Wait::One => unsafe {
                self.ring
                    .submitter()
                    .enter::<std::ffi::c_void>(0, 1, GETEVENTS, None)
            }
            .map(drop),
            Wait::OneWithin(wait) => {
                let until = Instant::now() + wait;
                while self.ring.completion().is_empty() && Instant::now() < until {
                    std::hint::spin_loop();
                }
                Ok(())
            }
        }
    }
}

impl Submitter for Ring {
    #[allow(unsafe_code)]
    unsafe fn push(&mut self, op: Op<'_>) {
        // An operation that no entry can carry fails as one on a closed descriptor does.
        let entry = entry_of(&op).unwrap_or_else(|| opcode::Close::new(types::Fd(-1)).build());
        let pushed = self.push_entry(op.user, &entry);
        debug_assert!(pushed, "the ring has an entry for each job");
    }

    fn push_timer(&mut self, user: u64, after: Duration) {
        *self.after = types::Timespec::from(after);
        self.timer = Some(user);
    }

    fn untaken(&self) -> usize {
        self.untaken.len() + usize::from(self.timer.is_some())
    }

    fn enter(&mut self, wait: Wait) -> io::Result<()> {
        if self.abandoned {
            return self.wait_only(wait);
        }
        if let Some(user) = self.timer {
            let entry = opcode::Timeout::new(&raw const *self.after).build();
            if self.push_entry(user, &entry) {
                self.timer = None;
            }
        }
        loop {
            let given = self.untaken.len();
            if given == 0 && wait == Wait::No {
                return Ok(());
            }
            let entered = match wait {
                Wait::No => self.ring.submit(),
                Wait::One => self.ring.submit_and_wait(1),
                Wait::OneWithin(wait) => {
                    let wait = types::Timespec::from(wait);
                    let args = types::SubmitArgs::new().timespec(&wait);
                    self.ring.submitter().submit_with_args(1, &args)
                }
            };
            let left = self.ring.submission().len();
            let taken = given.saturating_sub(left);
            self.untaken.drain(..taken);
            if taken > 0 {
                self.counts.enters += 1;
                self.counts.operations += taken as u64;
            }
            match entered {
                // The kernel stopped at an entry it could not take: the next call says why.
                Ok(_) if left > 0 => {}
                Ok(_) => return Ok(()),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                    if left == 0 {
                        return Ok(());
                    }
                }
                Err(error) if is_timeout(&error) => return Ok(()),
                Err(error) => return Err(error),
            }
        }
    }

    fn abandon(&mut self) -> Vec<u64> {
        self.abandoned = true;
        self.untaken.drain(..).chain(self.timer.take()).collect()
    }

    fn reap(&mut self, into: &mut Vec<Completion>) {
        // The queue's head moves once, as the iterator is dropped.
        into.extend(self.ring.completion().map(|entry| Completion {
            user: entry.user_data(),
            result: result_of(entry.result()),
        }));
    }

    fn notifier(&self) -> Option<BorrowedFd<'_>> {
        Some(self.event.as_fd())
    }

    fn signal(&self) {
        // An event that is readable already stays so.
        let _ = rustix::io::write(&self.event, &1u64.to_ne_bytes());
    }

    fn counts(&self) -> SubmitCounts {
        self.counts
    }
}

fn is_timeout(error: &io::Error) -> bool {
    error.raw_os_error() == Some(rustix::io::Errno::TIME.raw_os_error())
}

/// What a completion's `result` says: the bytes moved, or a negative errno.
fn result_of(result: i32) -> io::Result<u64> {
    u64::try_from(result).map_err(|_| io::Error::from_raw_os_error(result.saturating_neg()))
}

/// The entry of `op`; none for I/O with no descriptor, or for more bytes than one takes.
#[allow(unsafe_code)]
fn entry_of(op: &Op<'_>) -> Option<squeue::Entry> {
    let fd = types::Fd(op.io.descriptor()?.as_raw_fd());
    let one = |segments: Segments| {
        // SAFETY: the caller of `push` keeps the operation's segments where they are.
        match unsafe { segments.list() } {
            [one] => Some((one.base(), u32::try_from(one.len()).ok()?)),
            _ => None,
        }
    };
    let entry = match op.kind {
        OpKind::Read(segments) if segments.count() == 1 => {
            let (base, len) = one(segments)?;
            opcode::Read::new(fd, base, len).offset(op.offset).build()
        }
        OpKind::Write(segments) if segments.count() == 1 => {
            let (base, len) = one(segments)?;
            opcode::Write::new(fd, base, len).offset(op.offset).build()
        }
        OpKind::Read(segments) => {
            let count = u32::try_from(segments.count()).ok()?;
            opcode::Readv::new(fd, segments.as_ptr().cast(), count)
                .offset(op.offset)
                .build()
        }
        OpKind::Write(segments) => {
            let count = u32::try_from(segments.count()).ok()?;
            opcode::Writev::new(fd, segments.as_ptr().cast(), count)
                .offset(op.offset)
                .build()
        }
        OpKind::Allocate { len } => opcode::Fallocate::new(fd, len)
            .offset(op.offset)
            .mode(FallocateFlags::KEEP_SIZE.bits() as i32)
            .build(),
        OpKind::Punch { len } => opcode::Fallocate::new(fd, len)
            .offset(op.offset)
            .mode((FallocateFlags::PUNCH_HOLE | FallocateFlags::KEEP_SIZE).bits() as i32)
            .build(),
        OpKind::Sync => opcode::Fsync::new(fd)
            .flags(types::FsyncFlags::DATASYNC)
            .build(),
    };
    Some(if op.again {
        entry.flags(squeue::Flags::ASYNC)
    } else {
        entry
    })
}

/// Runs `f` with the calling thread's ring, set up at its first use.
fn with_ring<T>(f: impl FnOnce(&mut IoUring) -> io::Result<T>) -> io::Result<T> {
    RING.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            *slot = Some(IoUring::new(CALL_DEPTH)?);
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
    let answer = with_ring(|ring| {
        let entry = entry.clone().user_data(IN_FLIGHT);
        // SAFETY: the buffer `entry` names is borrowed by the caller for the whole call, and
        // this function returns only once the kernel completed the entry, or once the ring that
        // holds an entry the kernel never took is gone. The thread has no other submission in
        // flight, so the ring has room.
        unsafe { ring.submission().push(&entry) }
            .map_err(|_| io::Error::other("the ring's submission queue is full"))?;
        let mut refused: Option<Instant> = None;
        loop {
            let entered = ring.submit_and_wait(1);
            if let Some(completion) = ring.completion().find(|c| c.user_data() == IN_FLIGHT) {
                return Ok(Ok(completion.result()));
            }
            let Err(error) = entered else { continue };
            // While the kernel holds the operation the call goes on: its buffer may be written.
            if error.kind() == io::ErrorKind::Interrupted || ring.submission().is_empty() {
                continue;
            }
            let since = *refused.get_or_insert_with(Instant::now);
            if !refused_for_now(&error) || since.elapsed() >= REFUSED_FOR {
                return Ok(Err(error));
            }
            std::hint::spin_loop();
        }
    })?;
    answer.inspect_err(|_| {
        // The entry the kernel did not take goes with its ring.
        RING.with(|cell| *cell.borrow_mut() = None);
    })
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

    fn descriptor(&self) -> Option<BorrowedFd<'_>> {
        Some(self.file.as_fd())
    }
}

#[cfg(test)]
#[path = "uring.test.rs"]
mod tests;
