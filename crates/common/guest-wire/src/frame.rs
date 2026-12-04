//! Framing: a 4-byte big-endian length, then a payload of 1 byte to 1 MiB. A zero or larger
//! length is refused before anything is allocated.

use std::io::Read;

use snafu::{ResultExt, ensure};

use crate::error::{Error, FrameLengthSnafu, ReadFrameSnafu};

/// The length prefix of a frame.
pub const FRAME_HEADER_BYTES: usize = 4;

/// The largest payload a frame carries.
pub const MAX_PAYLOAD_BYTES: u32 = 1 << 20;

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

#[cfg(test)]
#[path = "frame.test.rs"]
mod tests;
