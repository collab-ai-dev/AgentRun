//! The kernel side of interception, Linux only: listeners bound inside the hub, each socket
//! marked with the admission's mark before it binds, the pre-NAT destination of an accepted
//! flow, and upstream sockets that carry the mark and connect from the host namespace. Every
//! other platform refuses these as unsupported, so the judgment code builds and tests anywhere.

use std::io;
use std::net::SocketAddr;
use std::os::fd::OwnedFd;

use tokio::net::TcpStream;

use crate::flow::Upstream;
use crate::live::Dial;

/// The socket buffer option of a proxied connection: 16 KiB, which the kernel doubles to a
/// 32 KiB queue, four queues a flow.
pub const SOCKET_BUFFER_BYTES: usize = 16 * 1024;

/// The receive queue option of a UDP session's upstream socket: 48 KiB, which the kernel doubles.
/// It holds about 40 full packets, and with the one datagram more that the kernel takes it stays
/// within what a flow's place stands for; the host's default is twice that.
pub const DATAGRAM_QUEUE_BYTES: usize = 48 * 1024;

/// Gives a TCP socket the queues of a proxied connection, before it connects or listens: an
/// accepted socket has its listener's, and the window's scale is settled in the handshake.
/// Refused where the kernel gave more: the worker's number of flows follows from the queues.
#[cfg(target_os = "linux")]
fn bound_queues(socket: &socket2::Socket) -> io::Result<()> {
    socket.set_send_buffer_size(SOCKET_BUFFER_BYTES)?;
    socket.set_recv_buffer_size(SOCKET_BUFFER_BYTES)?;
    let given = socket.send_buffer_size()?.max(socket.recv_buffer_size()?);
    if given > 2 * SOCKET_BUFFER_BYTES {
        return Err(io::Error::other(format!(
            "the kernel gave a socket a queue of {given} bytes where {SOCKET_BUFFER_BYTES} were asked"
        )));
    }
    Ok(())
}

/// The backlog a TCP listener asks for, which the hub's `net.core.somaxconn` grants: past it the
/// kernel drops the end of a handshake that connection tracking took as complete, whose entry then
/// stays for days.
pub const LISTEN_BACKLOG: i32 = 4_096;

/// The listeners of an admission, bound in the hub.
#[derive(Debug)]
pub struct HubListeners {
    /// One TCP listener a listener address.
    pub tcp: Vec<std::net::TcpListener>,
    /// One UDP socket a listener address.
    pub udp: Vec<std::net::UdpSocket>,
}

/// Binds a TCP listener and a UDP socket at each of `addresses` inside the namespace `hub`,
/// each marked with `mark` before it binds.
#[cfg(target_os = "linux")]
pub fn bind_in_hub(hub: OwnedFd, addresses: &[SocketAddr], mark: u32) -> io::Result<HubListeners> {
    use socket2::{Domain, Protocol, Socket, Type};

    let addresses = addresses.to_vec();
    // A socket belongs to the namespace of the thread that makes it: a thread of its own
    // enters the hub, makes the sockets and ends, so no thread of the runtime moves.
    std::thread::Builder::new()
        .name("egress-hub-bind".into())
        .spawn(move || -> io::Result<HubListeners> {
            rustix::thread::move_into_link_name_space(
                std::os::fd::AsFd::as_fd(&hub),
                Some(rustix::thread::LinkNameSpaceType::Network),
            )?;
            let mut listeners = HubListeners {
                tcp: Vec::with_capacity(addresses.len()),
                udp: Vec::with_capacity(addresses.len()),
            };
            for address in &addresses {
                let domain = Domain::for_address(*address);
                let tcp = Socket::new(domain, Type::STREAM, Some(Protocol::TCP))?;
                tcp.set_mark(mark)?;
                tcp.set_reuse_address(true)?;
                if address.is_ipv6() {
                    tcp.set_only_v6(true)?;
                }
                bound_queues(&tcp)?;
                tcp.bind(&(*address).into())?;
                tcp.listen(LISTEN_BACKLOG)?;
                tcp.set_nonblocking(true)?;
                listeners.tcp.push(tcp.into());

                let udp = Socket::new(domain, Type::DGRAM, Some(Protocol::UDP))?;
                udp.set_mark(mark)?;
                udp.set_reuse_address(true)?;
                // Each datagram comes with the destination the guest named.
                if address.is_ipv6() {
                    udp.set_only_v6(true)?;
                    udp.set_ip_transparent_v6(true)?;
                    nix::sys::socket::setsockopt(
                        &udp,
                        nix::sys::socket::sockopt::Ipv6OrigDstAddr,
                        &true,
                    )?;
                } else {
                    udp.set_ip_transparent_v4(true)?;
                    nix::sys::socket::setsockopt(
                        &udp,
                        nix::sys::socket::sockopt::Ipv4OrigDstAddr,
                        &true,
                    )?;
                }
                udp.bind(&(*address).into())?;
                udp.set_nonblocking(true)?;
                listeners.udp.push(udp.into());
            }
            Ok(listeners)
        })?
        .join()
        .map_err(|_| io::Error::other("the hub bind thread panicked"))?
}

