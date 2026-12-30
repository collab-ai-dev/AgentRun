//! What an engine hands the kernel: the memory a request names, the operations its jobs need, and
//! the [`Submitter`] that runs them.
//!
//! A job has at most one operation in flight; the engine keeps up to 128 jobs. A submitter takes
//! operations one at a time ([`Submitter::push`]) and gives them to the kernel together
//! ([`Submitter::enter`]): one kernel entry for everything a drain of a queue started. On Linux
//! that is a ring for each engine (`uring::Ring`). [`Positional`] runs each operation where it is
//! pushed, with the calls of [`FileIo`]: other platforms, the node's own use of the engine, and
//! tests, whose doubles of [`FileIo`] then see one call for each operation.

use std::collections::VecDeque;
use std::fmt;
use std::io::{self, IoSlice, IoSliceMut};
use std::os::fd::BorrowedFd;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::io::FileIo;

/// The most segments one kernel operation takes.
pub const MAX_SEGMENTS: usize = 1_024;

/// One range of memory that a request reads into or writes from, as the kernel takes it: the
/// layout of an `iovec`. The guest may change the memory at any time, so its bytes are never
/// borrowed as a slice of this process but where a call hands them to the kernel.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Segment {
    base: *mut u8,
    len: usize,
}

const _: () = assert!(
    size_of::<Segment>() == size_of::<IoSlice<'_>>()
        && align_of::<Segment>() == align_of::<IoSlice<'_>>()
);

// SAFETY: a segment is an address and a length. Whoever reads or writes through it answers for the
// memory (the contract of `CowEngine::enqueue_read` and `enqueue_write`), on whatever thread.
#[allow(unsafe_code)]
unsafe impl Send for Segment {}
// SAFETY: as above; a shared segment gives no access by itself.
#[allow(unsafe_code)]
unsafe impl Sync for Segment {}

impl Segment {
    /// `len` bytes at `base`.
    pub fn new(base: *mut u8, len: usize) -> Self {
        Segment { base, len }
    }

    /// The bytes of `slice`, to write from.
    pub fn of(slice: &IoSlice<'_>) -> Self {
        Segment::new(slice.as_ptr().cast_mut(), slice.len())
    }

    /// The bytes of `slice`, to read into.
    pub fn of_mut(slice: &mut IoSliceMut<'_>) -> Self {
        Segment::new(slice.as_mut_ptr(), slice.len())
    }

    /// Where it begins.
    pub fn base(&self) -> *mut u8 {
        self.base
    }

    /// Its length in bytes.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether it holds no byte.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Its bytes from `skip` on, at most `len` of them.
    pub(crate) fn part(&self, skip: usize, len: usize) -> Segment {
        let skip = skip.min(self.len);
        Segment::new(self.base.wrapping_add(skip), len.min(self.len - skip))
    }
}

/// The segments of one operation: a list its job keeps where it is until the operation ended.
#[derive(Clone, Copy, Debug)]
pub struct Segments {
    first: *const Segment,
    count: usize,
}

// SAFETY: a place and a length, as a segment is; whoever reads the list answers for it.
#[allow(unsafe_code)]
unsafe impl Send for Segments {}
// SAFETY: as above.
#[allow(unsafe_code)]
unsafe impl Sync for Segments {}

impl Segments {
    /// The segments of `list`.
    pub fn of(list: &[Segment]) -> Self {
        Segments {
            first: list.as_ptr(),
            count: list.len(),
        }
    }

    /// The first of them.
    pub fn as_ptr(&self) -> *const Segment {
        self.first
    }

    /// How many there are.
    pub fn count(&self) -> usize {
        self.count
    }

    /// The list.
    ///
    /// # Safety
    ///
    /// The list it was made of is still where it was, and nobody changes it meanwhile.
    #[allow(unsafe_code)]
    pub unsafe fn list(&self) -> &[Segment] {
        // SAFETY: made of a slice, which the caller says is still there.
        unsafe { std::slice::from_raw_parts(self.first, self.count) }
    }
}

