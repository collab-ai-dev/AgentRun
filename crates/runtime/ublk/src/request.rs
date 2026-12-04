//! A device's requests: each tag's descriptor mapped to an operation on the device's bytes, and
//! the backing that answers it. Which bytes a backing holds is its owner's business; a device
//! only carries requests to it.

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

use crate::error::UnsupportedSnafu;
use crate::shape::SECTOR;

/// Linux error numbers a request is answered with (the kernel reads them, whatever the
/// platform this code is tested on).
pub mod errno {
    pub const EIO: i32 = 5;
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