/// Binds listeners in the hub: only Linux has one.
#[cfg(not(target_os = "linux"))]
pub fn bind_in_hub(
    _hub: OwnedFd,
    _addresses: &[SocketAddr],
    _mark: u32,
) -> io::Result<HubListeners> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "interception needs Linux",
    ))
}

/// A guest datagram as a transparent listener received it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Datagram {
    /// Its bytes in the buffer.
    pub length: usize,
    /// Its sender, as the hub translated it.
    pub peer: SocketAddr,
    /// The destination the guest named.
    pub destination: SocketAddr,
}

/// The control buffer a datagram's original destination is received into, reused across
/// receives.
#[cfg(target_os = "linux")]
pub fn datagram_control() -> Vec<u8> {
    nix::cmsg_space!(nix::libc::sockaddr_in6, nix::libc::sockaddr_in)
}

/// No control buffer off Linux.
#[cfg(not(target_os = "linux"))]
pub fn datagram_control() -> Vec<u8> {
    Vec::new()
}

/// Receives one datagram into `buffer` without waiting: its sender and its original
/// destination. A truncated datagram or control message, one with no sender, with no
/// destination or two, of a family not the sender's, or to port 0 is refused as invalid data.
#[cfg(target_os = "linux")]
pub fn receive_datagram(
    socket: std::os::fd::BorrowedFd<'_>,
    buffer: &mut [u8],
    control: &mut [u8],
) -> io::Result<Datagram> {
    use std::os::fd::AsRawFd;

    use nix::sys::socket::{
        ControlMessageOwned, MsgFlags, SockaddrIn, SockaddrIn6, SockaddrStorage,
    };
    let invalid = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what.to_owned());
    let mut iov = [io::IoSliceMut::new(buffer)];
    let message = nix::sys::socket::recvmsg::<SockaddrStorage>(
        socket.as_raw_fd(),
        &mut iov,
        Some(control),
        MsgFlags::MSG_DONTWAIT,
    )
    .map_err(io::Error::from)?;
    if message
        .flags
        .intersects(MsgFlags::MSG_TRUNC | MsgFlags::MSG_CTRUNC)
    {
        return Err(invalid("a truncated datagram"));
    }
    let peer = message
        .address
        .as_ref()
        .and_then(|address| {
            address
                .as_sockaddr_in()
                .map(|v4| SocketAddr::V4((*v4).into()))
                .or_else(|| {
                    address
                        .as_sockaddr_in6()
                        .map(|v6| SocketAddr::V6((*v6).into()))
                })
        })
        .ok_or_else(|| invalid("a datagram with no sender"))?;
    let mut destinations = Vec::with_capacity(1);
    for control in message.cmsgs().map_err(io::Error::from)? {
        match control {
            ControlMessageOwned::Ipv4OrigDstAddr(address) => {
                destinations.push(SocketAddr::V4(SockaddrIn::from(address).into()));
            }
            ControlMessageOwned::Ipv6OrigDstAddr(address) => {
                destinations.push(SocketAddr::V6(SockaddrIn6::from(address).into()));
            }
            _ => {}
        }
    }
    let [destination] = destinations[..] else {
        return Err(invalid("a datagram with no destination or two"));
    };
    if destination.is_ipv4() != peer.is_ipv4() || destination.port() == 0 {
        return Err(invalid("a datagram to no port, or of another family"));
    }
    Ok(Datagram {
        length: message.bytes,
        peer,
        destination,
    })
}

