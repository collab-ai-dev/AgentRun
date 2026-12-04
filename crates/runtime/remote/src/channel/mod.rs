//! The remote channel's server side: `<run_dir>/remote.sock`, one request frame and one answer
//! frame per connection, frames with descriptors, the peer check and the mixed-version rule.

pub mod frames;
pub mod protocol;
pub mod server;

use std::os::fd::{AsFd, OwnedFd};

use snafu::{ResultExt, ensure};
use tokio::net::UnixStream;

use agentrun_node_channel::remote::v1::{self as wire, answer};

use crate::error::{PeerRefusedSnafu, Result, SocketSnafu};
use frames::{FrameReader, write_frame};

/// Each end checks its peer's uid with `SO_PEERCRED`: the remote process accepts only the
/// control account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PeerCheck {
    allowed: Option<u32>,
}

impl PeerCheck {
    /// A check that accepts only `uid`.
    pub fn only(uid: u32) -> Self {
        PeerCheck { allowed: Some(uid) }
    }

    /// A check that accepts any peer (a development node, a test).
    pub fn any() -> Self {
        PeerCheck { allowed: None }
    }

    /// Checks `stream`'s peer before anything it sent is read.
    pub fn check(&self, stream: &UnixStream) -> Result<()> {
        let Some(expected) = self.allowed else {
            return Ok(());
        };
        let uid = stream
            .peer_cred()
            .context(SocketSnafu {
                what: "read the peer's credentials",
            })?
            .uid();
        ensure!(uid == expected, PeerRefusedSnafu { uid, expected });
        Ok(())
    }
}

/// One connection of the remote channel, as a request's handler answers on it.
#[derive(Debug)]
pub struct Connection {
    stream: UnixStream,
    reader: FrameReader,
}

impl Connection {
    /// A connection over `stream`.
    pub fn new(stream: UnixStream) -> Self {
        Connection {
            stream,
            reader: FrameReader::new(),
        }
    }

    /// The stream.
    pub fn stream(&self) -> &UnixStream {
        &self.stream
    }

    /// Reads the next frame's message; `None` at a clean end of the stream.
    pub async fn read_frame(&mut self) -> Result<Option<Vec<u8>>> {
        self.reader.read_frame(&self.stream).await
    }

    /// Receives once; answers the bytes received (0 at the end of the stream).
    pub async fn fill(&mut self) -> Result<usize> {
        self.reader.fill(&self.stream).await
    }

    /// The next whole frame already received.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>> {
        self.reader.next_frame()
    }

    /// The descriptor of the next descriptor-carrying frame.
    pub fn take_descriptor(&mut self) -> Option<OwnedFd> {
        self.reader.take_descriptor()
    }

    /// Whether the peer closed its end.
    pub fn closed(&self) -> bool {
        self.reader.closed()
    }

    /// Answers `answer`, which must not be of a descriptor-carrying kind.
    pub async fn answer(&mut self, answer: answer::Answer) -> Result<()> {
        ensure!(
            !protocol::answer_carries_descriptor(&answer),
            crate::error::ProtocolSnafu {
                reason: "an answer of a descriptor-carrying kind without its descriptor",
            }
        );
        write_frame(&self.stream, &protocol::envelope(answer), None).await
    }

    /// Answers `answer` of a descriptor-carrying kind with `descriptor` on its first byte.
    pub async fn answer_with(
        &mut self,
        answer: answer::Answer,
        descriptor: &impl AsFd,
    ) -> Result<()> {
        ensure!(
            protocol::answer_carries_descriptor(&answer),
            crate::error::ProtocolSnafu {
                reason: "a descriptor on an answer that carries none",
            }
        );
        write_frame(
            &self.stream,
            &protocol::envelope(answer),
            Some(descriptor.as_fd()),
        )
        .await
    }

    /// Answers a refusal.
    pub async fn refuse(&mut self, reason: impl Into<String>, retryable: bool) -> Result<()> {
        self.answer(answer::Answer::Refused(wire::Refused {
            reason: reason.into(),
            retryable,
        }))
        .await
    }

    /// Writes `count` handoff bytes: one for each record published.
    pub async fn wake(&mut self, count: u64) -> Result<()> {
        const PIECE: u64 = 4096;
        let ones = [1u8; PIECE as usize];
        let mut left = count;
        while left > 0 {
            let n = left.min(PIECE);
            frames::write_all(&self.stream, &ones[..n as usize]).await?;
            left -= n;
        }
        Ok(())
    }
}
