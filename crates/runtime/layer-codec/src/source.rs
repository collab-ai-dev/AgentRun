//! The byte source a reader reads through; its callers implement it.

use std::any::Any;

use agentrun_error::{BoxError, ErrorExt, InternalCode, StatusCode, stack_trace_debug};
use snafu::{Location, ResultExt, Snafu};

use crate::error::{Result, SourceSnafu};

/// Bytes a reader reads at offsets: a local file, a sparse cache, an origin, a peer. The reader
/// chooses no transport, cache or source; each read is one call, statically dispatched, and
/// allocates nothing.
pub trait ByteSource {
    /// The error of a read.
    type Error: ErrorExt + Send + Sync + 'static;

    /// The number of bytes the source holds.
    fn len(&self) -> u64;

    /// Whether the source holds no byte.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Fills `buf` with the bytes at `offset`; a read past the end is an error.
    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), Self::Error>;

    /// Whether a read of `length` bytes at `offset` would wait on nothing: the source holds
    /// every byte of it now. Reads no byte and counts nothing. A read past the end is held: it
    /// fails at once.
    fn holds(&self, offset: u64, length: u64) -> bool {
        let _ = (offset, length);
        false
    }

    /// [`ByteSource::holds`] from a thread that may not wait: answered from what the source
    /// knows without opening a file or making a read that may wait, and `false` where it cannot
    /// tell. A read past the end is held. The default cannot tell.
    fn holds_now(&self, offset: u64, length: u64) -> bool {
        let _ = (offset, length);
        false
    }

    /// Fills `buf` only from bytes the source holds, waiting on nothing; answers whether it
    /// did. On `false` the bytes of `buf` are unspecified and the read is to be made again by
    /// [`ByteSource::read_exact_at`]. A source whose `holds` can change between the check and
    /// the read overrides this, so that a byte let go in between declines rather than waits.
    fn read_held(&self, offset: u64, buf: &mut [u8]) -> Result<bool, Self::Error> {
        if !self.holds(offset, buf.len() as u64) {
            return Ok(false);
        }
        self.read_exact_at(offset, buf)?;
        Ok(true)
    }

    /// Lets go of `length` bytes at `offset` the source keeps, whose bytes failed their
    /// format's own check, so that the next read fetches them again.
    fn withdraw(&self, offset: u64, length: u64) -> Result<(), Self::Error> {
        let _ = (offset, length);
        Ok(())
    }

    /// Reads `buf` at `offset` again, whose bytes failed the format's `check`: the source lets go of
    /// what it keeps of them, and answers whether it then had bytes that pass. One that has several
    /// places to read them from asks each alone until its bytes pass; the default reads once. On
    /// `false` the bytes of `buf` are the last ones that failed, or unspecified.
    fn read_again(
        &self,
        offset: u64,
        buf: &mut [u8],
        check: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<bool, Self::Error> {
        self.withdraw(offset, buf.len() as u64)?;
        self.read_exact_at(offset, buf)?;
        Ok(check(buf))
    }

    /// Told by the opener of a layer that is the whole of the source: its format checks every
    /// byte a reader uses (its records, its jump table and each of its blocks carry a checksum),
    /// so a source that keeps bytes need not check them a second time.
    fn format_checked(&self) {}
}

/// A whole disk held in one piece on this node, which the layers of a chain lie on. Nothing
/// writes it while it is read.
pub trait HeldDisk: std::fmt::Debug + Send + Sync {
    /// The disk's size.
    fn size(&self) -> u64;

    /// Fills `buf` with the bytes at `offset`; a read past the end is an error.
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), BoxError>;

    /// Fills `buf` with the bytes at `offset` where that waits on nothing; answers whether it
    /// did. On `false` the bytes of `buf` are unspecified.
    fn read_now(&self, offset: u64, buf: &mut [u8]) -> Result<bool, BoxError>;
}

impl<T: ByteSource + ?Sized> ByteSource for &T {
    type Error = T::Error;

    fn len(&self) -> u64 {
        (**self).len()
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), Self::Error> {
        (**self).read_exact_at(offset, buf)
    }

    fn holds(&self, offset: u64, length: u64) -> bool {
        (**self).holds(offset, length)
    }

