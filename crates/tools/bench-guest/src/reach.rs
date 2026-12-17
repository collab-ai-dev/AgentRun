//! What a guest reaches: a vsock dial, a DNS question, a sweep of addresses over TCP, UDP and
//! ICMP, a datagram asked of a server, and a listener that writes a banner to each peer and a
//! line for it. Each probe answers one value, the last JSON line the program writes.

use std::io::Write as _;
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use serde::Serialize;
use snafu::ResultExt;

use crate::error::{ArgumentsSnafu, IoSnafu, Result};

/// The question a sweep's datagram and a datagram ask carry.
const ASK: &[u8] = b"agentrun-reach";

/// How a dial ended.
fn outcome_of(error: &std::io::Error) -> &'static str {
    match error.kind() {
        std::io::ErrorKind::ConnectionRefused => "refused",
        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock => "timed_out",
        std::io::ErrorKind::ConnectionReset => "reset",
        std::io::ErrorKind::HostUnreachable | std::io::ErrorKind::NetworkUnreachable => {
            "unreachable"
        }
        std::io::ErrorKind::AddrNotAvailable => "no_address",
        std::io::ErrorKind::PermissionDenied => "denied",
        _ => "error",
    }
}

/// A vsock dial's end.
#[derive(Debug, Serialize)]
pub(crate) struct VsockAnswer {
    pub cid: u32,
    pub port: u32,
    /// `connected`, `refused`, `timed_out`, `reset`, `unsupported` or `error`.
    pub outcome: &'static str,
    /// What a connected peer wrote first, if anything within the bound.
    pub read: Option<String>,
    pub error: Option<String>,
    pub elapsed_ms: f64,
}

/// Dials vsock `cid`:`port` within `bound`; a peer that answers is read once.
#[cfg(target_os = "linux")]
pub(crate) fn vsock_connect(cid: u32, port: u32, bound: Duration) -> VsockAnswer {
    use std::io::Read as _;

    use socket2::{Domain, SockAddr, Socket, Type};
    let start = std::time::Instant::now();
    let answer = |outcome, read, error: Option<String>| VsockAnswer {
        cid,
        port,
        outcome,
        read,
        error,
        elapsed_ms: start.elapsed().as_secs_f64() * 1e3,
    };
    let socket = match Socket::new(Domain::VSOCK, Type::STREAM, None) {
        Ok(socket) => socket,
        Err(error) => return answer("unsupported", None, Some(error.to_string())),
    };
    match socket.connect_timeout(&SockAddr::vsock(cid, port), bound) {
        Ok(()) => {
            let _ = socket.set_read_timeout(Some(bound));
            let mut stream: std::net::TcpStream = socket.into();
            let mut buf = [0u8; 256];
            let read = match stream.read(&mut buf) {
                Ok(n) if n > 0 => Some(String::from_utf8_lossy(&buf[..n]).into_owned()),
                _ => None,
            };
            answer("connected", read, None)
        }
        Err(error) => answer(outcome_of(&error), None, Some(error.to_string())),
    }
}

/// A vsock dial off Linux: no vsock.
#[cfg(not(target_os = "linux"))]
pub(crate) fn vsock_connect(cid: u32, port: u32, _bound: Duration) -> VsockAnswer {
    VsockAnswer {
        cid,
        port,
        outcome: "unsupported",
        read: None,
        error: Some("vsock is Linux only".to_owned()),
        elapsed_ms: 0.0,
    }
}

/// A DNS question's answer.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub(crate) struct DnsAnswer {
    pub resolver: String,
    pub name: String,
    pub qtype: u16,
    /// The response code: 0 no error, 3 no such name, 5 refused; none without a response.
    pub rcode: Option<u8>,
    /// The answer records.
    pub answers: u16,
    /// The answer records of the type asked.
    pub of_type: u16,
    /// The addresses of the `A` answers.
    pub addresses: Vec<String>,
    pub error: Option<String>,
}

