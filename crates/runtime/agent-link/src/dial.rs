//! The dial: a stream to a guest port through the VMM's hybrid vsock socket, or through the host
//! kernel's vsock on Linux.
//!
//! Through a hybrid socket the node writes `CONNECT <port>\n` and reads `OK <host port>\n`;
//! every byte after that line is the guest port's. The line is looked at before it is taken, so no
//! byte of the guest's stream is taken with it.

use std::path::PathBuf;
use std::time::Duration;

use agentrun_guest_wire::ForwardPrelude;
use agentrun_guest_wire::transport::{
    FORWARD_PORT, MAX_CONNECT_REPLY_BYTES, VSOCK_SOCKET, connect_line, parse_connect_reply,
};
use rustix::net::RecvFlags;
use snafu::ResultExt;
use tokio::io::{AsyncReadExt, AsyncWriteExt, Interest};
use tokio::net::UnixStream;
use tokio::time::Instant;

use crate::early::EarlyForward;
use crate::error::{ConnectSocketSnafu, Error, TimedOutSnafu, VmmRefusedSnafu};

/// Where a guest's vsock is reached.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum VsockTarget {
    /// The VMM's hybrid vsock socket (Firecracker, Cloud Hypervisor).
    Hybrid {
        /// The socket's path, `vms/<id>/vsock.sock` under the node's run directory.
        socket: PathBuf,
    },
    /// The guest's CID on the host kernel's vsock; Linux only.
    Kernel {
        /// The guest's CID.
        cid: u32,
    },
}

impl VsockTarget {
    /// The hybrid socket of a VM whose run directory is `vm_dir`.
    pub fn hybrid_in(vm_dir: impl Into<PathBuf>) -> VsockTarget {
        VsockTarget::Hybrid {
            socket: vm_dir.into().join(VSOCK_SOCKET),
        }
    }

    /// A stream to guest port `port`, within `timeout`. A vsock socket is driven as the same
    /// stream type as a Unix socket: both are stream sockets read and written with the same calls.
    pub async fn dial(&self, port: u32, timeout: Duration) -> Result<UnixStream, Error> {
        let deadline = Instant::now() + timeout;
        match tokio::time::timeout_at(deadline, self.dial_inner(port)).await {
            Ok(result) => result,
            Err(_) => TimedOutSnafu {
                what: "the vsock dial",
            }
            .fail(),
        }
    }

    /// A forward of `prelude`'s port whose dial goes out with the first bytes written to it: only
    /// the socket of the VMM is connected here, within `timeout`.
    pub async fn forward_early(
        &self,
        prelude: ForwardPrelude,
        timeout: Duration,
    ) -> Result<EarlyForward<UnixStream>, Error> {
        let VsockTarget::Hybrid { socket } = self else {
            let stream = self.dial(FORWARD_PORT, timeout).await?;
            return Ok(EarlyForward::from_agent(stream, prelude));
        };
        match tokio::time::timeout(timeout, UnixStream::connect(socket)).await {
            Ok(connected) => connected
                .map(|stream| EarlyForward::from_vmm(stream, prelude))
                .context(ConnectSocketSnafu { path: socket }),
            Err(_) => TimedOutSnafu {
                what: "the vsock dial",
            }
            .fail(),
        }
    }

    async fn dial_inner(&self, port: u32) -> Result<UnixStream, Error> {
        match self {
            VsockTarget::Hybrid { socket } => {
                let mut stream = UnixStream::connect(socket)
                    .await
                    .context(ConnectSocketSnafu { path: socket })?;
                stream
                    .write_all(connect_line(port).as_bytes())
                    .await
                    .context(ConnectSocketSnafu { path: socket })?;
                let line = read_line(&mut stream, MAX_CONNECT_REPLY_BYTES)
                    .await
                    .context(ConnectSocketSnafu { path: socket })?;
                match line {
                    Some(line) => {
                        parse_connect_reply(&line).map_err(|error| {
                            VmmRefusedSnafu {
                                port,
                                reason: error.to_string(),
                            }
                            .build()
                        })?;
                        Ok(stream)
                    }
                    None => VmmRefusedSnafu {
                        port,
                        reason: "the VMM closed the socket",
                    }
                    .fail(),
                }
            }
            VsockTarget::Kernel { cid } => crate::vsock::connect(*cid, port).await,
        }
    }
}

/// Reads one line, its newline included, at most `max` bytes, and no byte after it: those are the
/// stream's. `None` when the peer closes before a newline, and an error past `max` bytes.
pub(crate) async fn read_line(
    stream: &mut UnixStream,
    max: usize,
) -> std::io::Result<Option<Vec<u8>>> {
    let mut line = Vec::with_capacity(max);
    loop {
        let mut piece = [0u8; PIECE];
        let bound = PIECE.min(max - line.len());
        let seen = peek(stream, &mut piece[..bound]).await?;
        if seen == 0 {
            return Ok(None);
        }
        let end = piece[..seen].iter().position(|byte| *byte == b'\n');
        // What was seen stands in the socket: this waits for nothing.
        let taken = &mut piece[..end.map_or(seen, |at| at + 1)];
        stream.read_exact(taken).await?;
        line.extend_from_slice(taken);
        if end.is_some() {
            return Ok(Some(line));
        }
        if line.len() >= max {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "a line past its bound",
            ));
        }
    }
}

/// The bytes of a line looked at in one call: every line of a dial is shorter.
const PIECE: usize = 64;

/// Copies what stands next in the socket into `into` and leaves it there.
async fn peek(stream: &UnixStream, into: &mut [u8]) -> std::io::Result<usize> {
    loop {
        stream.readable().await?;
        let seen = stream.try_io(Interest::READABLE, || {
            let (_, seen) = rustix::net::recv(stream, &mut *into, RecvFlags::PEEK)?;
            Ok(seen)
        });
        match seen {
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            seen => return seen,
        }
    }
}

#[cfg(test)]
#[path = "dial.test.rs"]
mod tests;
