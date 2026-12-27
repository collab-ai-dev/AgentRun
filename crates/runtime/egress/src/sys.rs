//! The kernel side of interception, Linux only: listeners bound inside the hub, each socket
//! marked with the admission's mark before it binds, the pre-NAT destination of an accepted
//! flow, and upstream sockets that carry the mark and connect from the host namespace. Every
//! other platform refuses these as unsupported, so the judgment code builds and tests anywhere.

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::ops::Range;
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

/// The receive queue option of a socket that asks a DNS server: 8 KiB, which the kernel doubles. It
/// waits for one answer, and a guest may have many such questions open.
pub const DNS_QUEUE_BYTES: usize = 8 * 1024;

/// The receive queue option of a socket of a guest's pings: 16 KiB, which the kernel doubles. The hub
/// lets few requests of one guest through, and one datagram more than the queue holds is taken.
pub const PING_QUEUE_BYTES: usize = 16 * 1024;

/// The socket filter program that takes nothing.
#[cfg(target_os = "linux")]
const DROP_ALL: &[socket2::SockFilter] = &[socket2::SockFilter::new(0x06, 0, 0, 0)];

/// The listeners of an admission, bound in the hub.
#[derive(Debug)]
pub struct HubListeners {
    /// One TCP listener a listener address.
    pub tcp: Vec<std::net::TcpListener>,
    /// One UDP socket a listener address.
    pub udp: Vec<std::net::UdpSocket>,
    /// One raw ICMP socket a family of the listener addresses, for the guest's echo requests. The
    /// runtime waits for it as for any datagram socket.
    pub echo: Vec<std::net::UdpSocket>,
}

/// Brings the calling thread into the network namespace `hub`: a thread that runs nothing else.
#[cfg(target_os = "linux")]
pub fn enter(hub: &OwnedFd) -> io::Result<()> {
    let network = Some(rustix::thread::LinkNameSpaceType::Network);
    rustix::thread::move_into_link_name_space(std::os::fd::AsFd::as_fd(hub), network)?;
    Ok(())
}

/// Brings a thread into another namespace: only Linux has them.
#[cfg(not(target_os = "linux"))]
pub fn enter(_hub: &OwnedFd) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "interception needs Linux",
    ))
}

/// Binds a TCP listener and a UDP socket at each of `addresses` in the calling thread's namespace,
/// each marked with `mark` before it binds. Neither shares its address: a socket that an earlier
/// admission left there is an error, and takes nothing of what the guest sends. Beside them, what
/// takes the echo requests that come in by `interface`, and its router solicitations with
/// `solicited`.
#[cfg(target_os = "linux")]
pub fn listeners(
    addresses: &[SocketAddr],
    interface: &str,
    mark: u32,
    solicited: bool,
) -> io::Result<HubListeners> {
    use socket2::{Domain, Protocol, Socket, Type};

    let mut listeners = HubListeners {
        tcp: Vec::with_capacity(addresses.len()),
        udp: Vec::with_capacity(addresses.len()),
        echo: Vec::with_capacity(addresses.len()),
    };
    for address in addresses {
        let domain = Domain::for_address(*address);
        let tcp = Socket::new(domain, Type::STREAM, Some(Protocol::TCP))?;
        tcp.set_mark(mark)?;
        // Connections of an earlier admission may still be known to the kernel; a listener is not
        // shared by this.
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
        udp.set_recv_buffer_size(DATAGRAM_QUEUE_BYTES)?;
        // Each datagram comes with the destination the guest named.
        if address.is_ipv6() {
            udp.set_only_v6(true)?;
            udp.set_ip_transparent_v6(true)?;
            let named = nix::sys::socket::sockopt::Ipv6OrigDstAddr;
            nix::sys::socket::setsockopt(&udp, named, &true)?;
        } else {
            udp.set_ip_transparent_v4(true)?;
            let named = nix::sys::socket::sockopt::Ipv4OrigDstAddr;
            nix::sys::socket::setsockopt(&udp, named, &true)?;
        }
        udp.bind(&(*address).into())?;
        udp.set_nonblocking(true)?;
        listeners.udp.push(udp.into());
        let echo = echo_listener(address.ip(), interface, solicited)?;
        listeners.echo.push(echo);
    }
    Ok(listeners)
}