    fn holds_now(&self, offset: u64, length: u64) -> bool {
        (**self).holds_now(offset, length)
    }

    fn read_held(&self, offset: u64, buf: &mut [u8]) -> Result<bool, Self::Error> {
        (**self).read_held(offset, buf)
    }

    fn withdraw(&self, offset: u64, length: u64) -> Result<(), Self::Error> {
        (**self).withdraw(offset, length)
    }

    fn read_again(
        &self,
        offset: u64,
        buf: &mut [u8],
        check: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<bool, Self::Error> {
        (**self).read_again(offset, buf, check)
    }

    fn format_checked(&self) {
        (**self).format_checked();
    }
}

impl ByteSource for [u8] {
    type Error = SliceError;

    fn len(&self) -> u64 {
        <[u8]>::len(self) as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SliceError> {
        let start = usize::try_from(offset).ok();
        let range = start.and_then(|s| Some(s..s.checked_add(buf.len())?));
        match range.and_then(|r| self.get(r)) {
            Some(bytes) => {
                buf.copy_from_slice(bytes);
                Ok(())
            }
            None => OutOfRangeSnafu {
                offset,
                length: buf.len() as u64,
                size: self.len() as u64,
            }
            .fail(),
        }
    }

    fn holds(&self, _offset: u64, _length: u64) -> bool {
        true
    }

    fn holds_now(&self, _offset: u64, _length: u64) -> bool {
        true
    }
}

impl ByteSource for Vec<u8> {
    type Error = SliceError;

    fn len(&self) -> u64 {
        self.as_slice().len() as u64
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), SliceError> {
        self.as_slice().read_exact_at(offset, buf)
    }

    fn holds(&self, _offset: u64, _length: u64) -> bool {
        true
    }

    fn holds_now(&self, _offset: u64, _length: u64) -> bool {
        true
    }
}

/// The error of a read from bytes in memory.
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum SliceError {
    #[snafu(display("a read of {length} bytes at {offset} passes the end of {size} bytes"))]
    OutOfRange {
        offset: u64,
        length: u64,
        size: u64,
        #[snafu(implicit)]
        location: Location,
    },
}

impl ErrorExt for SliceError {
    fn status_code(&self) -> StatusCode {
        // An object shorter than its readers expect is a damaged artifact.
        StatusCode::Internal(InternalCode::ArtifactUnavailable)
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A window of a source: the bytes from `base` for `len` bytes (a layer file inside its
/// object).
#[derive(Clone, Copy, Debug)]
pub struct Window<S> {
    source: S,
    base: u64,
    len: u64,
}

impl<S> Window<S> {
    /// The window of `source` at `base` for `len` bytes.
    pub fn new(source: S, base: u64, len: u64) -> Self {
        Window { source, base, len }
    }

    /// The source.
    pub fn source(&self) -> &S {
        &self.source
    }

    /// The window's first byte in its source.
    pub fn base(&self) -> u64 {
        self.base
    }
}

impl<S> Window<S> {
    /// Where `length` bytes at `offset` of the window lie in its source; `None` past the
    /// window.
    fn place(&self, offset: u64, length: u64) -> Option<u64> {
        let end = offset.checked_add(length);
        self.base
            .checked_add(offset)
            .filter(|_| end.is_some_and(|e| e <= self.len))
    }

    fn range_error<E: ErrorExt + Send + Sync + 'static>(
        &self,
        offset: u64,
        length: u64,
    ) -> WindowError<E> {
        WindowRangeSnafu {
            offset,
            length,
            size: self.len,
        }
        .build()
    }
}

impl<S: ByteSource> ByteSource for Window<S> {
    type Error = WindowError<S::Error>;

    fn len(&self) -> u64 {
        self.len
    }

    fn read_exact_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), Self::Error> {
        let Some(at) = self.place(offset, buf.len() as u64) else {
            return Err(self.range_error(offset, buf.len() as u64));
        };
        self.source
            .read_exact_at(at, buf)
            .context(WindowSourceSnafu)
    }

    fn holds(&self, offset: u64, length: u64) -> bool {
        match self.place(offset, length) {
            Some(at) => self.source.holds(at, length),
            // Past the window: the read fails at once.
            None => true,
        }
    }

    fn holds_now(&self, offset: u64, length: u64) -> bool {
        match self.place(offset, length) {
            Some(at) => self.source.holds_now(at, length),
            // Past the window: the read fails at once.
            None => true,
        }
    }

    fn read_held(&self, offset: u64, buf: &mut [u8]) -> Result<bool, Self::Error> {
        let Some(at) = self.place(offset, buf.len() as u64) else {
            return Err(self.range_error(offset, buf.len() as u64));
        };
        self.source.read_held(at, buf).context(WindowSourceSnafu)
    }

    fn withdraw(&self, offset: u64, length: u64) -> Result<(), Self::Error> {
        let Some(at) = self.place(offset, length) else {
            return Err(self.range_error(offset, length));
        };
        self.source.withdraw(at, length).context(WindowSourceSnafu)
    }

    fn read_again(
        &self,
        offset: u64,
        buf: &mut [u8],
        check: &mut dyn FnMut(&[u8]) -> bool,
    ) -> Result<bool, Self::Error> {
        let Some(at) = self.place(offset, buf.len() as u64) else {
            return Err(self.range_error(offset, buf.len() as u64));
        };
        (self.source)
            .read_again(at, buf, check)
            .context(WindowSourceSnafu)
    }
}

/// The error of a read through a [`Window`].
#[stack_trace_debug]
#[derive(Snafu)]
#[snafu(visibility(pub(crate)))]
pub enum WindowError<E: ErrorExt + Send + Sync + 'static> {
    #[snafu(display("a read of {length} bytes at {offset} passes the window's {size} bytes"))]
    WindowRange {
        offset: u64,
        length: u64,
        size: u64,
        #[snafu(implicit)]
        location: Location,
    },