/// What an operation does with its file.
#[derive(Clone, Copy, Debug)]
pub enum OpKind {
    /// Reads into the segments.
    Read(Segments),
    /// Writes from the segments.
    Write(Segments),
    /// Allocates `len` bytes as unwritten extents, keeping the file's size.
    Allocate { len: u64 },
    /// Gives back the allocation of `len` bytes, keeping the file's size.
    Punch { len: u64 },
    /// Writes the file's data to its device.
    Sync,
}

/// One kernel operation of a job.
#[derive(Clone, Copy, Debug)]
pub struct Op<'a> {
    /// What its completion carries.
    pub user: u64,
    /// The file.
    pub io: &'a Arc<dyn FileIo>,
    /// Where in the file.
    pub offset: u64,
    /// What it does.
    pub kind: OpKind,
    /// It was refused for now (`EAGAIN`) and is asked again: it runs on a thread of the kernel's.
    pub again: bool,
}

/// The end of an operation: the bytes it moved, or why it failed.
#[derive(Debug)]
pub struct Completion {
    pub user: u64,
    pub result: io::Result<u64>,
}

/// How long an [`Submitter::enter`] waits for a completion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// Not at all.
    No,
    /// Until there is one.
    One,
    /// Until there is one, this long at most.
    OneWithin(Duration),
}

/// Runs the operations of one engine.
pub trait Submitter: Send + Sync + fmt::Debug {
    /// Takes `op`, to run once [`Submitter::enter`] is called. The submitter has room for one
    /// operation of each of the engine's jobs, and one timer.
    ///
    /// # Safety
    ///
    /// The segments `op` names, the memory they name and its file stay valid until the operation's
    /// completion was reaped, or [`Submitter::abandon`] gave it back.
    #[allow(unsafe_code)]
    unsafe fn push(&mut self, op: Op<'_>);

    /// Takes a timer, which completes with `user` once `after` passed, whatever its result says; one
    /// at a time.
    fn push_timer(&mut self, user: u64, after: Duration);

    /// What was pushed and not taken by the kernel yet.
    fn untaken(&self) -> usize;

    /// Gives the kernel everything that was pushed, and waits as `wait` says. On an error some of it
    /// may be untaken, and the next call tries it again. A wait may end with no completion.
    fn enter(&mut self, wait: Wait) -> io::Result<()>;

    /// Gives back what the kernel never took, which then never runs; the submitter takes no other
    /// operation and only waits for what the kernel holds.
    fn abandon(&mut self) -> Vec<u64>;

    /// Moves the completions that are there to the end of `into`.
    fn reap(&mut self, into: &mut Vec<Completion>);

    /// The descriptor that becomes readable at each completion, where the submitter has one.
    fn notifier(&self) -> Option<BorrowedFd<'_>> {
        None
    }

    /// Makes [`Submitter::notifier`] readable: a request ended with no kernel operation.
    fn signal(&self) {}

    /// The kernel entries so far and the operations they gave the kernel.
    fn counts(&self) -> SubmitCounts;
}

/// Whether the kernel refuses submissions for now: it has no memory for a request, or its
/// completions wait to be taken.
pub(crate) fn refused_for_now(error: &io::Error) -> bool {
    use rustix::io::Errno;
    [Errno::AGAIN, Errno::NOMEM, Errno::BUSY]
        .iter()
        .any(|errno| error.raw_os_error() == Some(errno.raw_os_error()))
}

/// How often an engine entered the kernel, and with how much.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SubmitCounts {
    /// Kernel entries that gave it operations.
    pub enters: u64,
    /// The operations given.
    pub operations: u64,
}

/// Runs each operation where it is pushed, one call of [`FileIo`] each.
#[derive(Debug, Default)]
pub struct Positional {
    done: VecDeque<Completion>,
    timer: Option<(u64, Instant)>,
    fresh: u64,
    counts: SubmitCounts,
}