/// The socket filter program that takes an echo request to any address but `listener`, whose own
/// pings the hub answers, and a router solicitation with `solicited`.
#[cfg(target_os = "linux")]
fn echo_requests(listener: IpAddr, solicited: bool) -> Vec<socket2::SockFilter> {
    use socket2::SockFilter;
    const LOAD_BYTE: u16 = 0x30;
    const LOAD_BYTE_PAST_HEADER: u16 = 0x50;
    const LOAD_HEADER_LENGTH: u16 = 0xb1;
    const LOAD_WORD: u16 = 0x20;
    const JUMP_IF_EQUAL: u16 = 0x15;
    const RETURN: u16 = 0x06;
    /// Where a load counts from the packet's IP header (`SKF_NET_OFF`).
    const FROM_HEADER: u32 = 0xfff0_0000;
    let step = |code, then, otherwise, value| SockFilter::new(code, then, otherwise, value);
    let end = [step(RETURN, 0, 0, u32::MAX), step(RETURN, 0, 0, 0)];
    let mut program = match listener {
        // The packet begins with its IP header.
        IpAddr::V4(listener) => vec![
            step(LOAD_HEADER_LENGTH, 0, 0, 0),
            step(LOAD_BYTE_PAST_HEADER, 0, 0, 0),
            step(JUMP_IF_EQUAL, 0, 3, 8),
            step(LOAD_WORD, 0, 0, 16),
            step(JUMP_IF_EQUAL, 1, 0, u32::from(listener)),
        ],
        // The packet begins with its ICMPv6 message.
        IpAddr::V6(listener) => {
            let bits = u128::from(listener);
            let word = |at: u32| ((bits >> (96 - 32 * at)) & 0xffff_ffff) as u32;
            let load = |at: u32| step(LOAD_WORD, 0, 0, FROM_HEADER + 24 + 4 * at);
            let solicitation = u32::from(crate::advert::SOLICITATION);
            vec![
                step(LOAD_BYTE, 0, 0, 0),
                step(
                    JUMP_IF_EQUAL,
                    if solicited { 9 } else { 10 },
                    0,
                    solicitation,
                ),
                step(JUMP_IF_EQUAL, 0, 9, 128),
                load(0),
                step(JUMP_IF_EQUAL, 0, 6, word(0)),
                load(1),
                step(JUMP_IF_EQUAL, 0, 4, word(1)),
                load(2),
                step(JUMP_IF_EQUAL, 0, 2, word(2)),
                load(3),
                step(JUMP_IF_EQUAL, 1, 0, word(3)),
            ]
        }
    };
    program.extend(end);
    program
}

/// A raw socket that takes the echo requests of the guest on `interface`, of the family of
/// `listener`, with the destination it named, and its router solicitations with `solicited`. The
/// kernel looks at the interface before it makes a
/// copy of a packet, so no guest's pings cost another's worker anything.
#[cfg(target_os = "linux")]
fn echo_listener(
    listener: IpAddr,
    interface: &str,
    solicited: bool,
) -> io::Result<std::net::UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let (domain, protocol) = match listener {
        IpAddr::V4(_) => (Domain::IPV4, Protocol::ICMPV4),
        IpAddr::V6(_) => (Domain::IPV6, Protocol::ICMPV6),
    };
    let socket = Socket::new(domain, Type::RAW, Some(protocol))?;
    socket.attach_filter(&echo_requests(listener, solicited))?;
    socket.set_recv_buffer_size(PING_QUEUE_BYTES)?;
    socket.bind_device(Some(interface.as_bytes()))?;
    if listener.is_ipv6() {
        let destination = nix::sys::socket::sockopt::Ipv6RecvPacketInfo;
        nix::sys::socket::setsockopt(&socket, destination, &true)?;
        socket.set_recv_hoplimit_v6(true)?;
        if solicited {
            let index = nix::net::if_::if_nametoindex(interface)?;
            socket.join_multicast_v6(&crate::advert::ALL_ROUTERS, index)?;
        }
    }
    socket.set_nonblocking(true)?;
    // It took everything from its first moment to its filter and its interface.
    let mut taken = [std::mem::MaybeUninit::uninit(); 1];
    while socket.recv(&mut taken).is_ok() {}
    Ok(socket.into())
}

