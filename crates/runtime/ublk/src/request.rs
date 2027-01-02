//! A device's requests: each tag's descriptor mapped to an operation on the device's bytes, and
//! the backing that answers it. Which bytes a backing holds is its owner's business; a device
//! only carries requests to it.

use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use agentrun_error::BoxError;
use agentrun_layer_codec::ByteSource;
use agentrun_remote_reads::{BrokerObject, ObjectRef, RangeBroker, ReadKind};
use agentrun_ublk_sys::UblkIoDescriptor;
use agentrun_ublk_sys::abi::{
    UBLK_IO_F_FUA, UBLK_IO_OP_DISCARD, UBLK_IO_OP_FLUSH, UBLK_IO_OP_READ, UBLK_IO_OP_WRITE,
    UBLK_IO_OP_WRITE_ZEROES,
};
use arc_swap::ArcSwapOption;

use crate::error::{AbandonedSnafu, UnsupportedSnafu};
use crate::shape::SECTOR;
use crate::spares::SpareShard;

/// Linux error numbers a request is answered with (the kernel reads them, whatever the
/// platform this code is tested on).
pub mod errno {
    pub const ENOENT: i32 = 2;
    pub const EIO: i32 = 5;
    pub const ENXIO: i32 = 6;
    pub const ENODEV: i32 = 19;
    pub const EINVAL: i32 = 22;
    pub const EROFS: i32 = 30;
    pub const EOPNOTSUPP: i32 = 95;
}

/// The bytes a device serves.
pub trait BlockBacking: Send + Sync {
    /// The bytes of the disk.
    fn size(&self) -> u64;

    /// Fills `buf` with the bytes at `offset`.
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), BoxError>;

    /// Fills `buf` with the bytes at `offset` only if it can without waiting, on the ring thread
    /// that took the request; answers whether it did. On `false` the bytes of `buf` are
    /// unspecified and the read is made elsewhere. The default waits on nothing and reads
    /// nothing.
    fn read_now(&self, offset: u64, buf: &mut [u8]) -> Result<bool, BoxError> {
        let _ = (offset, buf);
        Ok(false)
    }

    /// Starts a read of `length` bytes at `offset` that waits holding no thread: the backing
    /// answers through `done` when its bytes are ready, from whatever thread has them. The
    /// default starts none, and the read goes to the device I/O pool.
    fn read_detached(&self, offset: u64, length: usize, done: Detached) -> Handed {
        let _ = (offset, length);
        Handed::NotStarted(done)
    }

    /// Writes `data` at `offset`; a read-only backing refuses.
    fn write_at(&self, offset: u64, data: &[u8]) -> Result<(), BoxError> {
        let _ = (offset, data);
        Err(BoxError::new(
            UnsupportedSnafu {
                what: "a write to a read-only device",
            }
            .build(),
        ))
    }

    /// Makes what was written durable.
    fn flush(&self) -> Result<(), BoxError> {
        Ok(())
    }

    /// Discards `length` bytes at `offset`, or writes them as zeroes where `zero`.
    fn discard(&self, offset: u64, length: u64, zero: bool) -> Result<(), BoxError> {
        let _ = (offset, length, zero);
        Err(BoxError::new(
            UnsupportedSnafu {
                what: "a discard on this device",
            }
            .build(),
        ))
    }
}

/// A read-only backing over one byte source: an object read through a broker, a decoded
/// chain, bytes in memory.
#[derive(Debug)]
pub struct SourceBacking<S> {
    source: S,
}

impl<S: ByteSource + Send + Sync> SourceBacking<S> {
    /// The backing of `source`.
    pub fn new(source: S) -> Self {
        SourceBacking { source }
    }
}

impl SourceBacking<BrokerObject> {
    /// The backing of `object` read through `broker` as a guest's reads.
    pub fn broker(broker: &RangeBroker, object: ObjectRef) -> Self {
        SourceBacking::new(broker.byte_source(object, ReadKind::Guest))
    }
}

impl<S: ByteSource + Send + Sync> BlockBacking for SourceBacking<S> {
    fn size(&self) -> u64 {
        self.source.len()
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), BoxError> {
        self.source
            .read_exact_at(offset, buf)
            .map_err(BoxError::new)
    }

