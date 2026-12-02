//! The routing netlink socket: one request at a time, each waited for until the kernel
//! acknowledges it. The exchange runs over [`Datagrams`], the kernel's socket on Linux, so what
//! it sends and how it reads the answers is tested on any system.

use snafu::ResultExt;

use crate::error::{Error, SocketSnafu};
use crate::message::Request;

/// The bytes of one reply datagram the socket reads.
const REPLY_BYTES: usize = 32 * 1024;

/// The datagrams of a netlink socket: a message sent whole, a reply read one datagram at a time.
pub trait Datagrams {
    /// Sends `message`; answers the bytes taken.
    fn send(&mut self, message: &[u8]) -> std::io::Result<usize>;
    /// Reads one datagram into `buffer`; answers its length.
    fn receive(&mut self, buffer: &mut [u8]) -> std::io::Result<usize>;
}

/// The kernel's `NETLINK_ROUTE` socket, bound. Linux only: elsewhere none can be opened.
#[derive(Debug)]
pub struct KernelSocket {
    #[cfg(target_os = "linux")]
    fd: rustix::fd::OwnedFd,
    #[cfg(not(target_os = "linux"))]
    _none: (),
}

#[cfg(target_os = "linux")]
impl KernelSocket {
    /// Opens and binds a routing socket.
    pub fn open() -> Result<KernelSocket, Error> {
        use rustix::net::netlink::SocketAddrNetlink;
        use rustix::net::{AddressFamily, SocketFlags, SocketType, bind, socket_with};

        // Protocol 0 of the netlink family is `NETLINK_ROUTE`.
        let fd = socket_with(
            AddressFamily::NETLINK,
            SocketType::RAW,
            SocketFlags::CLOEXEC,
            None,
        )
        .map_err(std::io::Error::from)
        .context(SocketSnafu)?;
        bind(&fd, &SocketAddrNetlink::new(0, 0))
            .map_err(std::io::Error::from)
            .context(SocketSnafu)?;
        Ok(KernelSocket { fd })
    }
}

#[cfg(target_os = "linux")]
impl Datagrams for KernelSocket {
    fn send(&mut self, message: &[u8]) -> std::io::Result<usize> {
        rustix::net::send(&self.fd, message, rustix::net::SendFlags::empty())
            .map_err(std::io::Error::from)
    }

    fn receive(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        rustix::net::recv(&self.fd, buffer, rustix::net::RecvFlags::empty())
            .map(|(read, _)| read)
            .map_err(std::io::Error::from)
    }
}

#[cfg(not(target_os = "linux"))]
impl KernelSocket {
    /// Opens a routing socket: this system has no rtnetlink.
    pub fn open() -> Result<KernelSocket, Error> {
        crate::error::UnsupportedSnafu.fail()
    }
}

#[cfg(not(target_os = "linux"))]
impl Datagrams for KernelSocket {
    fn send(&mut self, _message: &[u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::Unsupported.into())
    }

    fn receive(&mut self, _buffer: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::ErrorKind::Unsupported.into())
    }
}

/// A `NETLINK_ROUTE` socket. Each request carries a fresh sequence number and waits for the
/// kernel's acknowledgement of that number; a refusal answers the kernel's errno.
#[derive(Debug)]
pub struct NetlinkSocket<T = KernelSocket> {
    transport: T,
    sequence: u32,
    buffer: Vec<u8>,
}

impl NetlinkSocket<KernelSocket> {
    /// Opens and binds the kernel's routing socket; refused off Linux.
    pub fn open() -> Result<NetlinkSocket, Error> {
        Ok(NetlinkSocket::over(KernelSocket::open()?))
    }
}

impl<T: Datagrams> NetlinkSocket<T> {
    /// The socket over `transport`.
    pub fn over(transport: T) -> NetlinkSocket<T> {
        NetlinkSocket {
            transport,
            sequence: 0,
            buffer: vec![0; REPLY_BYTES],
        }
    }

    /// The transport the socket runs over.
    pub fn transport(&self) -> &T {
        &self.transport
    }

    /// The transport the socket runs over, to change.
    pub fn transport_mut(&mut self) -> &mut T {
        &mut self.transport
    }

    /// Sends `request` and waits for its acknowledgement.
    pub fn execute<R: Request>(&mut self, request: &R) -> Result<(), Error> {
        let sequence = self.next_sequence();
        let message = request.encode(sequence)?;
        self.send(&message)?;
        loop {
            for reply in self.receive(R::NAME)? {
                if let crate::Reply::Ack { sequence: acked } = reply
                    && acked == sequence
                {
                    return Ok(());
                }
            }
        }
    }

    /// The index of the link named `name`.
    pub fn link_index(&mut self, name: &str) -> Result<u32, Error> {
        let sequence = self.next_sequence();
        let message = crate::LinkQuery {
            name: name.to_string(),
        }
        .encode(sequence)?;
        self.send(&message)?;
        loop {
            for reply in self.receive("a link query")? {
                match reply {
                    crate::Reply::Link {
                        sequence: answered,
                        index,
                    } if answered == sequence => return Ok(index),
                    crate::Reply::Done { sequence: answered } if answered == sequence => {
                        return crate::error::ReplySnafu {
                            reason: "no link of that name",
                        }
                        .fail();
                    }
                    _ => {}
                }
            }
        }
    }

    fn next_sequence(&mut self) -> u32 {
        self.sequence = self.sequence.wrapping_add(1).max(1);
        self.sequence
    }

    fn send(&mut self, message: &[u8]) -> Result<(), Error> {
        let sent = self.transport.send(message).context(SocketSnafu)?;
        snafu::ensure!(
            sent == message.len(),
            crate::error::ReplySnafu {
                reason: "the kernel took part of a request",
            }
        );
        Ok(())
    }

    fn receive(&mut self, request: &'static str) -> Result<Vec<crate::Reply>, Error> {
        let read = self
            .transport
            .receive(&mut self.buffer[..])
            .context(SocketSnafu)?;
        crate::message::parse_reply(&self.buffer[..read], request)
    }
}

#[cfg(test)]
#[path = "socket.test.rs"]
mod tests;