/// Binds listeners of the hub: only Linux has one.
#[cfg(not(target_os = "linux"))]
pub fn listeners(
    _addresses: &[SocketAddr],
    _interface: &str,
    _mark: u32,
    _solicited: bool,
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

/// An echo request of a guest as a raw socket of the hub received it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EchoPacket {
    /// The guest, as the hub translated it.
    pub guest: IpAddr,
    /// The destination the guest named.
    pub destination: IpAddr,
    /// Its hop limit.
    pub hops: u8,
    /// Where its ICMP message is in the buffer.
    pub message: Range<usize>,
}

/// The control buffer that an echo request's destination and hop limit are received into, reused
/// across receives.
#[cfg(target_os = "linux")]
pub fn echo_control() -> Vec<u8> {
    nix::cmsg_space!(nix::libc::in6_pktinfo, nix::libc::c_int)
}

/// No control buffer off Linux.
#[cfg(not(target_os = "linux"))]
pub fn echo_control() -> Vec<u8> {
    Vec::new()
}

/// Receives one echo request into `buffer` without waiting. One that is truncated or names no
/// destination is refused as invalid data.
#[cfg(target_os = "linux")]
pub fn receive_echo(
    socket: std::os::fd::BorrowedFd<'_>,
    buffer: &mut [u8],
    control: &mut [u8],
) -> io::Result<EchoPacket> {
    use std::os::fd::AsRawFd;

    use nix::sys::socket::{ControlMessageOwned, MsgFlags, SockaddrStorage};
    let invalid = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what.to_owned());
    let mut iov = [io::IoSliceMut::new(&mut *buffer)];
    let received = nix::sys::socket::recvmsg::<SockaddrStorage>(
        socket.as_raw_fd(),
        &mut iov,
        Some(control),
        MsgFlags::MSG_DONTWAIT,
    )
    .map_err(io::Error::from)?;
    if received
        .flags
        .intersects(MsgFlags::MSG_TRUNC | MsgFlags::MSG_CTRUNC)
    {
        return Err(invalid("a truncated echo request"));
    }
    let length = received.bytes;
    let sender = received.address.as_ref();
    let sender = sender.and_then(|sender| sender.as_sockaddr_in6().map(|v6| v6.ip()));
    let (mut destination, mut hops) = (None, None);
    for control in received.cmsgs().map_err(io::Error::from)? {
        match control {
            ControlMessageOwned::Ipv6PacketInfo(named) => {
                destination = Some(IpAddr::from(named.ipi6_addr.s6_addr));
            }
            ControlMessageOwned::Ipv6HopLimit(limit) => hops = u8::try_from(limit).ok(),
            _ => {}
        }
    }
    let Some(guest) = sender else {
        let parts = crate::icmp::parts_of_v4(&buffer[..length]);
        let (guest, destination, hops, message) =
            parts.ok_or_else(|| invalid("an echo request in no whole packet"))?;
        return Ok(EchoPacket {
            guest,
            destination,
            hops,
            message,
        });
    };
    Ok(EchoPacket {
        guest: IpAddr::V6(guest),
        destination: destination.ok_or_else(|| invalid("an echo request to nowhere"))?,
        hops: hops.ok_or_else(|| invalid("an echo request with no hop limit"))?,
        message: 0..length,
    })
}

/// Receives an echo request: only Linux has the socket.
#[cfg(not(target_os = "linux"))]
pub fn receive_echo(
    _socket: std::os::fd::BorrowedFd<'_>,
    _buffer: &mut [u8],
    _control: &mut [u8],
) -> io::Result<EchoPacket> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "interception needs Linux",
    ))
}

/// A ping socket of the calling thread's namespace, connected to `destination`, marked with `mark`.
/// The kernel gives it an identifier that no other has, puts it on each request and hands it the
/// replies that carry it. Refused as permission where `net.ipv4.ping_group_range` leaves the
/// process's groups out.
#[cfg(target_os = "linux")]
pub fn ping_socket(destination: IpAddr, mark: u32) -> io::Result<std::net::UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let (domain, protocol) = match destination {
        IpAddr::V4(_) => (Domain::IPV4, Protocol::ICMPV4),
        IpAddr::V6(_) => (Domain::IPV6, Protocol::ICMPV6),
    };
    let socket = Socket::new(domain, Type::DGRAM, Some(protocol))?;
    socket.set_mark(mark)?;
    socket.set_recv_buffer_size(PING_QUEUE_BYTES)?;
    socket.set_nonblocking(true)?;
    // The errors its requests meet are queued for the session to forward.
    if destination.is_ipv6() {
        nix::sys::socket::setsockopt(&socket, nix::sys::socket::sockopt::Ipv6RecvErr, &true)?;
    } else {
        nix::sys::socket::setsockopt(&socket, nix::sys::socket::sockopt::Ipv4RecvErr, &true)?;
    }
    socket.connect(&SocketAddr::new(destination, 0).into())?;
    Ok(socket.into())
}

