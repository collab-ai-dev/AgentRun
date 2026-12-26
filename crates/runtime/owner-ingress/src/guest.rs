//! The dial of a guest: the VMM's hybrid vsock socket (through the agent link), the agent's
//! port or its forwarder, and the forward prelude.
//!
//! A host client of the socket writes `CONNECT <port>\n` and reads `OK ...\n`. On the
//! forwarder's port it then writes `FORWARD <port>\n` and reads `OK\n` or `ERR <code>\n`.
//! An HTTP request waits for neither: it goes out in one write with both lines.

use std::future::Future;
use std::io;
use std::path::Path;
use std::time::Duration;

use agentrun_agent_link::{EarlyForward, VsockTarget};
pub use agentrun_guest_wire::transport::{AGENT_PORT, FORWARD_PORT};
use agentrun_guest_wire::{ForwardPrelude, ForwardRefusal, ForwardReply};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::UnixStream;

/// The longest answer line read from the forwarder.
pub const MAX_LINE_BYTES: usize = 64;

/// A stream to a guest.
pub trait GuestStream: AsyncRead + AsyncWrite + Unpin + Send + 'static {}

impl<T: AsyncRead + AsyncWrite + Unpin + Send + 'static> GuestStream for T {}

/// How owner ingress reaches a guest: a connection to a vsock port through the VMM's socket.
pub trait GuestDial: Send + Sync + 'static {
    /// The stream a dial answers.
    type Stream: GuestStream;

    /// Connects to `port` of the guest behind the VMM socket `vsock`.
    fn dial(
        &self,
        vsock: &Path,
        port: u32,
    ) -> impl Future<Output = io::Result<Self::Stream>> + Send;

    /// A forward to TCP port `port` of the guest behind `vsock`, whose dial goes out with the
    /// first bytes written to it.
    fn forward(
        &self,
        vsock: &Path,
        port: u16,
    ) -> impl Future<Output = io::Result<EarlyForward<Self::Stream>>> + Send {
        async move {
            let agent = self.dial(vsock, FORWARD_PORT).await?;
            Ok(EarlyForward::from_agent(agent, prelude(port)))
        }
    }
}

/// The prelude of a forward that does not wait for its port.
fn prelude(port: u16) -> ForwardPrelude {
    ForwardPrelude {
        port,
        wait_ms: None,
    }
}

/// The production dial: the agent link's dial of the VMM's hybrid vsock socket.
#[derive(Clone, Copy, Debug)]
pub struct VsockDial {
    /// The bound of the connection and its `OK`.
    pub timeout: Duration,
}

impl GuestDial for VsockDial {
    type Stream = UnixStream;

    async fn dial(&self, vsock: &Path, port: u32) -> io::Result<UnixStream> {
        let target = VsockTarget::Hybrid {
            socket: vsock.to_path_buf(),
        };
        target
            .dial(port, self.timeout)
            .await
            .map_err(|error| io::Error::new(io::ErrorKind::ConnectionRefused, error.to_string()))
    }

    async fn forward(&self, vsock: &Path, port: u16) -> io::Result<EarlyForward<UnixStream>> {
        let target = VsockTarget::Hybrid {
            socket: vsock.to_path_buf(),
        };
        target
            .forward_early(prelude(port), self.timeout)
            .await
            .map_err(|error| io::Error::new(io::ErrorKind::ConnectionRefused, error.to_string()))
    }
}

/// What the forwarder answered a prelude.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Forwarded {
    /// `OK`: bytes after it are the guest port's.
    Ok,
    /// `ERR <code>`.
    Refused(ForwardRefusal),
}

/// Sends the forward prelude for guest `port` and reads the forwarder's answer.
pub async fn forward<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    port: u16,
) -> io::Result<Forwarded> {
    stream.write_all(prelude(port).line().as_bytes()).await?;
    let line = read_line(stream).await?;
    match ForwardReply::parse(format!("{line}\n").as_bytes()) {
        Ok(ForwardReply::Ok) => Ok(Forwarded::Ok),
        Ok(ForwardReply::Refused(refusal)) => Ok(Forwarded::Refused(refusal)),
        Err(_) => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "the forwarder answered neither OK nor ERR",
        )),
    }
}

/// Reads one line of at most [`MAX_LINE_BYTES`] without reading past its newline: bytes after
/// it belong to the stream.
pub async fn read_line<S: AsyncRead + Unpin>(stream: &mut S) -> io::Result<String> {
    let mut line = Vec::with_capacity(16);
    loop {
        let byte = stream.read_u8().await?;
        if byte == b'\n' {
            break;
        }
        if line.len() == MAX_LINE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "an answer line is too long",
            ));
        }
        line.push(byte);
    }
    String::from_utf8(line)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "an answer line is not text"))
}

#[cfg(test)]
#[path = "guest.test.rs"]
mod tests;