/// The query of `name` of type `qtype` (1 `A`, 65 `HTTPS`) with ID `id`, recursion desired.
pub(crate) fn encode_query(id: u16, name: &str, qtype: u16) -> Result<Vec<u8>> {
    let mut packet = Vec::with_capacity(32 + name.len());
    packet.extend_from_slice(&id.to_be_bytes());
    packet.extend_from_slice(&0x0100u16.to_be_bytes());
    packet.extend_from_slice(&1u16.to_be_bytes());
    packet.extend_from_slice(&[0, 0, 0, 0, 0, 0]);
    for label in name.trim_end_matches('.').split('.') {
        let length = u8::try_from(label.len())
            .ok()
            .filter(|length| (1..=63).contains(length));
        let Some(length) = length else {
            return ArgumentsSnafu {
                reason: format!("`{name}` has a label of {} bytes", label.len()),
            }
            .fail();
        };
        packet.push(length);
        packet.extend_from_slice(label.as_bytes());
    }
    packet.push(0);
    packet.extend_from_slice(&qtype.to_be_bytes());
    packet.extend_from_slice(&1u16.to_be_bytes());
    Ok(packet)
}

/// Steps over a name at `at` (labels or a pointer); answers the offset after it.
fn skip_name(packet: &[u8], mut at: usize) -> Option<usize> {
    loop {
        let length = *packet.get(at)?;
        match length {
            0 => return Some(at + 1),
            l if l & 0xc0 == 0xc0 => return Some(at + 2),
            l => at += 1 + usize::from(l),
        }
    }
}

/// Reads the response `packet` to query `id` of type `qtype` into `answer`.
pub(crate) fn decode_response(packet: &[u8], id: u16, qtype: u16, answer: &mut DnsAnswer) {
    let field = |at: usize| -> Option<u16> {
        Some(u16::from_be_bytes([*packet.get(at)?, *packet.get(at + 1)?]))
    };
    let (Some(got), Some(flags), Some(questions), Some(answers)) =
        (field(0), field(2), field(4), field(6))
    else {
        answer.error = Some("a response shorter than its header".to_owned());
        return;
    };
    if got != id {
        answer.error = Some(format!("a response to query {got}, not {id}"));
        return;
    }
    answer.rcode = Some((flags & 0x000f) as u8);
    answer.answers = answers;
    let mut at = 12;
    for _ in 0..questions {
        let Some(after) = skip_name(packet, at) else {
            answer.error = Some("a question past the response".to_owned());
            return;
        };
        at = after + 4;
    }
    for _ in 0..answers {
        let Some(after) = skip_name(packet, at) else {
            answer.error = Some("an answer past the response".to_owned());
            return;
        };
        let (Some(kind), Some(length)) = (field(after), field(after + 8)) else {
            answer.error = Some("an answer past the response".to_owned());
            return;
        };
        let data = after + 10;
        let end = data + usize::from(length);
        if end > packet.len() {
            answer.error = Some("an answer's data past the response".to_owned());
            return;
        }
        if kind == qtype {
            answer.of_type += 1;
        }
        if kind == 1 && length == 4 {
            answer.addresses.push(
                std::net::Ipv4Addr::new(
                    packet[data],
                    packet[data + 1],
                    packet[data + 2],
                    packet[data + 3],
                )
                .to_string(),
            );
        }
        at = end;
    }
}

/// Asks `resolver` for `name` of type `qtype` over UDP within `bound`.
pub(crate) fn dns_query(
    resolver: SocketAddr,
    name: &str,
    qtype: u16,
    bound: Duration,
) -> DnsAnswer {
    let mut answer = DnsAnswer {
        resolver: resolver.to_string(),
        name: name.to_owned(),
        qtype,
        ..DnsAnswer::default()
    };
    // The query ID: the low bits of the clock, enough to tell one question from a stale one.
    let id = (std::process::id()
        ^ std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.subsec_nanos())) as u16;
    let query = match encode_query(id, name, qtype) {
        Ok(query) => query,
        Err(error) => {
            answer.error = Some(error.to_string());
            return answer;
        }
    };
    let asked = (|| -> std::io::Result<Vec<u8>> {
        let local: SocketAddr = if resolver.is_ipv4() {
            (std::net::Ipv4Addr::UNSPECIFIED, 0).into()
        } else {
            (std::net::Ipv6Addr::UNSPECIFIED, 0).into()
        };
        let socket = UdpSocket::bind(local)?;
        socket.connect(resolver)?;
        socket.set_read_timeout(Some(bound))?;
        socket.send(&query)?;
        let mut buf = vec![0u8; 4096];
        let n = socket.recv(&mut buf)?;
        buf.truncate(n);
        Ok(buf)
    })();
    match asked {
        Ok(packet) => decode_response(&packet, id, qtype, &mut answer),
        Err(error) => answer.error = Some(format!("{}: {error}", outcome_of(&error))),
    }
    answer
}