/// A ping socket: only Linux marks one.
#[cfg(not(target_os = "linux"))]
pub fn ping_socket(_destination: IpAddr, _mark: u32) -> io::Result<std::net::UdpSocket> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "a marked socket needs Linux",
    ))
}

/// Gives what `socket` sends to `destination` the hop limit `hops`.
pub fn set_hops(
    socket: std::os::fd::BorrowedFd<'_>,
    destination: IpAddr,
    hops: u8,
) -> io::Result<()> {
    match destination {
        IpAddr::V4(_) => rustix::net::sockopt::set_ip_ttl(socket, u32::from(hops))?,
        IpAddr::V6(_) => rustix::net::sockopt::set_ipv6_unicast_hops(socket, Some(hops))?,
    }
    Ok(())
}

/// A socket in the calling thread's namespace whose answers reach the guest as from `source` (the
/// address and port the guest named): transparent, marked with `mark`, bound to `source`,
/// unconnected.
#[cfg(target_os = "linux")]
pub fn reply_socket(source: SocketAddr, mark: u32) -> io::Result<std::net::UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
    let domain = Domain::for_address(source);
    let socket = Socket::new(domain, Type::DGRAM, Some(Protocol::UDP))?;
    socket.set_mark(mark)?;
    // Many guests name one server.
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
}

/// A reply socket of the hub: only Linux has one.
#[cfg(not(target_os = "linux"))]
pub fn reply_socket(_source: SocketAddr, _mark: u32) -> io::Result<std::net::UdpSocket> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "interception needs Linux",
    ))
}

/// Takes a UDP port of the host that no other socket has, and holds it: a socket that takes no
/// datagram, whose port sockets of [`udp_on`] share.
#[cfg(target_os = "linux")]
pub fn port_lease(v6: bool) -> io::Result<std::net::UdpSocket> {
    use socket2::{Domain, Protocol, Socket, Type};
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
    /// The first bytes the packet carried behind its UDP header, or of its ICMP message.
    pub head: [u8; 8],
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
        let mut errors = Vec::with_capacity(1);
        for control in message.cmsgs().map_err(io::Error::from)? {
            let error = match control {
                ControlMessageOwned::Ipv4RecvErr(error, _)
                | ControlMessageOwned::Ipv6RecvErr(error, _) => error,
                _ => continue,
            };
            if error.ee_origin == ICMP || error.ee_origin == ICMP6 {
                errors.push(error);
            }
        }
        if let Some(error) = errors.first() {
            let mut head = [0; 8];
            head.copy_from_slice(&payload[..8]);
            return Ok(Some(IcmpError {
                kind: error.ee_type,
                code: error.ee_code,
                info: error.ee_info,
                head,
            }));
        }
        // An error of another origin (a local one): the next.
    }
}

/// An upstream socket's error queue: only Linux keeps one.
#[cfg(not(target_os = "linux"))]
pub fn upstream_error(_socket: std::os::fd::BorrowedFd<'_>) -> io::Result<Option<IcmpError>> {
    Ok(None)
}

/// A raw ICMP (ICMPv6 for an IPv6 `source`) socket in the calling thread's namespace that sends to
/// `guest` as from `source`: transparent, marked with `mark`, non-blocking. It takes nothing, and
/// the kernel copies nothing for it but what `guest` sends to `source`.
#[cfg(target_os = "linux")]
pub fn icmp_socket(source: IpAddr, guest: IpAddr, mark: u32) -> io::Result<OwnedFd> {
    use socket2::{Domain, Protocol, Socket, Type};
    let (domain, protocol) = if source.is_ipv6() {
        (Domain::IPV6, Protocol::ICMPV6)
    } else {
        (Domain::IPV4, Protocol::ICMPV4)
    };
    let socket = Socket::new(domain, Type::RAW, Some(protocol))?;
    socket.attach_filter(DROP_ALL)?;
    socket.set_mark(mark)?;
    socket.set_recv_buffer_size(0)?;
    if source.is_ipv6() {
        socket.set_ip_transparent_v6(true)?;
    } else {
        socket.set_ip_transparent_v4(true)?;
    }
    socket.bind(&SocketAddr::new(source, 0).into())?;
    socket.connect(&SocketAddr::new(guest, 0).into())?;
    socket.set_nonblocking(true)?;
    Ok(socket.into())
}