/// Receives a datagram: only Linux names its destination.
#[cfg(not(target_os = "linux"))]
pub fn receive_datagram(
    _socket: std::os::fd::BorrowedFd<'_>,
    _buffer: &mut [u8],
    _control: &mut [u8],
) -> io::Result<Datagram> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "a datagram's destination needs Linux",
    ))
}

/// A socket in the hub whose answers reach the guest as from `source` (the address and port
/// the guest named): transparent, marked with `mark`, bound to `source`, unconnected.
#[cfg(target_os = "linux")]
pub fn reply_socket_in_hub(
    hub: &OwnedFd,
    source: SocketAddr,
    mark: u32,
) -> io::Result<std::net::UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let hub = hub.try_clone()?;
    // A socket belongs to the namespace of the thread that makes it.
    std::thread::Builder::new()
        .name("egress-hub-reply".into())
        .spawn(move || -> io::Result<std::net::UdpSocket> {
            rustix::thread::move_into_link_name_space(
                std::os::fd::AsFd::as_fd(&hub),
                Some(rustix::thread::LinkNameSpaceType::Network),
            )?;
            let socket = Socket::new(
                Domain::for_address(source),
                Type::DGRAM,
                Some(Protocol::UDP),
            )?;
            socket.set_mark(mark)?;
            socket.set_reuse_address(true)?;
            // It only sends: the kernel's least queue.
            socket.set_recv_buffer_size(0)?;
            if source.is_ipv6() {
                socket.set_only_v6(true)?;
                socket.set_ip_transparent_v6(true)?;
            } else {
                socket.set_ip_transparent_v4(true)?;
            }
            socket.bind(&source.into())?;
            socket.set_nonblocking(true)?;
            Ok(socket.into())
        })?
        .join()
        .map_err(|_| io::Error::other("the hub reply thread panicked"))?
}

/// A reply socket in the hub: only Linux has one.
#[cfg(not(target_os = "linux"))]
pub fn reply_socket_in_hub(
    _hub: &OwnedFd,
    _source: SocketAddr,
    _mark: u32,
) -> io::Result<std::net::UdpSocket> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "interception needs Linux",
    ))
}

/// Takes a UDP port of the host that no other socket has, and holds it: a socket that takes no
/// datagram, whose port sockets of [`udp_on`] share.
#[cfg(target_os = "linux")]
pub fn port_lease(v6: bool) -> io::Result<std::net::UdpSocket> {
    use socket2::{Domain, Protocol, SockFilter, Socket, Type};
    /// The program "take nothing of any datagram".
    const DROP_ALL: &[SockFilter] = &[SockFilter::new(0x06, 0, 0, 0)];
    let (domain, any): (_, SocketAddr) = match v6 {
        true => (Domain::IPV6, (std::net::Ipv6Addr::UNSPECIFIED, 0).into()),
        false => (Domain::IPV4, (std::net::Ipv4Addr::UNSPECIFIED, 0).into()),
    };
    let socket = Socket::new(domain, Type::DGRAM, Some(Protocol::UDP))?;
    if v6 {
        socket.set_only_v6(true)?;
    }
    socket.attach_filter(DROP_ALL)?;
    // Bound before the address may be shared: the kernel picks a port that nobody has.
    socket.bind(&any.into())?;
    socket.set_reuse_address(true)?;
    Ok(socket.into())
}

/// A port of the host: only Linux keeps other datagrams from it.
#[cfg(not(target_os = "linux"))]
pub fn port_lease(_v6: bool) -> io::Result<std::net::UdpSocket> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "a port lease needs Linux",
    ))
}

