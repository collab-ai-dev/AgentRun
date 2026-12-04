//! The kernel side of interception, Linux only: listeners bound inside the hub, each socket
//! marked with the admission's mark before it binds, the pre-NAT destination of an accepted
//! flow, and upstream sockets that carry the mark and connect from the host namespace. Every
//! other platform refuses these as unsupported, so the judgment code builds and tests anywhere.

use std::io;
use std::net::SocketAddr;
use std::os::fd::OwnedFd;

use tokio::net::TcpStream;

use crate::flow::Upstream;

/// The socket buffer option of a proxied connection: 16 KiB, which the kernel doubles to a
/// 32 KiB queue, four queues a flow.
pub const SOCKET_BUFFER_BYTES: usize = 16 * 1024;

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
                tcp.bind(&(*address).into())?;
                tcp.listen(1_024)?;
                tcp.set_nonblocking(true)?;
                listeners.tcp.push(tcp.into());

                let udp = Socket::new(domain, Type::DGRAM, Some(Protocol::UDP))?;
                udp.set_mark(mark)?;
                udp.set_reuse_address(true)?;
                if address.is_ipv6() {
                    udp.set_only_v6(true)?;
                    udp.set_ip_transparent_v6(true)?;
                } else {
                    udp.set_ip_transparent_v4(true)?;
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

    fn descriptor(stream: &TcpStream) -> Option<OwnedFd> {
        descriptor_of(stream)
    }

    async fn connect(&self, destination: SocketAddr, mark: u32) -> io::Result<TcpStream> {
        let socket = marked_socket(destination, mark)?;
        let stream = socket.connect(destination).await?;
        stream.set_nodelay(true)?;
        Ok(stream)
    }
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
    socket.set_send_buffer_size(SOCKET_BUFFER_BYTES)?;
    socket.set_recv_buffer_size(SOCKET_BUFFER_BYTES)?;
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