/// An ICMP socket of the hub: only Linux has one.
#[cfg(not(target_os = "linux"))]
pub fn icmp_socket(_source: IpAddr, _guest: IpAddr, _mark: u32) -> io::Result<OwnedFd> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "interception needs Linux",
    ))
}

/// Sends the router advertisement `message` out of `interface` of the calling thread's namespace, as
/// from the gateway to every node of the link.
#[cfg(target_os = "linux")]
pub fn advertise(interface: &str, message: &[u8]) -> io::Result<()> {
    use socket2::{Domain, Protocol, Socket, Type};
    let socket = Socket::new(Domain::IPV6, Type::RAW, Some(Protocol::ICMPV6))?;
    socket.attach_filter(DROP_ALL)?;
    socket.set_recv_buffer_size(0)?;
    socket.set_ip_transparent_v6(true)?;
    socket.bind_device(Some(interface.as_bytes()))?;
    socket.set_multicast_hops_v6(u32::from(crate::advert::HOPS))?;
    socket.set_multicast_loop_v6(false)?;
    socket.bind(&SocketAddr::new(crate::advert::GATEWAY.into(), 0).into())?;
    socket.set_nonblocking(true)?;
    send_icmp(&socket.into(), message, crate::advert::ALL_NODES.into())
}

/// Sends a router advertisement: only Linux has the socket.
#[cfg(not(target_os = "linux"))]
pub fn advertise(_interface: &str, _message: &[u8]) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "interception needs Linux",
    ))
}

/// Sends the ICMP message `message` to `to` over `socket`, whole.
#[cfg(target_os = "linux")]
pub fn send_icmp(socket: &OwnedFd, message: &[u8], to: IpAddr) -> io::Result<()> {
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
pub fn send_icmp(_socket: &OwnedFd, _message: &[u8], _to: IpAddr) -> io::Result<()> {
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

/// The datagrams that the kernel dropped because the queue of `socket` was full, since it was made.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
pub fn dropped(socket: std::os::fd::BorrowedFd<'_>) -> u32 {
    use nix::libc;
    use std::os::fd::AsRawFd;
    /// The words of `SO_MEMINFO`, and the place of the drops among them.
    const WORDS: usize = 9;
    const DROPS: usize = 8;
    let mut words = [0u32; WORDS];
    let mut length = std::mem::size_of_val(&words) as libc::socklen_t;
    // SAFETY: the descriptor is open for the call, which writes at most `length` bytes at the
    // address, the size of the array there.
    let read = unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_MEMINFO,
            words.as_mut_ptr().cast(),
            &mut length,
        )
    };
    if read == 0 { words[DROPS] } else { 0 }
}

/// The datagrams dropped at a full queue: only Linux is asked.
#[cfg(not(target_os = "linux"))]
pub fn dropped(_socket: std::os::fd::BorrowedFd<'_>) -> u32 {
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
        if let Some(source) = dial.source() {
            socket.bind((source, 0).into())?;
        }
        let descriptor = std::os::fd::AsFd::as_fd(&socket).try_clone_to_owned()?;
        let dialing = dial.hold(Some(descriptor), mark);
        let stream = socket.connect(destination).await?;
        stream.set_nodelay(true)?;
        dialing.connected();
        Ok(stream)
    }

    fn holds(&self, address: IpAddr) -> bool {
        node_holds(address)
    }
}

/// Whether the node holds `address`: a datagram socket binds it, with neither `IP_FREEBIND` nor
/// `IP_TRANSPARENT`, so only an address of the node's own binds. Any answer but "not
/// available" counts as held. Valid only where `ip_nonlocal_bind` is off, which the network
/// process checks at its start.
#[cfg(target_os = "linux")]
pub fn node_holds(address: IpAddr) -> bool {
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
pub fn node_holds(_address: IpAddr) -> bool {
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