/// A UDP socket on the port that `lease` holds, connected to `destination`, marked with `mark`.
#[cfg(target_os = "linux")]
pub fn udp_on(
    lease: &std::net::UdpSocket,
    destination: SocketAddr,
    mark: Option<u32>,
) -> io::Result<std::net::UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let socket = Socket::new(
        Domain::for_address(destination),
        Type::DGRAM,
        Some(Protocol::UDP),
    )?;
    if let Some(mark) = mark {
        socket.set_mark(mark)?;
    }
    socket.set_recv_buffer_size(DATAGRAM_QUEUE_BYTES)?;
    socket.set_nonblocking(true)?;
    // The ICMP errors the destination's path answers are queued for the session to forward.
    if destination.is_ipv6() {
        socket.set_only_v6(true)?;
        nix::sys::socket::setsockopt(&socket, nix::sys::socket::sockopt::Ipv6RecvErr, &true)?;
    } else {
        nix::sys::socket::setsockopt(&socket, nix::sys::socket::sockopt::Ipv4RecvErr, &true)?;
    }
    socket.set_reuse_address(true)?;
    socket.bind(&lease.local_addr()?.into())?;
    socket.connect(&destination.into())?;
    Ok(socket.into())
}

/// A socket on a leased port: only Linux leases one.
#[cfg(not(target_os = "linux"))]
pub fn udp_on(
    _lease: &std::net::UdpSocket,
    _destination: SocketAddr,
    _mark: Option<u32>,
) -> io::Result<std::net::UdpSocket> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "a port lease needs Linux",
    ))
}

/// The mark a socket has now: a live update may have given it another.
#[cfg(target_os = "linux")]
pub fn mark_of(socket: std::os::fd::BorrowedFd<'_>) -> io::Result<u32> {
    socket2::SockRef::from(&socket).mark()
}

/// The mark a socket has: only Linux marks sockets.
#[cfg(not(target_os = "linux"))]
pub fn mark_of(_socket: std::os::fd::BorrowedFd<'_>) -> io::Result<u32> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "a marked socket needs Linux",
    ))
}

/// An ICMP error an upstream socket's error queue held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IcmpError {
    /// Its ICMP (or ICMPv6) type.
    pub kind: u8,
    /// Its code.
    pub code: u8,
    /// Its information: the next hop's MTU where the error names one.
    pub info: u32,
}

/// The next ICMP error of an upstream socket's error queue, without waiting; `None` when the
/// queue is empty.
#[cfg(target_os = "linux")]
pub fn upstream_error(socket: std::os::fd::BorrowedFd<'_>) -> io::Result<Option<IcmpError>> {
    use std::os::fd::AsRawFd;

    use nix::sys::socket::{ControlMessageOwned, MsgFlags, SockaddrStorage};
    const ICMP: u8 = 2;
    const ICMP6: u8 = 3;
    loop {
        let mut payload = [0u8; 64];
        let mut iov = [io::IoSliceMut::new(&mut payload)];
        let mut control = nix::cmsg_space!(nix::libc::sock_extended_err, nix::libc::sockaddr_in6);
        let message = match nix::sys::socket::recvmsg::<SockaddrStorage>(
            socket.as_raw_fd(),
            &mut iov,
            Some(&mut control),
            MsgFlags::MSG_ERRQUEUE | MsgFlags::MSG_DONTWAIT,
        ) {
            Ok(message) => message,
            Err(nix::errno::Errno::EAGAIN) => return Ok(None),
            Err(error) => return Err(io::Error::from(error)),
        };
        for control in message.cmsgs().map_err(io::Error::from)? {
            let error = match control {
                ControlMessageOwned::Ipv4RecvErr(error, _)
                | ControlMessageOwned::Ipv6RecvErr(error, _) => error,
                _ => continue,
            };
            if error.ee_origin == ICMP || error.ee_origin == ICMP6 {
                return Ok(Some(IcmpError {
                    kind: error.ee_type,
                    code: error.ee_code,
                    info: error.ee_info,
                }));
            }
        }
        // An error of another origin (a local one): the next.
    }
}

/// An upstream socket's error queue: only Linux keeps one.
#[cfg(not(target_os = "linux"))]
pub fn upstream_error(_socket: std::os::fd::BorrowedFd<'_>) -> io::Result<Option<IcmpError>> {
    Ok(None)
}