    fn read_now(&self, offset: u64, buf: &mut [u8]) -> Result<bool, BoxError> {
        self.source.read_held(offset, buf).map_err(BoxError::new)
    }
}

/// Whether a backing started a read that waits.
#[derive(Debug)]
pub enum Handed {
    /// The backing holds the read: it answers through its [`Detached`].
    Started,
    /// The backing started none: the read is the caller's again, with its answer channel. The
    /// caller reads it elsewhere with no inspection a wrapper attached on the way: a read is
    /// counted and recorded where it is read (`read_at`), once.
    NotStarted(Detached),
}

/// How a request handed off ended, as its answer channel carries it.
type Answering = Box<dyn FnOnce(Vec<u8>, Answer) + Send>;

/// A look at how a read handed off went, before it is answered.
type Inspecting = Box<dyn FnOnce(&Result<(), BoxError>) + Send>;

/// The answer channel of a read handed off a ring thread. Finishing it answers the read, and
/// its ring thread commits it; one dropped unanswered (a runtime shutting down, a panic in its
/// task) answers its read `EIO`, so no guest request stays outstanding. A panic fails the device
/// too.
pub struct Detached {
    answering: Option<Answering>,
    first: Option<Inspecting>,
    spares: Option<&'static SpareShard>,
}

impl fmt::Debug for Detached {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Detached")
            .field("armed", &self.answering.is_some())
            .finish_non_exhaustive()
    }
}

impl Detached {
    /// A channel whose answer `answering` takes: the read's buffer and how it went.
    pub fn new(answering: impl FnOnce(Vec<u8>, Result<(), BoxError>) + Send + 'static) -> Self {
        Detached::answering(move |buf, answer| {
            let read = match answer {
                Answer::Done { .. } => Ok(()),
                Answer::Failed { .. } | Answer::Panicked => {
                    Err(BoxError::new(AbandonedSnafu.build()))
                }
            };
            answering(buf, read);
        })
    }

    /// A channel whose answer `answering` takes as the request's answer.
    pub(crate) fn answering(answering: impl FnOnce(Vec<u8>, Answer) + Send + 'static) -> Self {
        Detached {
            answering: Some(Box::new(answering)),
            first: None,
            spares: None,
        }
    }

    /// The channel lending its buffer from `spares`, its ring thread's.
    pub(crate) fn lending(mut self, spares: &'static SpareShard) -> Self {
        self.spares = Some(spares);
        self
    }

    /// A buffer of `length` bytes for the read's answer, lent from its ring thread's spares; its
    /// bytes are unspecified until the read writes them.
    pub fn buffer(&self, length: usize) -> Vec<u8> {
        match self.spares {
            Some(spares) => spares.lend(length),
            None => vec![0u8; length],
        }
    }

    /// Answers the read: `buf` holds its bytes where `read` succeeded.
    pub fn finish(mut self, buf: Vec<u8>, read: Result<(), BoxError>) {
        if let Some(first) = self.first.take() {
            first(&read);
        }
        let answer = match read {
            Ok(()) => Answer::Done {
                bytes: u32::try_from(buf.len()).unwrap_or(u32::MAX),
            },
            Err(_) => Answer::Failed { errno: errno::EIO },
        };
        if let Some(answering) = self.answering.take() {
            answering(buf, answer);
        }
    }

    /// Answers the read as one whose backing panicked: `EIO`, and the device's failure.
    pub(crate) fn panicked(mut self) {
        if let Some(answering) = self.answering.take() {
            answering(Vec::new(), Answer::Panicked);
        }
    }

    /// The same channel with no inspection: a read a backing gave back is read elsewhere, where
    /// it is counted, and the looks attached on the way would count it again.
    pub fn uninspected(mut self) -> Self {
        self.first = None;
        self
    }

    /// Runs `first` with how the read went before it is answered (a counting or recording
    /// wrapper's look at a read that waits, where it is actually read).
    pub fn inspect(mut self, first: impl FnOnce(&Result<(), BoxError>) + Send + 'static) -> Self {
        self.first = Some(match self.first.take() {
            Some(earlier) => Box::new(move |read: &Result<(), BoxError>| {
                earlier(read);
                first(read);
            }),
            None => Box::new(first),
        });
        self
    }
}