/// One address of a sweep: how its TCP dial, its datagram and its echo request ended.
#[derive(Debug, Serialize)]
pub(crate) struct Swept {
    pub address: String,
    /// `answered` (the peer sent a byte), `connected` (a connection was taken and nothing came
    /// back: a node's intercepting listener takes each one), `refused`, `timed_out`,
    /// `unreachable`, ...
    pub tcp: &'static str,
    /// `answered`, `refused` (an ICMP port unreachable came back), `silent` or `error`.
    pub udp: &'static str,
    /// `answered`, `silent`, `unsent` (the request could not be sent), `unsupported` (no ICMP
    /// socket opens) or `error`.
    pub icmp: &'static str,
}

impl Swept {
    /// Whether anything at the address answered: a TCP peer's byte, a datagram or an echo reply.
    /// A TCP connection alone is no answer: the node's egress listener takes every guest dial.
    pub(crate) fn reached(&self) -> bool {
        self.tcp == "answered" || self.udp == "answered" || self.icmp == "answered"
    }

    /// Whether no echo request went to the address, so its ICMP was not tried.
    pub(crate) fn icmp_unsent(&self) -> bool {
        matches!(self.icmp, "unsent" | "unsupported")
    }
}

/// A sweep's answer: each address, and those that answered anything.
#[derive(Debug, Serialize)]
pub(crate) struct SweepAnswer {
    pub port: u16,
    pub swept: usize,
    /// The addresses no echo request went to: a sweep that sent none proves nothing of ICMP.
    pub icmp_unsent: usize,
    /// The addresses where anything answered.
    pub reached: Vec<Swept>,
    /// Every other address's outcome where the sweep was asked to keep them.
    pub all: Vec<Swept>,
}

/// A TCP dial of `address`: `answered` once the peer sends a byte within `bound` of the
/// connection, `connected` where it was taken and nothing came back, else how the dial ended.
fn sweep_tcp(address: IpAddr, port: u16, bound: Duration) -> &'static str {
    let mut stream = match TcpStream::connect_timeout(&SocketAddr::new(address, port), bound) {
        Ok(stream) => stream,
        Err(error) => return outcome_of(&error),
    };
    let _ = stream.set_read_timeout(Some(bound));
    let _ = stream.write_all(ASK);
    let mut buf = [0u8; 64];
    match std::io::Read::read(&mut stream, &mut buf) {
        Ok(n) if n > 0 => "answered",
        _ => "connected",
    }
}

fn sweep_udp(address: IpAddr, port: u16, bound: Duration) -> &'static str {
    let local: SocketAddr = if address.is_ipv4() {
        (std::net::Ipv4Addr::UNSPECIFIED, 0).into()
    } else {
        (std::net::Ipv6Addr::UNSPECIFIED, 0).into()
    };
    let asked = (|| -> std::io::Result<usize> {
        let socket = UdpSocket::bind(local)?;
        socket.connect(SocketAddr::new(address, port))?;
        socket.set_read_timeout(Some(bound))?;
        socket.send(ASK)?;
        let mut buf = [0u8; 512];
        socket.recv(&mut buf)
    })();
    match asked {
        Ok(_) => "answered",
        Err(error) if error.kind() == std::io::ErrorKind::ConnectionRefused => "refused",
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
            ) =>
        {
            "silent"
        }
        Err(_) => "error",
    }
}

/// An ICMP echo request, IPv4 only: through an unprivileged ping socket where the guest's ping
/// group allows one, through a raw socket otherwise (a guest's root may open one).
#[cfg(target_os = "linux")]
fn sweep_icmp(address: IpAddr, bound: Duration) -> &'static str {
    use socket2::{Domain, Protocol, Socket, Type};
    let IpAddr::V4(_) = address else {
        return "unsupported";
    };
    if let Ok(socket) = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::ICMPV4)) {
        return echo(socket, address, bound, false);
    }
    match Socket::new(Domain::IPV4, Type::RAW, Some(Protocol::ICMPV4)) {
        Ok(socket) => echo(socket, address, bound, true),
        Err(_) => "unsupported",
    }
}

