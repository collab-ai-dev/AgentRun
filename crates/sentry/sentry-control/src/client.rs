//! A client of the control channel: connects, sets its timeouts, says `Hello`, then sends
//! requests with IDs from 1 and waits for each reply, skipping events and other IDs and reading
//! past an oversized frame.
//!
//! A launcher that reads its connection on a thread of its own splits the client after `Hello`:
//! a [`ControlSender`] numbers and sends requests, and a [`ControlReader`] answers each frame as
//! it comes. The reader ends at a length field below 4 or above the frame bound, and passes a
//! frame that decodes as no reply and no event up as [`Received::Dropped`].

use std::io::{IoSlice, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::BorrowedFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use rustix::net::{SendAncillaryBuffer, SendAncillaryMessage, SendFlags};
use snafu::{ResultExt, ensure};

use crate::error::{
    ClosedSnafu, Error, IoSnafu, TooManyDescriptorsSnafu, UnexpectedSnafu, VersionSnafu,
};
use crate::frame::{FrameBuffer, KINDLESS_LENGTH, VERSION};
use crate::incoming::Incoming;
use crate::reply::Reply;
use crate::request::Request;

/// Descriptors one message carries at most.
pub const MAX_DESCRIPTORS: usize = 60;
/// The bytes one read asks for.
const READ_PIECE: usize = 64 * 1024;

#[cfg(any(target_os = "linux", target_os = "android"))]
const SEND_FLAGS: SendFlags = SendFlags::NOSIGNAL;
#[cfg(not(any(target_os = "linux", target_os = "android")))]
const SEND_FLAGS: SendFlags = SendFlags::empty();

/// A connection to a sentry's control socket.
#[derive(Debug)]
pub struct ControlClient {
    stream: UnixStream,
    buffer: FrameBuffer,
    piece: Vec<u8>,
    next_id: u32,
}

impl ControlClient {
    /// Connects to the socket at `path` with `timeout` on each read and write (`None` waits for
    /// good), and says `Hello`.
    pub fn connect(path: &Path, timeout: Option<Duration>) -> Result<ControlClient, Error> {
        let stream = UnixStream::connect(path).context(IoSnafu)?;
        stream.set_read_timeout(timeout).context(IoSnafu)?;
        stream.set_write_timeout(timeout).context(IoSnafu)?;
        ControlClient::hello(stream)
    }

    /// Says `Hello` on a connected stream, whose timeouts the caller set. A reply of another
    /// version, or of another kind, is refused.
    pub fn hello(stream: UnixStream) -> Result<ControlClient, Error> {
        let mut client = ControlClient {
            stream,
            buffer: FrameBuffer::new(),
            piece: Vec::new(),
            next_id: 1,
        };
        match client.call(&Request::Hello { version: VERSION }, &[])? {
            Reply::Hello { version } => {
                ensure!(version == VERSION, VersionSnafu { version });
                Ok(client)
            }
            other => UnexpectedSnafu { kind: other.kind() }.fail(),
        }
    }

    /// Sends a request with the descriptors that ride with it, beside the frame's first byte,
    /// and answers its ID. A message carries at most [`MAX_DESCRIPTORS`].
    pub fn send(&mut self, request: &Request, fds: &[BorrowedFd<'_>]) -> Result<u32, Error> {
        send_numbered(&self.stream, &mut self.next_id, request, fds)
    }

    /// Sends a request and waits for its reply; events and replies to other IDs are skipped.
    pub fn call(&mut self, request: &Request, fds: &[BorrowedFd<'_>]) -> Result<Reply, Error> {
        let id = self.send(request, fds)?;
        loop {
            if let Incoming::Reply { id: got, reply } = self.read_incoming()?
                && got == id
            {
                return Ok(reply);
            }
        }
    }

    /// The next reply or event. An oversized frame is read past; a frame of an unknown kind is
    /// refused.
    pub fn read_incoming(&mut self) -> Result<Incoming, Error> {
        loop {
            match self.buffer.next_frame() {
                Ok(Some(frame)) => return Incoming::decode(frame),
                Ok(None) => fill(&self.stream, &mut self.piece, &mut self.buffer)?,
                Err(Error::FrameTooLarge { .. }) => self.buffer.skip_oversized(),
                Err(e) => return Err(e),
            }
        }
    }

    /// The connection, for a caller that reads on its own.
    pub fn into_stream(self) -> UnixStream {
        self.stream
    }

    /// The two halves of the connection, for a caller that reads it on a thread of its own: the
    /// sender numbers on where the client stopped, and the reader, on a copy of the connection,
    /// starts with the bytes the client read past its last reply.
    pub fn split(self) -> Result<(ControlSender, ControlReader), Error> {
        let copy = self.stream.try_clone().context(IoSnafu)?;
        Ok((
            ControlSender {
                stream: self.stream,
                next_id: self.next_id,
            },
            ControlReader {
                stream: copy,
                buffer: self.buffer,
                piece: self.piece,
            },
        ))
    }
}

/// The sending half of a split connection: numbers each request and sends it with its
/// descriptors. A request whose reply nobody awaits is sent the same way.
#[derive(Debug)]
pub struct ControlSender {
    stream: UnixStream,
    next_id: u32,
}

impl ControlSender {
    /// The ID the next request takes, so a caller can expect its reply before it sends.
    pub fn next_id(&self) -> u32 {
        self.next_id
    }

    /// Sends a request with the descriptors that ride with it and answers its ID.
    pub fn send(&mut self, request: &Request, fds: &[BorrowedFd<'_>]) -> Result<u32, Error> {
        send_numbered(&self.stream, &mut self.next_id, request, fds)
    }

    /// Shuts the connection down both ways, which ends the reader's wait.
    pub fn shutdown(&self) {
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }
}

/// What the reader of a split connection takes from one frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Received {
    /// A reply or an event.
    Incoming(Incoming),
    /// A frame that decodes as no reply and no event: a length field of 4 (an ID and no kind:
    /// `kind` is none), an unknown kind, or a payload its kind does not read.
    Dropped { id: u32, kind: Option<u8> },
}

/// The reading half of a split connection.
#[derive(Debug)]
pub struct ControlReader {
    stream: UnixStream,
    buffer: FrameBuffer,
    piece: Vec<u8>,
}

impl ControlReader {
    /// The next frame. The connection's end, a read error, and a length field below 4 or above
    /// the frame bound end the reading with an error.
    pub fn receive(&mut self) -> Result<Received, Error> {
        loop {
            let kindless = self.buffer.front_length() == Some(KINDLESS_LENGTH);
            let taken = if kindless {
                self.buffer
                    .take_kindless()
                    .map(|id| Received::Dropped { id, kind: None })
            } else {
                self.buffer
                    .next_frame()?
                    .map(|frame| match Incoming::decode(frame) {
                        Ok(incoming) => Received::Incoming(incoming),
                        Err(_) => Received::Dropped {
                            id: frame.id,
                            kind: Some(frame.kind),
                        },
                    })
            };
            match taken {
                Some(received) => return Ok(received),
                None => fill(&self.stream, &mut self.piece, &mut self.buffer)?,
            }
        }
    }
}

/// Numbers a request from `next_id` (never 0), checks its descriptors and sends it.
fn send_numbered(
    stream: &UnixStream,
    next_id: &mut u32,
    request: &Request,
    fds: &[BorrowedFd<'_>],
) -> Result<u32, Error> {
    ensure!(
        fds.len() <= MAX_DESCRIPTORS,
        TooManyDescriptorsSnafu { count: fds.len() }
    );
    let id = *next_id;
    *next_id = next_id.wrapping_add(1).max(1);
    let frame = request.encode(id);
    write_frame(stream, &frame, fds)?;
    Ok(id)
}

/// Reads one piece of the connection into `buffer`; the connection's end is an error.
fn fill(stream: &UnixStream, piece: &mut Vec<u8>, buffer: &mut FrameBuffer) -> Result<(), Error> {
    piece.resize(READ_PIECE, 0);
    let mut reading = stream;
    let n = loop {
        match reading.read(piece) {
            Ok(n) => break n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error).context(IoSnafu),
        }
    };
    ensure!(n > 0, ClosedSnafu);
    buffer.extend(&piece[..n]);
    Ok(())
}

/// Writes a frame; its descriptors go beside its first byte.
fn write_frame(stream: &UnixStream, frame: &[u8], fds: &[BorrowedFd<'_>]) -> Result<(), Error> {
    let mut writing = stream;
    if fds.is_empty() {
        return writing.write_all(frame).context(IoSnafu);
    }
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MAX_DESCRIPTORS))];
    let mut control = SendAncillaryBuffer::new(&mut space);
    ensure!(
        control.push(SendAncillaryMessage::ScmRights(fds)),
        TooManyDescriptorsSnafu { count: fds.len() }
    );
    let iov = [IoSlice::new(frame)];
    let sent = loop {
        match rustix::net::sendmsg(stream, &iov, &mut control, SEND_FLAGS) {
            Ok(n) => break n,
            Err(rustix::io::Errno::INTR) => continue,
            Err(e) => return Err(std::io::Error::from(e)).context(IoSnafu),
        }
    };
    // The descriptors went with the first byte; a short send writes the rest plainly.
    writing.write_all(&frame[sent..]).context(IoSnafu)
}

#[cfg(test)]
#[path = "client.test.rs"]
mod tests;
