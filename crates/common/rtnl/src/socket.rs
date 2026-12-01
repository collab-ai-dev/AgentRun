//! The routing netlink socket: one request at a time, each waited for until the kernel
//! acknowledges it.

use crate::error::Error;
use crate::message::Request;

/// The bytes of one reply datagram the socket reads.
#[cfg(target_os = "linux")]
const REPLY_BYTES: usize = 32 * 1024;

/// A `NETLINK_ROUTE` socket. Each request carries a fresh sequence number and waits for the
/// kernel's acknowledgement of that number; a refusal answers the kernel's errno.
#[derive(Debug)]
pub struct NetlinkSocket {
    #[cfg(target_os = "linux")]
    fd: rustix::fd::OwnedFd,
    #[cfg(target_os = "linux")]
    sequence: u32,
    #[cfg(target_os = "linux")]
    buffer: Vec<u8>,
}

#[cfg(target_os = "linux")]
impl NetlinkSocket {
    /// Opens and binds a routing socket.
    pub fn open() -> Result<NetlinkSocket, Error> {
        use rustix::net::netlink::SocketAddrNetlink;
        use rustix::net::{AddressFamily, SocketFlags, SocketType, bind, socket_with};

        // Protocol 0 of the netlink family is `NETLINK_ROUTE`.
        let fd = socket_with(
            AddressFamily::NETLINK,
            SocketType::RAW,
            SocketFlags::CLOEXEC,
            None,
        )
        .map_err(socket_error)?;
        bind(&fd, &SocketAddrNetlink::new(0, 0)).map_err(socket_error)?;
        Ok(NetlinkSocket {
            fd,
            sequence: 0,
            buffer: vec![0; REPLY_BYTES],
        })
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
        use rustix::net::{SendFlags, send};

        let sent = send(&self.fd, message, SendFlags::empty()).map_err(socket_error)?;
        snafu::ensure!(
            sent == message.len(),
            crate::error::ReplySnafu {
                reason: "the kernel took part of a request",
            }
        );
        Ok(())
    }

    fn receive(&mut self, request: &'static str) -> Result<Vec<crate::Reply>, Error> {
        use rustix::net::{RecvFlags, recv};

        let (read, _) =
            recv(&self.fd, &mut self.buffer[..], RecvFlags::empty()).map_err(socket_error)?;
        crate::message::parse_reply(&self.buffer[..read], request)
    }
}

#[cfg(target_os = "linux")]
fn socket_error(errno: rustix::io::Errno) -> Error {
    snafu::IntoError::into_error(crate::error::SocketSnafu, std::io::Error::from(errno))
}

#[cfg(not(target_os = "linux"))]
impl NetlinkSocket {
    /// Opens a routing socket: this system has no rtnetlink.
    pub fn open() -> Result<NetlinkSocket, Error> {
        crate::error::UnsupportedSnafu.fail()
    }

    /// Sends a request: this system has no rtnetlink.
    pub fn execute<R: Request>(&mut self, _request: &R) -> Result<(), Error> {
        crate::error::UnsupportedSnafu.fail()
    }

    /// Looks a link up: this system has no rtnetlink.
    pub fn link_index(&mut self, _name: &str) -> Result<u32, Error> {
        crate::error::UnsupportedSnafu.fail()
    }
}

#[cfg(test)]
#[path = "socket.test.rs"]
mod tests;