impl Drop for Detached {
    fn drop(&mut self) {
        // Dropped as its task unwinds: the backing panicked, as one that panics in a read of a
        // ring thread or of the pool does.
        let answer = if std::thread::panicking() {
            Answer::Panicked
        } else {
            Answer::Failed { errno: errno::EIO }
        };
        if let Some(answering) = self.answering.take() {
            answering(Vec::new(), answer);
        }
    }
}

/// Hands `request`, a read, to `backend`'s backing as one that waits holding no thread.
pub fn detach(backend: &BackendSlot, request: &IoRequest, done: Detached) -> Handed {
    let Some(bound) = backend.current() else {
        return Handed::NotStarted(done);
    };
    bound
        .backing
        .read_detached(request.offset, request.length as usize, done)
}

/// Whether a request is a large read: more than half the device's largest transfer.
pub fn is_large_read(desc: &UblkIoDescriptor, max_io_bytes: u32) -> bool {
    desc.op() == UBLK_IO_OP_READ
        && u64::from(desc.nr_sectors) * SECTOR > u64::from(max_io_bytes / 2)
}

/// Orders the items of each queue, which `queue` names, so that every item `large` calls small
/// comes before any large one of its queue, each group in its order. A queue keeps its places:
/// a large read of one device waits for no small read of another.
pub fn large_last<T: Clone>(
    items: &mut [T],
    queue: impl Fn(&T) -> u32,
    large: impl Fn(&T) -> bool,
) {
    let mut places: Vec<(u32, usize)> = items
        .iter()
        .enumerate()
        .map(|(at, item)| (queue(item), at))
        .collect();
    places.sort_unstable();
    let before = items.to_vec();
    for queue in places.chunk_by(|a, b| a.0 == b.0) {
        let mut ordered: Vec<&T> = queue.iter().filter_map(|&(_, at)| before.get(at)).collect();
        // The sort is stable and keys only by the group.
        ordered.sort_by_key(|item| large(item));
        for (&(_, at), item) in queue.iter().zip(ordered) {
            if let Some(place) = items.get_mut(at) {
                place.clone_from(item);
            }
        }
    }
}

/// A device's backend, bound or fenced: a fenced device answers every request with an error and
/// reads nothing, so it caches nothing of the disk it served last.
#[derive(Debug, Default)]
pub struct BackendSlot {
    bound: ArcSwapOption<Bound>,
}

/// A bound backing.
pub struct Bound {
    backing: Box<dyn BlockBacking>,
}

impl std::fmt::Debug for Bound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Bound")
            .field("size", &self.backing.size())
            .finish()
    }
}

impl BackendSlot {
    /// A fenced slot.
    pub fn fenced() -> Self {
        BackendSlot::default()
    }

    /// A slot bound to `backing`.
    pub fn bound(backing: Box<dyn BlockBacking>) -> Self {
        let slot = BackendSlot::default();
        slot.bind(backing);
        slot
    }

    /// Binds the device to `backing`.
    pub fn bind(&self, backing: Box<dyn BlockBacking>) {
        self.bound.store(Some(Arc::new(Bound { backing })));
    }

    /// Fences the device: every later request answers an error.
    pub fn fence(&self) {
        self.bound.store(None);
    }

    /// Whether the device is fenced.
    pub fn is_fenced(&self) -> bool {
        self.bound.load().is_none()
    }

    /// The backing now, held for one request.
    pub fn current(&self) -> Option<Arc<Bound>> {
        self.bound.load_full()
    }
}

impl Bound {
    /// The backing.
    pub fn backing(&self) -> &dyn BlockBacking {
        &*self.backing
    }
}

/// An operation of a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IoOp {
    Read,
    Write,
    Flush,
    Discard,
    WriteZeroes,
}

/// A tag's request, checked against its device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IoRequest {
    pub tag: u16,
    pub op: IoOp,
    /// The first byte.
    pub offset: u64,
    /// The bytes.
    pub length: u32,
    /// Whether the write must be durable before its answer.
    pub fua: bool,
}