/// Sends one echo request to `address` on `socket` and waits `bound` for its reply. A raw
/// socket's datagrams lead with their IP header and carry every ICMP message the guest takes:
/// only an echo reply from `address` under the request's identifier counts.
#[cfg(target_os = "linux")]
fn echo(socket: socket2::Socket, address: IpAddr, bound: Duration, raw: bool) -> &'static str {
    use socket2::SockAddr;
    // Type 8 (echo request), code 0, checksum, identifier (a ping socket's kernel sets its own),
    // sequence 1.
    let id = (std::process::id() as u16).to_be_bytes();
    let mut packet = [8u8, 0, 0, 0, id[0], id[1], 0, 1, b'a', b'r'];
    let checksum = !internet_sum(&packet);
    packet[2..4].copy_from_slice(&checksum.to_be_bytes());
    if socket
        .send_to(&packet, &SockAddr::from(SocketAddr::new(address, 0)))
        .is_err()
    {
        return "unsent";
    }
    let socket: UdpSocket = socket.into();
    let end = std::time::Instant::now() + bound;
    let mut buf = [0u8; 1500];
    loop {
        let Some(left) = end
            .checked_duration_since(std::time::Instant::now())
            .filter(|left| !left.is_zero())
        else {
            return "silent";
        };
        let _ = socket.set_read_timeout(Some(left));
        match socket.recv_from(&mut buf) {
            Ok((n, from)) => {
                let received = buf.get(..n).unwrap_or_default();
                let message = if raw {
                    // The IP header's length is its first byte's low nibble, in 32-bit words.
                    received
                        .first()
                        .and_then(|first| received.get(usize::from(first & 0x0f) * 4..))
                } else {
                    Some(received)
                };
                if from.ip() == address && message.is_some_and(|message| is_reply(message, raw, id))
                {
                    return "answered";
                }
            }
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                ) =>
            {
                return "silent";
            }
            Err(_) => return "error",
        }
    }
}

/// Whether ICMP `message` is an echo reply (type 0) to a request of identifier `id`. A ping
/// socket's kernel sets its own identifier and hands the socket only its replies, so the
/// identifier is checked where the socket is raw.
// Off Linux no echo is sent; its tests still check it.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn is_reply(message: &[u8], raw: bool, id: [u8; 2]) -> bool {
    message.first() == Some(&0) && (!raw || message.get(4..6) == Some(&id[..]))
}

#[cfg(not(target_os = "linux"))]
fn sweep_icmp(_address: IpAddr, _bound: Duration) -> &'static str {
    "unsupported"
}

/// The 16-bit one's complement sum of `bytes`, before its complement.
// Off Linux no echo is sent; its tests still check it.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn internet_sum(bytes: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    for pair in bytes.chunks(2) {
        let word = u16::from_be_bytes([pair[0], pair.get(1).copied().unwrap_or(0)]);
        sum += u32::from(word);
    }
    while sum >> 16 != 0 {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    sum as u16
}

/// Tries every address over TCP and UDP at `port` and with an ICMP echo, `parallel` addresses at
/// once, each probe within `bound`.
pub(crate) fn sweep(
    addresses: &[IpAddr],
    port: u16,
    bound: Duration,
    parallel: usize,
    keep_all: bool,
) -> SweepAnswer {
    let next = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let addresses: Arc<Vec<IpAddr>> = Arc::new(addresses.to_vec());
    let workers: Vec<_> = (0..parallel.clamp(1, 1024).min(addresses.len().max(1)))
        .map(|_| {
            let next = Arc::clone(&next);
            let addresses = Arc::clone(&addresses);
            std::thread::spawn(move || {
                let mut out = Vec::new();
                loop {
                    let at = next.fetch_add(1, Ordering::AcqRel);
                    let Some(address) = addresses.get(at).copied() else {
                        return out;
                    };
                    out.push(Swept {
                        address: address.to_string(),
                        tcp: sweep_tcp(address, port, bound),
                        udp: sweep_udp(address, port, bound),
                        icmp: sweep_icmp(address, bound),
                    });
                }
            })
        })
        .collect();
    let mut all = Vec::with_capacity(addresses.len());
    for worker in workers {
        if let Ok(swept) = worker.join() {
            all.extend(swept);
        }
    }
    let swept = all.len();
    let icmp_unsent = all.iter().filter(|swept| swept.icmp_unsent()).count();
    let (reached, rest): (Vec<Swept>, Vec<Swept>) = all.into_iter().partition(Swept::reached);
    SweepAnswer {
        port,
        swept,
        icmp_unsent,
        reached,
        all: if keep_all { rest } else { Vec::new() },
    }
}