impl Submitter for Positional {
    #[allow(unsafe_code)]
    unsafe fn push(&mut self, op: Op<'_>) {
        let result = match op.kind {
            // SAFETY: the caller keeps the segments and their memory valid for the whole call.
            OpKind::Read(segments) => unsafe {
                read_segments(op.io.as_ref(), segments.list(), op.offset)
            },
            // SAFETY: as above.
            OpKind::Write(segments) => unsafe {
                write_segments(op.io.as_ref(), segments.list(), op.offset)
            },
            OpKind::Allocate { len } => op.io.allocate(op.offset, len).map(|()| 0),
            OpKind::Punch { len } => op.io.punch_hole(op.offset, len).map(|()| 0),
            OpKind::Sync => op.io.sync_data().map(|()| 0),
        };
        self.fresh += 1;
        self.done.push_back(Completion {
            user: op.user,
            result,
        });
    }

    fn push_timer(&mut self, user: u64, after: Duration) {
        self.timer = Some((user, Instant::now() + after));
    }

    fn untaken(&self) -> usize {
        usize::try_from(self.fresh).unwrap_or(usize::MAX)
    }

    fn enter(&mut self, wait: Wait) -> io::Result<()> {
        if self.fresh > 0 {
            self.counts.enters += 1;
            self.counts.operations += self.fresh;
            self.fresh = 0;
        }
        let until = match wait {
            Wait::No => return Ok(()),
            Wait::One => None,
            Wait::OneWithin(wait) => Some(Instant::now() + wait),
        };
        // Every operation is done already: only the timer can be waited for.
        if self.done.is_empty()
            && let Some((_, due)) = self.timer
        {
            let due = until.map_or(due, |until| until.min(due));
            std::thread::sleep(due.saturating_duration_since(Instant::now()));
        }
        Ok(())
    }

    fn abandon(&mut self) -> Vec<u64> {
        Vec::new()
    }

    fn reap(&mut self, into: &mut Vec<Completion>) {
        into.extend(self.done.drain(..));
        if let Some((user, _)) = self.timer.take_if(|(_, due)| Instant::now() >= *due) {
            into.push(Completion {
                user,
                result: Ok(0),
            });
        }
    }

    fn counts(&self) -> SubmitCounts {
        self.counts
    }
}

/// `len` bytes that begin at a multiple of 4,096: a file opened for direct I/O takes them.
struct Gathered {
    bytes: Vec<u8>,
    from: usize,
    len: usize,
}

impl Gathered {
    fn new(len: usize) -> Self {
        let bytes = vec![0u8; len + 4_096];
        let from = bytes.as_ptr().align_offset(4_096).min(4_096);
        Gathered { bytes, from, len }
    }

    fn bytes(&mut self) -> &mut [u8] {
        &mut self.bytes[self.from..self.from + self.len]
    }
}

/// Reads into `segments` with one call: by way of a buffer where there are several.
///
/// # Safety
///
/// Each segment's memory is valid for writes, and nobody else borrows it.
#[allow(unsafe_code)]
unsafe fn read_segments(io: &dyn FileIo, segments: &[Segment], offset: u64) -> io::Result<u64> {
    if let [one] = segments {
        // SAFETY: the caller's promise for this segment.
        let bytes = unsafe { std::slice::from_raw_parts_mut(one.base, one.len) };
        return io.read_at(bytes, offset).map(|n| n as u64);
    }
    let mut gathered = Gathered::new(segments.iter().map(Segment::len).sum());
    let read = io.read_at(gathered.bytes(), offset)?;
    let mut left = &gathered.bytes()[..read];
    for segment in segments {
        let (part, rest) = left.split_at(segment.len.min(left.len()));
        // SAFETY: `part` is at most the segment's length, whose memory the caller promises; the
        // buffer is another allocation.
        unsafe { std::ptr::copy_nonoverlapping(part.as_ptr(), segment.base, part.len()) };
        left = rest;
    }
    Ok(read as u64)
}