/// A raw ICMP (ICMPv6 for an IPv6 `source`) socket in the hub that sends as from `source`:
/// transparent, marked with `mark`, non-blocking.
#[cfg(target_os = "linux")]
pub fn icmp_socket_in_hub(
    hub: &OwnedFd,
    source: std::net::IpAddr,
    mark: u32,
) -> io::Result<OwnedFd> {
    use socket2::{Domain, Protocol, Socket, Type};
    let hub = hub.try_clone()?;
    // A socket belongs to the namespace of the thread that makes it.
    std::thread::Builder::new()
        .name("egress-hub-icmp".into())
        .spawn(move || -> io::Result<OwnedFd> {
            rustix::thread::move_into_link_name_space(
                std::os::fd::AsFd::as_fd(&hub),
                Some(rustix::thread::LinkNameSpaceType::Network),
            )?;
            let (domain, protocol) = if source.is_ipv6() {
                (Domain::IPV6, Protocol::ICMPV6)
            } else {
                (Domain::IPV4, Protocol::ICMPV4)
            };
            let socket = Socket::new(domain, Type::RAW, Some(protocol))?;
            socket.set_mark(mark)?;
            if source.is_ipv6() {
                socket.set_ip_transparent_v6(true)?;
            } else {
                socket.set_ip_transparent_v4(true)?;
            }
            socket.bind(&SocketAddr::new(source, 0).into())?;
            socket.set_nonblocking(true)?;
            Ok(socket.into())
        })?
        .join()
        .map_err(|_| io::Error::other("the hub ICMP thread panicked"))?
}

/// An ICMP socket in the hub: only Linux has one.
#[cfg(not(target_os = "linux"))]
pub fn icmp_socket_in_hub(
    _hub: &OwnedFd,
    _source: std::net::IpAddr,
    _mark: u32,
) -> io::Result<OwnedFd> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "interception needs Linux",
    ))
}

/// Sends the ICMP message `message` to `to` over `socket`, whole.
#[cfg(target_os = "linux")]
pub fn send_icmp(socket: &OwnedFd, message: &[u8], to: std::net::IpAddr) -> io::Result<()> {
    let sent = socket2::SockRef::from(socket).send_to(message, &SocketAddr::new(to, 0).into())?;
    if sent == message.len() {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::WriteZero,
            "an ICMP message went short",
        ))
    }
}

/// Sends an ICMP message: only Linux has the socket.
#[cfg(not(target_os = "linux"))]
pub fn send_icmp(_socket: &OwnedFd, _message: &[u8], _to: std::net::IpAddr) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "interception needs Linux",
    ))
}

/// A descriptor of a UDP socket, which a live update retags.
pub fn descriptor_of_udp(socket: &tokio::net::UdpSocket) -> Option<OwnedFd> {
    std::os::fd::AsFd::as_fd(socket).try_clone_to_owned().ok()
}

/// Gives a live socket `mark` (`SO_MARK`): what a live update's retag does.
#[cfg(target_os = "linux")]
pub fn set_mark(socket: &OwnedFd, mark: u32) -> io::Result<()> {
    socket2::SockRef::from(socket).set_mark(mark)
}

/// Gives a socket a mark: only Linux marks sockets.
#[cfg(not(target_os = "linux"))]
pub fn set_mark(_socket: &OwnedFd, _mark: u32) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "a socket mark needs Linux",
    ))
}

/// A descriptor of a connected socket, which a live update retags.
pub fn descriptor_of(stream: &TcpStream) -> Option<OwnedFd> {
    std::os::fd::AsFd::as_fd(stream).try_clone_to_owned().ok()
}

/// The bytes sent on the TCP `socket` that its peer has not acknowledged, the end of the stream
/// counted as one; 0 where the connection is over.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
pub fn unacknowledged(socket: &OwnedFd) -> usize {
    use rustix::ioctl::{Getter, Opcode, ioctl};
    /// `TIOCOUTQ`, which is `SIOCOUTQ` of a socket.
    const QUEUED: Opcode = 0x5411;
    // A connection that was reset keeps its last count, and its queue is gone.
    if is_over(socket) {
        return 0;
    }
    // SAFETY: the call writes one `int`, for which the getter has room.
    let queued = unsafe { ioctl(socket, Getter::<QUEUED, i32>::new()) };
    queued.map_or(0, |bytes| usize::try_from(bytes).unwrap_or(0))
}

