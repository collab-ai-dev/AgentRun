//! A frame: `u32` length of the rest (at most [`FRAME_BOUND`]), `u32` request ID, `u8` kind,
//! payload. A reply carries its request's ID; an event carries 0.

use snafu::ensure;

use crate::error::{Error, FrameTooLargeSnafu, TruncatedSnafu};
use crate::wire::Encoder;

/// The control version both ends speak; the first request must be `Hello` with it.
pub const VERSION: u32 = 8;
/// The largest length field a frame may hold: 8 MiB.
pub const FRAME_BOUND: u32 = 8_388_608;
/// The bytes of a frame before its payload: length, ID and kind.
pub const HEADER: usize = 9;
/// The smallest length field that leaves room for a kind.
pub const MIN_LENGTH: u32 = 5;
/// The length field of a frame that holds an ID and no kind.
pub const KINDLESS_LENGTH: u32 = 4;

/// One frame, borrowed from the bytes it was read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Frame<'a> {
    pub id: u32,
    pub kind: u8,
    pub payload: &'a [u8],
}

/// Encodes a frame whose payload `payload` writes.
pub fn encode_frame(id: u32, kind: u8, payload: impl FnOnce(&mut Encoder)) -> Vec<u8> {
    let mut out = Vec::with_capacity(64);
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&id.to_le_bytes());
    out.push(kind);
    let mut e = Encoder::new(out);
    payload(&mut e);
    let mut out = e.into_inner();
    let length = u32::try_from(out.len() - 4).unwrap_or(u32::MAX);
    out[..4].copy_from_slice(&length.to_le_bytes());
    out
}

/// The length field of an encoded frame.
pub fn frame_length(frame: &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(*frame.first_chunk::<4>()?))
}

/// Splits the first frame off `buf`: `None` while the buffer is short (the caller reads more),
/// else the frame and the bytes it took. A length field above the bound is refused as soon as it
/// is read; one below 5 leaves no kind, and the frame is truncated.
pub fn split(buf: &[u8]) -> Result<Option<(Frame<'_>, usize)>, Error> {
    let Some(length) = frame_length(buf) else {
        return Ok(None);
    };
    ensure!(
        length <= FRAME_BOUND,
        FrameTooLargeSnafu {
            length,
            bound: FRAME_BOUND
        }
    );
    ensure!(length >= MIN_LENGTH, TruncatedSnafu);
    let total = 4 + length as usize;
    let Some(frame) = buf.get(..total) else {
        return Ok(None);
    };
    Ok(Some((whole(frame), total)))
}

/// The fields of a frame whose length field `split` checked.
fn whole(frame: &[u8]) -> Frame<'_> {
    Frame {
        id: u32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]]),
        kind: frame[8],
        payload: &frame[HEADER..],
    }
}

/// Bytes read from a connection, split into frames as they complete.
#[derive(Debug, Default)]
pub struct FrameBuffer {
    buf: Vec<u8>,
    start: usize,
    skip: usize,
}

impl FrameBuffer {
    pub fn new() -> FrameBuffer {
        FrameBuffer::default()
    }

    /// Adds bytes read from the connection; bytes of an oversized frame being skipped are
    /// dropped.
    pub fn extend(&mut self, mut bytes: &[u8]) {
        if self.skip > 0 {
            let n = self.skip.min(bytes.len());
            self.skip -= n;
            bytes = &bytes[n..];
        }
        if self.start > 0 {
            self.buf.drain(..self.start);
            self.start = 0;
        }
        self.buf.extend_from_slice(bytes);
    }

    /// The next whole frame, or `None` until more bytes come.
    pub fn next_frame(&mut self) -> Result<Option<Frame<'_>>, Error> {
        let from = self.start;
        let total = match split(&self.buf[from..])? {
            Some((_, total)) => total,
            None => return Ok(None),
        };
        self.start = from + total;
        Ok(Some(whole(&self.buf[from..from + total])))
    }

    /// After [`Error::FrameTooLarge`]: drops that frame, its header now and the rest of its bytes
    /// as they come, so a client can read past it.
    pub fn skip_oversized(&mut self) {
        let Some(length) = frame_length(&self.buf[self.start..]) else {
            return;
        };
        self.start += 4;
        let length = length as usize;
        let here = (self.buf.len() - self.start).min(length);
        self.start += here;
        self.skip = length - here;
    }

    /// The length field of the next frame, once its four bytes came.
    pub fn front_length(&self) -> Option<u32> {
        frame_length(&self.buf[self.start..])
    }

    /// Drops the next frame where its length field is [`KINDLESS_LENGTH`] and it came whole:
    /// answers its ID. `None` while it is short, or where the next frame has another length.
    pub fn take_kindless(&mut self) -> Option<u32> {
        if self.front_length() != Some(KINDLESS_LENGTH) {
            return None;
        }
        let total = 4 + KINDLESS_LENGTH as usize;
        let frame = self.buf.get(self.start..self.start + total)?;
        let id = u32::from_le_bytes([frame[4], frame[5], frame[6], frame[7]]);
        self.start += total;
        Some(id)
    }

    /// Bytes held that no whole frame took yet.
    pub fn pending(&self) -> usize {
        self.buf.len() - self.start
    }

    /// Whether an oversized frame's bytes are still being dropped.
    pub fn skipping(&self) -> bool {
        self.skip > 0
    }
}

#[cfg(test)]
#[path = "frame.test.rs"]
mod tests;
