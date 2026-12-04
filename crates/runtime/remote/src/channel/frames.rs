//! Frames with descriptors on the remote channel's Unix socket, on the async runtime.
//!
//! A frame is a 4-byte big-endian length and one message of at most 64 MiB. A sender attaches
//! exactly one descriptor to the first byte of exactly the frames of a descriptor-carrying kind;
//! a receive can also take bytes of earlier frames, so the reader pairs by order: the n-th
//! descriptor received belongs to the n-th frame of a descriptor-carrying kind. A reader takes at
//! most 4 descriptors in one receive and holds at most 16 unclaimed; more means the peer broke
//! the rule, and the connection ends.

use std::collections::VecDeque;
use std::io::{self, IoSlice, IoSliceMut};
use std::mem::MaybeUninit;
use std::os::fd::{BorrowedFd, OwnedFd};

use agentrun_node_channel::{FRAME_HEADER_BYTES, encode_frame, frame_length};
use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags, SendAncillaryBuffer,
    SendAncillaryMessage, SendFlags, recvmsg, sendmsg,
};
use snafu::{ResultExt, ensure};
use tokio::io::Interest;
use tokio::net::UnixStream;

use crate::error::{FrameSnafu, ProtocolSnafu, Result, SocketSnafu};

/// The most descriptors one receive takes.
pub const MAX_DESCRIPTORS_PER_RECEIVE: usize = 4;

/// The most descriptors a reader holds unclaimed.
pub const MAX_UNCLAIMED_DESCRIPTORS: usize = 16;

/// The bytes one receive reads at most.
const RECEIVE_BYTES: usize = 64 * 1024;

/// Received descriptors are close-on-exec where the system can make them so at receive.
#[cfg(target_os = "linux")]
const RECEIVE_FLAGS: RecvFlags = RecvFlags::CMSG_CLOEXEC;
#[cfg(not(target_os = "linux"))]
const RECEIVE_FLAGS: RecvFlags = RecvFlags::empty();

/// The reading end of a channel connection: the bytes and descriptors received, not yet taken.
#[derive(Debug, Default)]
pub struct FrameReader {
    buffer: Vec<u8>,
    descriptors: VecDeque<OwnedFd>,
    closed: bool,
}

impl FrameReader {
    /// An empty reader.
    pub fn new() -> Self {
        FrameReader::default()
    }

    /// Receives once from `stream`, waiting until it is readable; answers the bytes received
    /// (0 at the end of the stream).
    pub async fn fill(&mut self, stream: &UnixStream) -> Result<usize> {
        let mut bytes = vec![0u8; RECEIVE_BYTES];
        loop {
            stream.readable().await.context(SocketSnafu {
                what: "wait to read",
            })?;
            let mut space = [MaybeUninit::uninit();
                rustix::cmsg_space!(ScmRights(MAX_DESCRIPTORS_PER_RECEIVE))];
            let mut control = RecvAncillaryBuffer::new(&mut space);
            let received = stream.try_io(Interest::READABLE, || {
                recvmsg(
                    stream,
                    &mut [IoSliceMut::new(&mut bytes)],
                    &mut control,
                    RECEIVE_FLAGS,
                )
                .map_err(io::Error::from)
            });
            let received = match received {
                Ok(received) => received,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => continue,
                Err(error) => return Err(error).context(SocketSnafu { what: "receive" }),
            };
            let mut count = 0;
            for message in control.drain() {
                if let RecvAncillaryMessage::ScmRights(fds) = message {
                    for fd in fds {
                        count += 1;
                        self.descriptors.push_back(fd);
                    }
                }
            }
            ensure!(
                !received.flags.contains(ReturnFlags::CTRUNC),
                ProtocolSnafu {
                    reason: "more descriptors in one receive than a reader takes",
                }
            );
            ensure!(
                count <= MAX_DESCRIPTORS_PER_RECEIVE
                    && self.descriptors.len() <= MAX_UNCLAIMED_DESCRIPTORS,
                ProtocolSnafu {
                    reason: "more descriptors than its frames carry",
                }
            );
            if received.bytes == 0 {
                self.closed = true;
            }
            self.buffer.extend_from_slice(&bytes[..received.bytes]);
            return Ok(received.bytes);
        }
    }