/// The bytes sent and not acknowledged: only Linux is asked.
#[cfg(not(target_os = "linux"))]
pub fn unacknowledged(_socket: &OwnedFd) -> usize {
    0
}

/// Whether the connection of the TCP `socket` is over: a socket without one names no peer.
pub fn is_over(socket: &OwnedFd) -> bool {
    rustix::net::getpeername(socket).is_err()
}

/// Makes the last close of `socket` a reset, which frees what the kernel holds of it at once.
pub fn reset_at_close(socket: &OwnedFd) {
    // Never a longer time: the close would wait, and the worker's one thread with it.
    let _ = rustix::net::sockopt::set_socket_linger(socket, Some(std::time::Duration::ZERO));
}

/// The pre-NAT destination of an accepted flow (`SO_ORIGINAL_DST`).
#[cfg(target_os = "linux")]
pub fn original_destination(stream: &TcpStream) -> io::Result<SocketAddr> {
    let socket = socket2::SockRef::from(stream);
    let original = if stream.local_addr()?.is_ipv4() {
        socket.original_dst_v4()?
    } else {
        socket.original_dst_v6()?
    };
    original
        .as_socket()
        .ok_or_else(|| io::Error::other("the original destination is not an IP address"))
}

/// The pre-NAT destination: only Linux keeps one.
#[cfg(not(target_os = "linux"))]
pub fn original_destination(_stream: &TcpStream) -> io::Result<SocketAddr> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "the original destination needs Linux",
    ))
}

/// Upstream connections from the host namespace, each socket marked before it connects and
/// held to the flow's buffer budget.
#[derive(Clone, Copy, Debug, Default)]
pub struct MarkedUpstream;

impl Upstream for MarkedUpstream {
    type Stream = TcpStream;

    async fn connect(&self, destination: SocketAddr, dial: Dial) -> io::Result<TcpStream> {
        let mark = dial.mark();
        let socket = marked_socket(destination, mark)?;
        let descriptor = std::os::fd::AsFd::as_fd(&socket).try_clone_to_owned()?;
        let dialing = dial.hold(Some(descriptor), mark);
        let stream = socket.connect(destination).await?;
        stream.set_nodelay(true)?;
        dialing.connected();
        Ok(stream)
    }

    fn holds(&self, address: std::net::IpAddr) -> bool {
        node_holds(address)
    }
}

/// Whether the node holds `address`: a datagram socket binds it, with neither `IP_FREEBIND` nor
/// `IP_TRANSPARENT`, so only an address of the node's own binds. Any answer but "not
/// available" counts as held. Valid only where `ip_nonlocal_bind` is off, which the network
/// process checks at its start.
#[cfg(target_os = "linux")]
pub fn node_holds(address: std::net::IpAddr) -> bool {
    use socket2::{Domain, Socket, Type};
    let bound = SocketAddr::new(address, 0);
    let socket = match Socket::new(Domain::for_address(bound), Type::DGRAM, None) {
        Ok(socket) => socket,
        Err(_) => return true,
    };
    if address.is_ipv6() && socket.set_only_v6(true).is_err() {
        return true;
    }
    match socket.bind(&bound.into()) {
        Ok(()) => true,
        Err(error) => error.kind() != io::ErrorKind::AddrNotAvailable,
    }
}

/// Off Linux no guest's flow leaves: every address counts as held.
#[cfg(not(target_os = "linux"))]
pub fn node_holds(_address: std::net::IpAddr) -> bool {
    true
}

#[cfg(target_os = "linux")]
fn marked_socket(destination: SocketAddr, mark: u32) -> io::Result<tokio::net::TcpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let socket = Socket::new(
        Domain::for_address(destination),
        Type::STREAM,
        Some(Protocol::TCP),
    )?;
    socket.set_mark(mark)?;
    bound_queues(&socket)?;
    socket.set_nonblocking(true)?;
    Ok(tokio::net::TcpSocket::from_std_stream(socket.into()))
}

#[cfg(not(target_os = "linux"))]
fn marked_socket(_destination: SocketAddr, _mark: u32) -> io::Result<tokio::net::TcpSocket> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "a marked socket needs Linux",
    ))
}

#[cfg(test)]
#[path = "sys.test.rs"]
mod tests;
