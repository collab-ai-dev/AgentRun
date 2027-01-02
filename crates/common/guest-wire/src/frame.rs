//! Framing: a 4-byte big-endian length, then a payload of 1 byte to 1 MiB. A zero or larger
//! length is refused before anything is allocated.

use std::io::Read;

use bytes::{Buf, Bytes, BytesMut};
use snafu::{ResultExt, ensure};

use crate::error::{Error, FrameLengthSnafu, ReadFrameSnafu};

/// The length prefix of a frame.
pub const FRAME_HEADER_BYTES: usize = 4;

/// The largest payload a frame carries.
pub const MAX_PAYLOAD_BYTES: u32 = 1 << 20;

/// The most bytes that an agent streams before one answer: a caller holds them all until it comes.
pub const MAX_STREAMED_ANSWER_BYTES: usize = 16 << 20;

/// The payload length a frame header announces: 1 byte to [`MAX_PAYLOAD_BYTES`].
pub fn payload_length(header: [u8; FRAME_HEADER_BYTES]) -> Result<usize, Error> {
    let length = u32::from_be_bytes(header);
    ensure!(
        (1..=MAX_PAYLOAD_BYTES).contains(&length),
        FrameLengthSnafu {
            length: u64::from(length),
            max: MAX_PAYLOAD_BYTES,
        }
    );
    Ok(length as usize)
}

/// The header of a frame whose payload is `length` bytes.
pub fn frame_header(length: usize) -> Result<[u8; FRAME_HEADER_BYTES], Error> {
    let bounded = u32::try_from(length)
        .ok()
        .filter(|n| (1..=MAX_PAYLOAD_BYTES).contains(n));
    match bounded {
        Some(n) => Ok(n.to_be_bytes()),
        None => FrameLengthSnafu {
            length: length as u64,
            max: MAX_PAYLOAD_BYTES,
        }
        .fail(),
    }
}

/// Splits the first whole frame off `bytes`: its payload and the bytes it took, or `None` while
/// the frame is incomplete. A bad length is refused as soon as its header is in.
pub fn split_frame(bytes: &[u8]) -> Result<Option<(&[u8], usize)>, Error> {
    let Some(header) = bytes.first_chunk::<FRAME_HEADER_BYTES>() else {
        return Ok(None);
    };
    let length = payload_length(*header)?;
    let end = FRAME_HEADER_BYTES + length;
    Ok(bytes
        .get(FRAME_HEADER_BYTES..end)
        .map(|payload| (payload, end)))
}

/// Reads one frame from `reader` into `payload`, which it replaces; the length is checked
/// before the payload's room is taken.
pub fn read_frame(reader: &mut impl Read, payload: &mut Vec<u8>) -> Result<(), Error> {
    let mut header = [0u8; FRAME_HEADER_BYTES];
    reader.read_exact(&mut header).context(ReadFrameSnafu)?;
    let length = payload_length(header)?;
    payload.clear();
    payload.resize(length, 0);
    reader.read_exact(payload).context(ReadFrameSnafu)
}

/// The bytes of a stream of frames as they arrive. One read brings many small frames, and a large
/// one is gathered in place; a payload is a slice of the buffer that it was read into.
#[derive(Debug)]
pub struct FrameBuffer {
    bytes: BytesMut,
    block: usize,
}

impl FrameBuffer {
    /// A buffer that takes `block` bytes at once of frames that are smaller.
    pub fn new(block: usize) -> FrameBuffer {
        FrameBuffer {
            bytes: BytesMut::new(),
            block: block.max(FRAME_HEADER_BYTES),
        }
    }

    /// The payload of the next whole frame, or `None` until more bytes are read into
    /// [`space`](FrameBuffer::space). A bad length is refused as soon as its header is in.
    pub fn next_frame(&mut self) -> Result<Option<Bytes>, Error> {
        let Some((payload, taken)) = split_frame(&self.bytes)? else {
            return Ok(None);
        };
        let length = payload.len();
        self.bytes.advance(taken - length);
        Ok(Some(self.bytes.split_to(length).freeze()))
    }

    /// Where the next read goes, with room for the rest of the frame that began.
    pub fn space(&mut self) -> &mut BytesMut {
        let held = self.bytes.len();
        let begun = (self.bytes.first_chunk::<FRAME_HEADER_BYTES>())
            .and_then(|header| payload_length(*header).ok())
            .map_or(0, |length| FRAME_HEADER_BYTES + length);
        let rest = begun.saturating_sub(held);
        let room = self.bytes.capacity() - held;
        if room < rest || room < FRAME_HEADER_BYTES {
            self.bytes.reserve(rest.max(self.block));
        }
        &mut self.bytes
    }

    /// Whether no byte of a further frame is here: a stream that ends now ends between frames.
    pub fn is_empty(&self) -> bool {
        self.bytes.is_empty()
    }
}

#[cfg(test)]
#[path = "frame.test.rs"]
mod tests;