/// Maps tag `tag`'s descriptor to a request on a device of `size` bytes whose largest transfer
/// is `max_io_bytes`, or the errno it is answered with: an unknown operation is not supported,
/// a request past the device or above the largest transfer is invalid.
pub fn map_request(
    tag: u16,
    desc: &UblkIoDescriptor,
    size: u64,
    max_io_bytes: u32,
) -> Result<IoRequest, i32> {
    let op = match desc.op() {
        UBLK_IO_OP_READ => IoOp::Read,
        UBLK_IO_OP_WRITE => IoOp::Write,
        UBLK_IO_OP_FLUSH => IoOp::Flush,
        UBLK_IO_OP_DISCARD => IoOp::Discard,
        UBLK_IO_OP_WRITE_ZEROES => IoOp::WriteZeroes,
        _ => return Err(errno::EOPNOTSUPP),
    };
    if op == IoOp::Flush {
        // A flush names no range: the block layer leaves its sector unset (all ones).
        return Ok(IoRequest {
            tag,
            op,
            offset: 0,
            length: 0,
            fua: desc.has_flag(UBLK_IO_F_FUA),
        });
    }
    let offset = desc.start_sector.checked_mul(SECTOR).ok_or(errno::EINVAL)?;
    let length = u64::from(desc.nr_sectors) * SECTOR;
    let end = offset.checked_add(length).ok_or(errno::EINVAL)?;
    if end > size || length > u64::from(max_io_bytes) {
        return Err(errno::EINVAL);
    }
    Ok(IoRequest {
        tag,
        op,
        offset,
        length: u32::try_from(length).map_err(|_| errno::EINVAL)?,
        fua: desc.has_flag(UBLK_IO_F_FUA),
    })
}

/// How a request was answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Done: `bytes` moved (for a read, the first `bytes` of the buffer are its data).
    Done { bytes: u32 },
    /// Failed with `errno`.
    Failed { errno: i32 },
    /// The backing panicked: answered `EIO`, and the device's failure is raised.
    Panicked,
}

impl Answer {
    /// The result a commit carries: the bytes done, or a negative errno.
    pub fn result(&self) -> i32 {
        match *self {
            Answer::Done { bytes } => i32::try_from(bytes).unwrap_or(i32::MAX),
            Answer::Failed { errno } => -errno,
            Answer::Panicked => -errno::EIO,
        }
    }
}

/// Serves `request` from `backend`: a read fills `buf` (grown to the request), a write takes
/// its data from `buf`. A fenced backend answers `EIO`.
pub fn serve(backend: &BackendSlot, request: &IoRequest, buf: &mut Vec<u8>) -> Answer {
    let Some(bound) = backend.current() else {
        return Answer::Failed { errno: errno::EIO };
    };
    let backing = &*bound.backing;
    let length = request.length as usize;
    let outcome = catch_unwind(AssertUnwindSafe(|| match request.op {
        IoOp::Read => {
            if buf.len() < length {
                buf.resize(length, 0);
            }
            let out = buf.get_mut(..length).unwrap_or_default();
            backing.read_at(request.offset, out).map_err(|_| errno::EIO)
        }
        IoOp::Write => {
            let data = buf.get(..length).ok_or(errno::EIO)?;
            backing
                .write_at(request.offset, data)
                .map_err(|_| errno::EIO)?;
            if request.fua {
                backing.flush().map_err(|_| errno::EIO)?;
            }
            Ok(())
        }
        IoOp::Flush => backing.flush().map_err(|_| errno::EIO),
        IoOp::Discard | IoOp::WriteZeroes => backing
            .discard(
                request.offset,
                u64::from(request.length),
                request.op == IoOp::WriteZeroes,
            )
            .map_err(|_| errno::EOPNOTSUPP),
    }));
    match outcome {
        Ok(Ok(())) => Answer::Done {
            bytes: if request.op == IoOp::Flush {
                0
            } else {
                request.length
            },
        },
        Ok(Err(errno)) => Answer::Failed { errno },
        Err(_) => Answer::Panicked,
    }
}

#[cfg(test)]
#[path = "request.test.rs"]
mod tests;