    #[snafu(display("the window's source failed"))]
    WindowSource {
        source: E,
        #[snafu(implicit)]
        location: Location,
    },
}

impl<E: ErrorExt + Send + Sync + 'static> ErrorExt for WindowError<E> {
    fn status_code(&self) -> StatusCode {
        match self {
            WindowError::WindowRange { .. } => {
                StatusCode::Internal(InternalCode::ArtifactUnavailable)
            }
            WindowError::WindowSource { source, .. } => source.status_code(),
        }
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// Reads `buf` at `offset` of `source`, boxing its error at this crate's boundary.
pub(crate) fn read_at<S: ByteSource + ?Sized>(
    source: &S,
    offset: u64,
    buf: &mut [u8],
) -> Result<()> {
    source
        .read_exact_at(offset, buf)
        .map_err(BoxError::new)
        .context(SourceSnafu)
}

/// Reads `buf` at `offset` of `source` only from bytes it holds; answers whether it did.
pub(crate) fn read_held_at<S: ByteSource + ?Sized>(
    source: &S,
    offset: u64,
    buf: &mut [u8],
) -> Result<bool> {
    source
        .read_held(offset, buf)
        .map_err(BoxError::new)
        .context(SourceSnafu)
}

/// `attempt`, and where the format refuses what it read, once more after `withdraw`.
pub(crate) fn again<T>(
    mut attempt: impl FnMut() -> Result<T>,
    withdraw: impl FnOnce() -> Result<()>,
) -> Result<T> {
    match attempt() {
        Err(error) if error.refusal().is_some() => {
            withdraw()?;
            attempt()
        }
        other => other,
    }
}

/// Withdraws `length` bytes at `offset` of `source`.
pub(crate) fn withdraw_at<S: ByteSource + ?Sized>(
    source: &S,
    offset: u64,
    length: u64,
) -> Result<()> {
    source
        .withdraw(offset, length)
        .map_err(BoxError::new)
        .context(SourceSnafu)
}

/// Reads `buf` at `offset` of `source` again until its bytes pass `check`; answers whether any did.
pub(crate) fn read_again_at<S: ByteSource + ?Sized>(
    source: &S,
    offset: u64,
    buf: &mut [u8],
    check: &mut dyn FnMut(&[u8]) -> bool,
) -> Result<bool> {
    source
        .read_again(offset, buf, check)
        .map_err(BoxError::new)
        .context(SourceSnafu)
}