/// Writes `segments` with one call: by way of a buffer where there are several.
///
/// # Safety
///
/// Each segment's memory is valid for reads.
#[allow(unsafe_code)]
unsafe fn write_segments(io: &dyn FileIo, segments: &[Segment], offset: u64) -> io::Result<u64> {
    if let [one] = segments {
        // SAFETY: the caller's promise for this segment.
        let bytes = unsafe { std::slice::from_raw_parts(one.base, one.len) };
        return io.write_at(bytes, offset).map(|n| n as u64);
    }
    let mut gathered = Gathered::new(segments.iter().map(Segment::len).sum());
    let mut left = gathered.bytes();
    for segment in segments {
        let (part, rest) = left.split_at_mut(segment.len);
        // SAFETY: `part` is exactly the segment's length, whose memory the caller promises; the
        // buffer is another allocation.
        unsafe { std::ptr::copy_nonoverlapping(segment.base, part.as_mut_ptr(), part.len()) };
        left = rest;
    }
    io.write_at(gathered.bytes(), offset).map(|n| n as u64)
}

/// A place in a list of segments.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cursor {
    index: usize,
    skip: usize,
}

impl Cursor {
    /// The next part of `list`, at most `len` bytes and not empty; none at the list's end.
    fn next(&mut self, list: &[Segment], len: u64) -> Option<Segment> {
        if len == 0 {
            return None;
        }
        loop {
            let segment = list.get(self.index)?;
            let part = segment.part(self.skip, usize::try_from(len).unwrap_or(usize::MAX));
            self.skip += part.len;
            if self.skip >= segment.len {
                self.index += 1;
                self.skip = 0;
            }
            if !part.is_empty() {
                return Some(part);
            }
        }
    }

    /// Passes over the next `len` bytes of `list`.
    pub(crate) fn skip(&mut self, list: &[Segment], len: u64) {
        let mut left = len;
        while let Some(part) = self.next(list, left) {
            left -= part.len as u64;
        }
    }

    /// Takes the next `len` bytes of `list`, in at most [`MAX_SEGMENTS`] segments, and answers how
    /// many it took. They are `list` itself where they are all of it, and in `run` otherwise.
    pub(crate) fn take<'a>(
        &mut self,
        list: &'a [Segment],
        len: u64,
        run: &'a mut Vec<Segment>,
    ) -> (&'a [Segment], u64) {
        if *self == Cursor::default()
            && list.len() <= MAX_SEGMENTS
            && list.iter().map(|s| s.len as u64).sum::<u64>() == len
        {
            self.index = list.len();
            return (list, len);
        }
        run.clear();
        let mut taken = 0;
        while run.len() < MAX_SEGMENTS
            && let Some(part) = self.next(list, len - taken)
        {
            taken += part.len as u64;
            run.push(part);
        }
        (run, taken)
    }

    /// Fills the next `len` bytes of `list` with zeros.
    ///
    /// # Safety
    ///
    /// The memory of `list` is valid for writes.
    #[allow(unsafe_code)]
    pub(crate) unsafe fn zero(&mut self, list: &[Segment], len: u64) {
        let mut left = len;
        while let Some(part) = self.next(list, left) {
            // SAFETY: `part` lies inside a segment, whose memory the caller promises.
            unsafe { std::ptr::write_bytes(part.base, 0, part.len) };
            left -= part.len as u64;
        }
    }

    /// Copies the next bytes of `list` into `out`, as many as both have.
    ///
    /// # Safety
    ///
    /// The memory of `list` is valid for reads and no part of `out`.
    #[allow(unsafe_code)]
    pub(crate) unsafe fn copy(&mut self, list: &[Segment], out: &mut [u8]) {
        let mut at = 0;
        while let Some(part) = self.next(list, (out.len() - at) as u64) {
            // SAFETY: `part` is at most what is left of `out`, inside a segment whose memory the
            // caller promises.
            unsafe { std::ptr::copy_nonoverlapping(part.base, out[at..].as_mut_ptr(), part.len) };
            at += part.len;
        }
    }
}

#[cfg(test)]
#[path = "submit.test.rs"]
mod tests;
