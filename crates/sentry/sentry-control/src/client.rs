//! A client of the control channel: connects, sets its timeouts, says `Hello`, then sends
//! requests with IDs from 1 and waits for each reply, skipping events and other IDs and reading
//! past an oversized frame.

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
use crate::frame::{FrameBuffer, VERSION};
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
        ensure!(
            fds.len() <= MAX_DESCRIPTORS,
            TooManyDescriptorsSnafu { count: fds.len() }
        );
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let frame = request.encode(id);
        self.write_frame(&frame, fds)?;
        Ok(id)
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
                Ok(None) => self.fill()?,
                Err(Error::FrameTooLarge { .. }) => self.buffer.skip_oversized(),
                Err(e) => return Err(e),
            }
        }
    }

    /// The connection, for a caller that reads on its own.
    pub fn into_stream(self) -> UnixStream {
        self.stream
    }

    fn fill(&mut self) -> Result<(), Error> {
        self.piece.resize(READ_PIECE, 0);
        let n = loop {
            match self.stream.read(&mut self.piece) {
                Ok(n) => break n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error).context(IoSnafu),
            }
        };
        ensure!(n > 0, ClosedSnafu);
        self.buffer.extend(&self.piece[..n]);
        Ok(())
    }

    fn write_frame(&mut self, frame: &[u8], fds: &[BorrowedFd<'_>]) -> Result<(), Error> {
        if fds.is_empty() {
            return self.stream.write_all(frame).context(IoSnafu);
        }
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(MAX_DESCRIPTORS))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        ensure!(
            control.push(SendAncillaryMessage::ScmRights(fds)),
            TooManyDescriptorsSnafu { count: fds.len() }
        );
        let iov = [IoSlice::new(frame)];
        let sent = loop {
            match rustix::net::sendmsg(&self.stream, &iov, &mut control, SEND_FLAGS) {
                Ok(n) => break n,
                Err(rustix::io::Errno::INTR) => continue,
                Err(e) => return Err(std::io::Error::from(e)).context(IoSnafu),
            }
        };
        // The descriptors went with the first byte; a short send writes the rest plainly.
        self.stream.write_all(&frame[sent..]).context(IoSnafu)
    }
}

#[cfg(test)]
#[path = "client.test.rs"]
mod tests;