    /// The next whole frame's message, if the buffer holds one. A length past the bound is
    /// refused before anything is allocated for it.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>> {
        let Some(header) = self.buffer.get(..FRAME_HEADER_BYTES) else {
            return Ok(None);
        };
        let mut bytes = [0u8; FRAME_HEADER_BYTES];
        bytes.copy_from_slice(header);
        let length = frame_length(bytes).context(FrameSnafu)?;
        if self.buffer.len() < FRAME_HEADER_BYTES + length {
            return Ok(None);
        }
        let message = self.buffer[FRAME_HEADER_BYTES..FRAME_HEADER_BYTES + length].to_vec();
        self.buffer.drain(..FRAME_HEADER_BYTES + length);
        Ok(Some(message))
    }

    /// Reads until a whole frame is buffered; `None` at a clean end of the stream.
    pub async fn read_frame(&mut self, stream: &UnixStream) -> Result<Option<Vec<u8>>> {
        loop {
            if let Some(frame) = self.next_frame()? {
                return Ok(Some(frame));
            }
            if self.closed || self.fill(stream).await? == 0 {
                ensure!(
                    self.buffer.is_empty(),
                    ProtocolSnafu {
                        reason: "the stream ended inside a frame",
                    }
                );
                return Ok(None);
            }
        }
    }

    /// The descriptor of the next descriptor-carrying frame, in the order received.
    pub fn take_descriptor(&mut self) -> Option<OwnedFd> {
        self.descriptors.pop_front()
    }

    /// Descriptors received and not yet claimed.
    pub fn unclaimed(&self) -> usize {
        self.descriptors.len()
    }

    /// Whether the peer closed its end.
    pub fn closed(&self) -> bool {
        self.closed
    }
}

/// Writes one frame of `message`, with `descriptor` attached to its first byte where given.
pub async fn write_frame(
    stream: &UnixStream,
    message: &impl prost::Message,
    descriptor: Option<BorrowedFd<'_>>,
) -> Result<()> {
    let frame = encode_frame(message).context(FrameSnafu)?;
    let mut rest: &[u8] = &frame;
    if let Some(fd) = descriptor {
        loop {
            stream.writable().await.context(SocketSnafu {
                what: "wait to send",
            })?;
            let fds = [fd];
            let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
            let mut control = SendAncillaryBuffer::new(&mut space);
            ensure!(
                control.push(SendAncillaryMessage::ScmRights(&fds)),
                ProtocolSnafu {
                    reason: "a descriptor does not fit its control message",
                }
            );
            let sent = stream.try_io(Interest::WRITABLE, || {
                sendmsg(
                    stream,
                    &[IoSlice::new(&frame[..1])],
                    &mut control,
                    SendFlags::empty(),
                )
                .map_err(io::Error::from)
            });
            match sent {
                Ok(1) => break,
                Ok(_) => {
                    return ProtocolSnafu {
                        reason: "the descriptor's byte was not sent",
                    }
                    .fail();
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => continue,
                Err(error) => {
                    return Err(error).context(SocketSnafu {
                        what: "send a descriptor",
                    });
                }
            }
        }
        rest = &frame[1..];
    }
    write_all(stream, rest).await
}

/// Writes `bytes` whole.
pub async fn write_all(stream: &UnixStream, mut bytes: &[u8]) -> Result<()> {
    while !bytes.is_empty() {
        stream.writable().await.context(SocketSnafu {
            what: "wait to send",
        })?;
        match stream.try_write(bytes) {
            Ok(0) => {
                return Err(io::Error::from(io::ErrorKind::WriteZero))
                    .context(SocketSnafu { what: "send" });
            }
            Ok(n) => bytes = &bytes[n..],
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => continue,
            Err(error) => return Err(error).context(SocketSnafu { what: "send" }),
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "frames.test.rs"]
mod tests;