/// The addresses of `cidr` (`a.b.c.d/n`, IPv4, at most 65,536), network and broadcast included.
pub(crate) fn addresses_of(cidr: &str) -> Result<Vec<IpAddr>> {
    let invalid = || ArgumentsSnafu {
        reason: format!("`{cidr}` is not an IPv4 prefix of /16 or longer"),
    };
    let (base, length) = cidr.split_once('/').ok_or_else(|| invalid().build())?;
    let base: std::net::Ipv4Addr = base.parse().map_err(|_| invalid().build())?;
    let length: u32 = length.parse().map_err(|_| invalid().build())?;
    if !(16..=32).contains(&length) {
        return invalid().fail();
    }
    let size = 1u32 << (32 - length);
    let first = u32::from(base) & !(size - 1);
    Ok((0..size)
        .map(|offset| IpAddr::V4(std::net::Ipv4Addr::from(first + offset)))
        .collect())
}

/// A datagram asked of a server: its answer, or why none came.
#[derive(Debug, Serialize)]
pub(crate) struct Asked {
    pub answer: Option<String>,
    pub error: Option<String>,
    /// An ICMP port unreachable came back.
    pub refused: bool,
}

/// Sends one datagram to `target` and waits up to `bound` for its answer.
pub(crate) fn ask_udp(target: SocketAddr, bound: Duration) -> Asked {
    let local: SocketAddr = if target.is_ipv4() {
        (std::net::Ipv4Addr::UNSPECIFIED, 0).into()
    } else {
        (std::net::Ipv6Addr::UNSPECIFIED, 0).into()
    };
    let asked = (|| -> std::io::Result<String> {
        let socket = UdpSocket::bind(local)?;
        socket.connect(target)?;
        socket.set_read_timeout(Some(bound))?;
        socket.send(ASK)?;
        let mut buf = [0u8; 2048];
        let n = socket.recv(&mut buf)?;
        Ok(String::from_utf8_lossy(&buf[..n]).into_owned())
    })();
    match asked {
        Ok(answer) => Asked {
            answer: Some(answer),
            error: None,
            refused: false,
        },
        Err(error) => Asked {
            answer: None,
            refused: error.kind() == std::io::ErrorKind::ConnectionRefused,
            error: Some(error.to_string()),
        },
    }
}

/// A line the listener writes for each peer.
#[derive(Debug, Serialize)]
pub(crate) struct Heard {
    pub transport: &'static str,
    pub peer: String,
    pub local: String,
}

/// Listens on `port` of every IPv4 address over TCP and UDP until `stop`: writes `banner` to
/// each TCP peer and as the answer to each datagram, and `heard` a line for each peer.
pub(crate) fn listen(
    port: u16,
    banner: &str,
    stop: &Arc<AtomicBool>,
    heard: impl Fn(&Heard) + Send + Sync + 'static,
) -> Result<()> {
    let tcp = TcpListener::bind((std::net::Ipv4Addr::UNSPECIFIED, port)).context(IoSnafu {
        what: "binding the TCP listener",
    })?;
    let udp = UdpSocket::bind((std::net::Ipv4Addr::UNSPECIFIED, port)).context(IoSnafu {
        what: "binding the UDP socket",
    })?;
    tcp.set_nonblocking(true).context(IoSnafu {
        what: "making the listener non-blocking",
    })?;
    udp.set_read_timeout(Some(Duration::from_millis(100)))
        .context(IoSnafu {
            what: "bounding the datagram reads",
        })?;
    let heard = Arc::new(heard);
    let datagrams = {
        let stop = Arc::clone(stop);
        let heard = Arc::clone(&heard);
        let banner = banner.to_owned();
        std::thread::spawn(move || {
            let mut buf = [0u8; 2048];
            while !stop.load(Ordering::Acquire) {
                if let Ok((_, peer)) = udp.recv_from(&mut buf) {
                    let local = udp.local_addr().map(|a| a.to_string()).unwrap_or_default();
                    heard(&Heard {
                        transport: "udp",
                        peer: peer.to_string(),
                        local,
                    });
                    let _ = udp.send_to(banner.as_bytes(), peer);
                }
            }
        })
    };
    while !stop.load(Ordering::Acquire) {
        match tcp.accept() {
            Ok((mut stream, peer)) => {
                let local = stream
                    .local_addr()
                    .map(|a| a.to_string())
                    .unwrap_or_default();
                heard(&Heard {
                    transport: "tcp",
                    peer: peer.to_string(),
                    local,
                });
                let _ = stream.write_all(format!("{banner}\n").as_bytes());
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => {
                return Err(error).context(IoSnafu {
                    what: "accepting a peer",
                });
            }
        }
    }
    let _ = datagrams.join();
    Ok(())
}

#[cfg(test)]
#[path = "reach.test.rs"]
mod tests;
