//! Frames with descriptors on a node channel's Unix socket. A sender attaches exactly one
//! descriptor to the first byte of exactly the frames of a descriptor-carrying kind; a receive can
//! also take bytes of earlier frames, so the reader pairs by order: the n-th descriptor received
//! belongs to the n-th frame of a descriptor-carrying kind. A reader takes at most 4 descriptors
//! in one receive and holds at most 16 unclaimed; more means the peer broke the rule.

use std::collections::VecDeque;
use std::io::{IoSlice, IoSliceMut, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::os::unix::net::UnixStream;

use agentrun_node_channel::{FRAME_HEADER_BYTES, encode_frame, frame_length};
use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
    SendAncillaryMessage, SendFlags, recvmsg, sendmsg,
};
use snafu::{ResultExt, ensure};

use crate::error::{ChannelSnafu, FrameSnafu, Result, SystemSnafu};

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

/// Writes one frame of `message`, with `descriptor` attached to its first byte where given.
pub fn send_frame(
    stream: &mut UnixStream,
    message: &impl prost::Message,
    descriptor: Option<BorrowedFd<'_>>,
) -> Result<()> {
    let frame = encode_frame(message).context(FrameSnafu)?;
    let rest = match descriptor {
        Some(fd) => {
            let fds = [fd];
            let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
            let mut control = SendAncillaryBuffer::new(&mut space);
            ensure!(
                control.push(SendAncillaryMessage::ScmRights(&fds)),
                ChannelSnafu {
                    reason: "a descriptor does not fit its control message"
                }
            );
            let sent = sendmsg(
                stream.as_fd(),
                &[IoSlice::new(&frame[..1])],
                &mut control,
                SendFlags::empty(),
            )
            .map_err(std::io::Error::from)
            .context(SystemSnafu {
                what: "sending a descriptor on the network channel",
            })?;
            ensure!(
                sent == 1,
                ChannelSnafu {
                    reason: "the descriptor's byte was not sent"
                }
            );
            &frame[1..]
        }
        None => &frame[..],
    };
    stream.write_all(rest).context(SystemSnafu {
        what: "writing to the network channel",
    })?;
    Ok(())
}

/// The reading end of a node channel's stream: frames and the descriptors that came with them.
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

    /// Reads once from `stream`; answers the bytes read (0 at the end of the stream).
    pub fn fill(&mut self, stream: &UnixStream) -> Result<usize> {
        let mut bytes = vec![0u8; RECEIVE_BYTES];
        let mut space =
            [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MAX_DESCRIPTORS_PER_RECEIVE))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let received = recvmsg(
            stream.as_fd(),
            &mut [IoSliceMut::new(&mut bytes)],
            &mut control,
            RECEIVE_FLAGS,
        )
        .map_err(std::io::Error::from)
        .context(SystemSnafu {
            what: "reading the network channel",
        })?;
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
            count <= MAX_DESCRIPTORS_PER_RECEIVE
                && self.descriptors.len() <= MAX_UNCLAIMED_DESCRIPTORS,
            ChannelSnafu {
                reason: "the peer sent more descriptors than its frames carry"
            }
        );
        if received.flags.contains(rustix::net::ReturnFlags::CTRUNC) {
            return ChannelSnafu {
                reason: "the peer sent more descriptors in one receive than a reader takes",
            }
            .fail();
        }
        if received.bytes == 0 {
            self.closed = true;
        }
        self.buffer.extend_from_slice(&bytes[..received.bytes]);
        Ok(received.bytes)
    }

    /// Adds bytes and descriptors received elsewhere.
    pub fn push(
        &mut self,
        bytes: &[u8],
        descriptors: impl IntoIterator<Item = OwnedFd>,
    ) -> Result<()> {
        self.buffer.extend_from_slice(bytes);
        self.descriptors.extend(descriptors);
        ensure!(
            self.descriptors.len() <= MAX_UNCLAIMED_DESCRIPTORS,
            ChannelSnafu {
                reason: "the peer sent more descriptors than its frames carry"
            }
        );
        Ok(())
    }

    /// The next whole frame's message bytes, if the buffer holds one. A length past the bound
    /// is refused before anything is allocated for it.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>> {
        if self.buffer.len() < FRAME_HEADER_BYTES {
            return Ok(None);
        }
        let mut header = [0u8; FRAME_HEADER_BYTES];
        header.copy_from_slice(&self.buffer[..FRAME_HEADER_BYTES]);
        let length = frame_length(header).context(FrameSnafu)?;
        if self.buffer.len() < FRAME_HEADER_BYTES + length {
            return Ok(None);
        }
        let message = self.buffer[FRAME_HEADER_BYTES..FRAME_HEADER_BYTES + length].to_vec();
        self.buffer.drain(..FRAME_HEADER_BYTES + length);
        Ok(Some(message))
    }

    /// Reads from `stream` until a whole frame is buffered; `None` at the end of the stream.
    pub fn read_frame(&mut self, stream: &UnixStream) -> Result<Option<Vec<u8>>> {
        loop {
            if let Some(frame) = self.next_frame()? {
                return Ok(Some(frame));
            }
            if self.closed || self.fill(stream)? == 0 {
                ensure!(
                    self.buffer.is_empty(),
                    ChannelSnafu {
                        reason: "the stream ended inside a frame"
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
}

/// The uid of the peer of a Unix stream (`SO_PEERCRED`).
#[cfg(target_os = "linux")]
pub fn peer_uid(stream: &UnixStream) -> Result<u32> {
    let credentials = rustix::net::sockopt::socket_peercred(stream.as_fd())
        .map_err(std::io::Error::from)
        .context(SystemSnafu {
            what: "reading the network channel's peer",
        })?;
    Ok(credentials.uid.as_raw())
}

/// The uid of the peer of a Unix stream: this system has no `SO_PEERCRED`.
#[cfg(not(target_os = "linux"))]
pub fn peer_uid(_stream: &UnixStream) -> Result<u32> {
    crate::error::UnsupportedSnafu {
        what: "SO_PEERCRED",
    }
    .fail()
}

/// Checks a peer's uid against the one account a channel accepts, before anything is decoded.
pub fn check_peer(uid: u32, allowed: u32) -> Result<()> {
    ensure!(uid == allowed, crate::error::PeerRefusedSnafu { uid });
    Ok(())
}

#[cfg(test)]
#[path = "frames.test.rs"]
mod tests;
