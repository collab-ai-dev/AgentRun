//! The routing netlink socket: one request at a time, each waited for until the kernel
//! acknowledges it. The exchange runs over [`Datagrams`], the kernel's socket on Linux, so what
//! it sends and how it reads the answers is tested on any system.

use snafu::ResultExt;

use crate::error::{Error, KernelSnafu, SocketSnafu, UnansweredSnafu};
use crate::message::{Reply, Request};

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
        rustix::net::sockopt::set_socket_timeout(
            &fd,
            rustix::net::sockopt::Timeout::Recv,
            Some(ANSWER_WAIT),
        )
        .map_err(std::io::Error::from)
        .context(SocketSnafu)?;
        // The kernel's own words on a refusal, and not the whole request with them: a kernel
        // that knows neither says the errno alone.
        for option in [libc::NETLINK_EXT_ACK, libc::NETLINK_CAP_ACK] {
            let _ = set_netlink_option(&fd, option);
        }
        Ok(KernelSocket { fd })
    }
}

/// How long an answer is waited for. The kernel answers a request while it takes it, however long
/// it waits for its lock on the links then: this bounds an answer that never comes, as where
/// there was no memory for it.
#[cfg(target_os = "linux")]
const ANSWER_WAIT: std::time::Duration = std::time::Duration::from_secs(10);

/// Turns the netlink `option` of `fd` on.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
fn set_netlink_option(fd: &rustix::fd::OwnedFd, option: libc::c_int) -> std::io::Result<()> {
    use std::os::fd::AsRawFd as _;

    let on: libc::c_int = 1;
    // SAFETY: the option takes one int, which `on` is and which outlives the call; `fd` is open.
    let result = unsafe {
        libc::setsockopt(
            fd.as_raw_fd(),
            libc::SOL_NETLINK,
            option,
            std::ptr::from_ref(&on).cast(),
            size_of::<libc::c_int>() as libc::socklen_t,
        )
    };
    if result < 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Runs `call` again while a signal ends it.
#[cfg(target_os = "linux")]
fn uninterrupted<T>(mut call: impl FnMut() -> rustix::io::Result<T>) -> std::io::Result<T> {
    loop {
        match call() {
            Err(rustix::io::Errno::INTR) => {}
            answered => return answered.map_err(std::io::Error::from),
        }
    }
}

#[cfg(target_os = "linux")]
impl Datagrams for KernelSocket {
    fn send(&mut self, message: &[u8]) -> std::io::Result<usize> {
        uninterrupted(|| rustix::net::send(&self.fd, message, rustix::net::SendFlags::empty()))
    }

    fn receive(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        // The kernel tells the datagram's whole length, also of one cut to the buffer.
        let room = buffer.len();
        let whole = uninterrupted(|| {
            rustix::net::recv(&self.fd, &mut *buffer, rustix::net::RecvFlags::TRUNC)
                .map(|(_, whole)| whole)
        })?;
        if whole > room {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "an answer longer than the buffer",
            ));
        }
        Ok(whole)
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

    /// The index of the link `name`, which is there: read without the lock that every change of a
    /// link of the host takes, and that a link query waits for.
    #[cfg(target_os = "linux")]
    pub fn index_of(&self, name: &str) -> Result<u32, Error> {
        rustix::net::netdevice::name_to_index(&self.transport.fd, name)
            .map_err(std::io::Error::from)
            .context(SocketSnafu)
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
            for reply in self.receive(R::NAME, sequence)? {
                if let Reply::Ack { sequence: acked } = reply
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
            for reply in self.receive("a link query", sequence)? {
                match reply {
                    Reply::Link {
                        sequence: answered,
                        index,
                    } if answered == sequence => return Ok(index),
                    Reply::Done { sequence: answered } if answered == sequence => {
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

    /// The messages of the next datagram; the kernel's refusal of the request `request` of
    /// `sequence` is the error. What it says of an earlier one, whose caller waits no more, is
    /// that one's.
    fn receive(&mut self, request: &'static str, sequence: u32) -> Result<Vec<Reply>, Error> {
        let read = match self.transport.receive(&mut self.buffer[..]) {
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                return UnansweredSnafu { request }.fail();
            }
            Err(error) => return Err(error).context(SocketSnafu),
        };
        let mut replies = crate::message::parse_reply(&self.buffer[..read])?;
        let refused =
            |reply: &Reply| matches!(reply, Reply::Refused { sequence: of, .. } if *of == sequence);
        if let Some(at) = replies.iter().position(refused)
            && let Reply::Refused { errno, reason, .. } = replies.swap_remove(at)
        {
            return KernelSnafu {
                request,
                errno,
                reason,
            }
            .fail();
        }
        Ok(replies)
    }
}

#[cfg(test)]
#[path = "socket.test.rs"]
mod tests;
