//! A node channel's frame: a 4-byte big-endian length, then one protobuf message of at most
//! 64 MiB. A reader refuses a larger length before it allocates.

use prost::Message;
use snafu::ensure;

use crate::error::{Error, FrameLengthSnafu};

/// The length prefix of a frame.
pub const FRAME_HEADER_BYTES: usize = 4;

/// The largest message a frame carries.
pub const MAX_FRAME_BYTES: u32 = 64 << 20;

/// The length of the message a frame header announces, refused above [`MAX_FRAME_BYTES`].
pub fn frame_length(header: [u8; FRAME_HEADER_BYTES]) -> Result<usize, Error> {
    let length = u32::from_be_bytes(header);
    ensure!(
        length <= MAX_FRAME_BYTES,
        FrameLengthSnafu {
            length: u64::from(length),
            max: MAX_FRAME_BYTES,
        }
    );
    Ok(length as usize)
}

/// One frame of `message`: its length, then its encoding.
pub fn encode_frame(message: &impl Message) -> Result<Vec<u8>, Error> {
    let length = message.encoded_len();
    let header = u32::try_from(length)
        .ok()
        .filter(|n| *n <= MAX_FRAME_BYTES)
        .ok_or_else(|| {
            FrameLengthSnafu {
                length: length as u64,
                max: MAX_FRAME_BYTES,
            }
            .build()
        })?;
    let mut frame = Vec::with_capacity(FRAME_HEADER_BYTES + length);
    frame.extend_from_slice(&header.to_be_bytes());
    message.encode_raw(&mut frame);
    Ok(frame)
}

#[cfg(test)]
#[path = "frame.test.rs"]
mod tests;
