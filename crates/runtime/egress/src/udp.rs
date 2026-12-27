//! Guest UDP: the admission's transparent listener receives each datagram with its sender and
//! the destination the guest named; each (sender, destination) tuple is one session with a
//! mailbox of two datagrams. A session to port 53 is DNS, whatever address the guest asked:
//! each query is judged by its name and answered by the network's servers, at most two at a
//! time. Any other session is judged by its destination (the deny set, the node's own
//! addresses, then the policy by address) and relayed over a marked socket of the host
//! namespace, its answers sent back from the address the guest named. The upstream port a
//! session ends with cools for its destination before another session takes it, and the ICMP
//! errors its path answers go back to the guest, quoting the guest's datagram.

use std::collections::VecDeque;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::os::fd::{AsFd, OwnedFd};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use agentrun_network_policy::FlowTransport;
use ahash::AHashMap;
use parking_lot::Mutex;
use tokio::io::Interest;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::admission::{Admission, FlowPermit};
use crate::audit::AuditLog;
use crate::cache::Resolver;
use crate::flow::{DNS_PORT, FlowContext, Upstream};
use crate::judge::{Denial, Judge};
use crate::live::Proof;
use crate::metrics::{FlowDecision, FlowKind, count};
use crate::serve::MarkedDns;
use crate::settings::WorkerSettings;
use crate::sys::{self, IcmpError, MarkedUpstream};

/// The largest datagram a session takes.
pub const MAX_DATAGRAM: usize = 65_535;
/// The datagrams a session's mailbox holds.
pub const MAILBOX: usize = 2;
/// The DNS queries one session answers at once.
pub const DNS_QUERIES: usize = 2;
/// The upstream sockets a session makes before it finds a port that does not cool for its
/// destination.
pub const PORT_TRIES: usize = 8;

/// The one buffer datagrams are received into: a datagram is held at its own length from there on,
/// so a session that waits holds no buffer of the largest datagram.
pub struct Scratch(Mutex<Box<[u8]>>);

impl Default for Scratch {
    fn default() -> Self {
        Scratch(Mutex::new(vec![0; MAX_DATAGRAM].into_boxed_slice()))
    }
}

impl std::fmt::Debug for Scratch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Scratch")
    }
}

impl Scratch {
    /// The bytes `receive` leaves in the buffer, whose length `length` tells of its answer.
    fn receive<T, E>(
        &self,
        receive: impl FnOnce(&mut [u8]) -> Result<T, E>,
        length: impl FnOnce(&T) -> usize,
    ) -> Result<(T, Vec<u8>), E> {
        let mut buffer = self.0.lock();
        let received = receive(&mut buffer)?;
        let bytes = buffer[..length(&received).min(MAX_DATAGRAM)].to_vec();
        Ok((received, bytes))
    }
}

/// An upstream port and the destination it cools for.
type CoolingPort = (u16, SocketAddr);

#[derive(Debug, Default)]
struct Cooling {
    /// Until when each port cools.
    until: AHashMap<CoolingPort, Instant>,
    /// The ends of sessions, the oldest first.
    order: VecDeque<(Instant, CoolingPort)>,
}

/// The upstream ports that cool, each for the destination its session ended with: one book a
/// worker. Every port cools for the same time, so the ports are free in the order in which their
/// sessions ended, and an end looks at those alone that have cooled.
#[derive(Debug, Default)]
pub struct PortBook {
    cooling: Mutex<Cooling>,
}

impl PortBook {
    /// Whether `port` still cools for `destination` at `now`.
    pub fn cooling(&self, port: u16, destination: SocketAddr, now: Instant) -> bool {
        self.cooling
            .lock()
            .until
            .get(&(port, destination))
            .is_some_and(|until| *until > now)
    }

    /// Records that a session of `port` to `destination` ended at `now`: the port cools for
    /// `delay`. The entries that cooled are forgotten.
    pub fn ended(&self, port: u16, destination: SocketAddr, now: Instant, delay: Duration) {
        let mut cooling = self.cooling.lock();
        let Cooling { until, order } = &mut *cooling;
        while let Some((_, tuple)) = order.pop_front_if(|(end, _)| *end <= now) {
            // A port that ended again meanwhile cools until its later end.
            if until.get(&tuple).is_some_and(|end| *end <= now) {
                until.remove(&tuple);
            }
        }
        let end = now + delay;
        until.insert((port, destination), end);
        order.push_back((end, (port, destination)));
    }

    /// The entries held.
    pub fn len(&self) -> usize {
        self.cooling.lock().until.len()
    }

    /// Whether none is.
    pub fn is_empty(&self) -> bool {
        self.cooling.lock().until.is_empty()
    }
}

/// An upstream socket to `destination` whose port does not cool for it, with that port. A
/// cooling port's socket stays open while the next is made, so the kernel offers another.
fn upstream_for(
    ports: &PortBook,
    destination: SocketAddr,
    mark: u32,
) -> std::io::Result<(std::net::UdpSocket, u16)> {
    let now = Instant::now();
    let mut passed = Vec::with_capacity(PORT_TRIES);
    for _ in 0..PORT_TRIES {
        let socket = sys::marked_udp_to(destination, mark)?;
        let port = socket.local_addr()?.port();
        if !ports.cooling(port, destination, now) {
            return Ok((socket, port));
        }
        passed.push(socket);
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AddrInUse,
        "every port offered cools for the destination",
    ))
}

/// Cools a session's upstream port however the session ends.
struct Ended {
    ports: Arc<PortBook>,
    port: u16,
    destination: SocketAddr,
    delay: Duration,
}

impl Drop for Ended {
    fn drop(&mut self) {
        self.ports
            .ended(self.port, self.destination, Instant::now(), self.delay);
    }
}

/// What forwards a session's ICMP errors to the guest: the raw socket made at the first.
struct Errors {
    hub: Arc<OwnedFd>,
    mark: u32,
    socket: Option<OwnedFd>,
}

impl Errors {
    /// Sends the guest each error `upstream`'s queue holds, quoting a datagram of `last` bytes
    /// of `tuple`.
    async fn forward(&mut self, upstream: &tokio::net::UdpSocket, tuple: Tuple, last: usize) {
        loop {
            let error = match sys::upstream_error(upstream.as_fd()) {
                Ok(Some(error)) => error,
                Ok(None) => return,
                Err(error) => {
                    tracing::debug!(%error, "an upstream error queue was not read");
                    return;
                }
            };
            if self.socket.is_none() {
                let hub = Arc::clone(&self.hub);
                let (source, mark) = (tuple.destination.ip(), self.mark);
                match tokio::task::spawn_blocking(move || {
                    sys::icmp_socket_in_hub(&hub, source, mark)
                })
                .await
                {
                    Ok(Ok(socket)) => self.socket = Some(socket),
                    Ok(Err(error)) => {
                        tracing::debug!(%error, "a guest UDP session has no ICMP socket");
                        return;
                    }
                    Err(_) => return,
                }
            }
            let Some(socket) = &self.socket else {
                return;
            };
            let message = icmp_message(error, tuple.peer, tuple.destination, last);
            if let Err(error) = sys::send_icmp(socket, &message, tuple.peer.ip()) {
                tracing::debug!(%error, "an ICMP error did not reach the guest");
            }
        }
    }
}

/// The ICMP message that carries `error` to the guest: its header, then the quote of the
/// guest's datagram from `peer` to `destination` (an IP and a UDP header for `payload` bytes,
/// none of them quoted). ICMPv4 is checksummed here; the kernel fills ICMPv6's.
pub fn icmp_message(
    error: IcmpError,
    peer: SocketAddr,
    destination: SocketAddr,
    payload: usize,
) -> Vec<u8> {
    let udp_length = u16::try_from(8 + payload).unwrap_or(u16::MAX);
    let mut udp = [0u8; 8];
    udp[0..2].copy_from_slice(&peer.port().to_be_bytes());
    udp[2..4].copy_from_slice(&destination.port().to_be_bytes());
    udp[4..6].copy_from_slice(&udp_length.to_be_bytes());
    match (peer.ip(), destination.ip()) {
        (IpAddr::V4(from), IpAddr::V4(to)) => {
            let mut message = Vec::with_capacity(8 + 20 + 8);
            message.extend_from_slice(&[error.kind, error.code, 0, 0, 0, 0]);
            message.extend_from_slice(&u16::try_from(error.info).unwrap_or(u16::MAX).to_be_bytes());
            let mut header = [0u8; 20];
            header[0] = 0x45;
            header[2..4].copy_from_slice(&udp_length.saturating_add(20).to_be_bytes());
            header[8] = 64;
            header[9] = 17;
            header[12..16].copy_from_slice(&from.octets());
            header[16..20].copy_from_slice(&to.octets());
            let sum = checksum(&header);
            header[10..12].copy_from_slice(&sum.to_be_bytes());
            message.extend_from_slice(&header);
            message.extend_from_slice(&udp);
            let sum = checksum(&message);
            message[2..4].copy_from_slice(&sum.to_be_bytes());
            message
        }
        (from, to) => {
            let mut message = Vec::with_capacity(8 + 40 + 8);
            message.extend_from_slice(&[error.kind, error.code, 0, 0]);
            message.extend_from_slice(&error.info.to_be_bytes());
            let mut header = [0u8; 40];
            header[0] = 0x60;
            header[4..6].copy_from_slice(&udp_length.to_be_bytes());
            header[6] = 17;
            header[7] = 64;
            header[8..24].copy_from_slice(&v6_of(from).octets());
            header[24..40].copy_from_slice(&v6_of(to).octets());
            message.extend_from_slice(&header);
            message.extend_from_slice(&udp);
            message
        }
    }
}

fn v6_of(address: IpAddr) -> Ipv6Addr {
    match address {
        IpAddr::V4(v4) => v4.to_ipv6_mapped(),
        IpAddr::V6(v6) => v6,
    }
}

/// The Internet checksum of `bytes`.
pub fn checksum(bytes: &[u8]) -> u16 {
    let mut sum: u32 = 0;
    for pair in bytes.chunks(2) {
        let word = match pair {
            [high, low] => u16::from_be_bytes([*high, *low]),
            [high] => u16::from_be_bytes([*high, 0]),
            _ => 0,
        };
        sum += u32::from(word);
    }
    while sum > 0xffff {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !u16::try_from(sum).unwrap_or(u16::MAX)
}

/// A session's key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tuple {
    /// The sender, as the hub translated it.
    pub peer: SocketAddr,
    /// The destination the guest named.
    pub destination: SocketAddr,
}

/// What became of a datagram offered to the sessions.
#[derive(Debug, PartialEq, Eq)]
pub enum Offered {
    /// Its session's mailbox took it.
    Delivered,
    /// Its session's mailbox is full: it is dropped.
    Full,
    /// Its tuple has no session open: a new one takes it.
    New(Vec<u8>),
}

/// The open sessions of one listener, by tuple.
#[derive(Debug, Default)]
pub struct Sessions {
    open: AHashMap<Tuple, mpsc::Sender<Vec<u8>>>,
}

impl Sessions {
    /// Offers `datagram` to the session of `tuple`. A session that ended is forgotten, and its
    /// tuple opens a new one.
    pub fn offer(&mut self, tuple: Tuple, datagram: Vec<u8>) -> Offered {
        let Some(mailbox) = self.open.get(&tuple) else {
            return Offered::New(datagram);
        };
        match mailbox.try_send(datagram) {
            Ok(()) => Offered::Delivered,
            Err(mpsc::error::TrySendError::Full(_)) => Offered::Full,
            Err(mpsc::error::TrySendError::Closed(datagram)) => {
                self.open.remove(&tuple);
                Offered::New(datagram)
            }
        }
    }

    /// Opens the session of `tuple`, its mailbox holding `first`.
    pub fn open(&mut self, tuple: Tuple, first: Vec<u8>) -> mpsc::Receiver<Vec<u8>> {
        let (mailbox, received) = mpsc::channel(MAILBOX);
        let _ = mailbox.try_send(first);
        self.open.insert(tuple, mailbox);
        received
    }

    /// Forgets the sessions that ended.
    pub fn sweep(&mut self) {
        self.open.retain(|_, mailbox| !mailbox.is_closed());
    }

    /// The sessions open.
    pub fn len(&self) -> usize {
        self.open.len()
    }

    /// Whether none is.
    pub fn is_empty(&self) -> bool {
        self.open.is_empty()
    }
}

/// The verdict on a datagram that is no DNS query: the deny set, then any address of the
/// destination the node holds (`holds`), then the policy by address.
pub fn verdict(
    judge: &Judge,
    holds: impl Fn(IpAddr) -> bool,
    destination: SocketAddr,
) -> Result<(), Denial> {
    judge.address(destination.ip())?;
    if judge
        .denials
        .destination(destination.ip())
        .addresses()
        .any(holds)
    {
        return Err(Denial::NodeAddress);
    }
    judge.by_address(FlowTransport::Udp(destination.port()), destination.ip())
}

/// What a listener's sessions share.
pub(crate) struct Shared {
    /// The admission the listener was bound for: its cut ends the listener.
    pub admission: Arc<Admission>,
    /// The hub, where each session's reply socket is made.
    pub hub: Arc<OwnedFd>,
    pub settings: Arc<WorkerSettings>,
    pub resolver: Arc<Resolver>,
    pub audit: Option<Arc<AuditLog>>,
    pub flows: Arc<AtomicU64>,
    /// The worker's cooling ports.
    pub ports: Arc<PortBook>,
    /// Where every datagram of the worker is received.
    pub scratch: Arc<Scratch>,
}

/// Serves the admission's UDP listener `socket` until the admission is cut.
pub(crate) async fn serve(socket: std::net::UdpSocket, shared: Shared) {
    let shared = Arc::new(shared);
    let bound = Arc::clone(&shared.admission);
    let Ok(own) = socket.local_addr() else {
        return;
    };
    let listener = match tokio::net::UdpSocket::from_std(socket) {
        Ok(listener) => listener,
        Err(error) => {
            tracing::warn!(%error, "a UDP listener cannot be served");
            return;
        }
    };
    let mut sessions = Sessions::default();
    let mut sweep = tokio::time::interval(Duration::from_secs(1));
    sweep.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut control = sys::datagram_control();
    loop {
        let ready = tokio::select! {
            () = bound.cut.cancelled() => return,
            _ = sweep.tick(), if !sessions.is_empty() => {
                sessions.sweep();
                continue;
            }
            ready = listener.readable() => ready,
        };
        if ready.is_err() {
            return;
        }
        let received = shared.scratch.receive(
            |buffer| {
                listener.try_io(tokio::io::Interest::READABLE, || {
                    sys::receive_datagram(std::os::fd::AsFd::as_fd(&listener), buffer, &mut control)
                })
            },
            |datagram| datagram.length,
        );
        let (datagram, bytes) = match received {
            Ok(received) => received,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(error) => {
                tracing::debug!(%error, "a guest datagram is dropped");
                continue;
            }
        };
        // A datagram to the listener itself is no guest's flow.
        if datagram.destination.ip() == own.ip() {
            continue;
        }
        let tuple = Tuple {
            peer: datagram.peer,
            destination: datagram.destination,
        };
        match sessions.offer(tuple, bytes) {
            Offered::Delivered => {}
            Offered::Full => count(FlowKind::Udp, FlowDecision::Capacity),
            Offered::New(first) => {
                let admission = Admission::current(&bound);
                let permit = match admission.flows.take() {
                    Ok(permit) => permit,
                    Err(refusal) => {
                        context(&shared, &admission, tuple).limited(FlowKind::Udp, refusal);
                        continue;
                    }
                };
                let mailbox = sessions.open(tuple, first);
                tokio::spawn(session(
                    Arc::clone(&shared),
                    admission,
                    tuple,
                    mailbox,
                    permit,
                ));
            }
        }
    }
}

type UdpContext = FlowContext<MarkedUpstream, MarkedDns>;

fn context(shared: &Shared, admission: &Arc<Admission>, tuple: Tuple) -> UdpContext {
    FlowContext {
        admission: Arc::clone(admission),
        original: tuple.destination,
        settings: Arc::clone(&shared.settings),
        resolver: Arc::clone(&shared.resolver),
        upstream: Arc::new(MarkedUpstream),
        dns: Arc::new(MarkedDns {
            mark: admission.identity.mark,
        }),
        audit: shared.audit.clone(),
        flow: shared.flows.fetch_add(1, Ordering::Relaxed),
        recognized_tls: AtomicBool::new(false),
        live: None,
    }
}

/// Serves one tuple's session to its end: its flow place held for its life.
async fn session(
    shared: Arc<Shared>,
    admission: Arc<Admission>,
    tuple: Tuple,
    mut mailbox: mpsc::Receiver<Vec<u8>>,
    _permit: FlowPermit,
) {
    let mark = admission.identity.mark;
    let context = Arc::new(context(&shared, &admission, tuple));
    let dns = tuple.destination.port() == DNS_PORT;
    if !dns {
        let upstream = Arc::clone(&context.upstream);
        if let Err(denial) = verdict(
            context.judge(),
            |address| upstream.holds(address),
            tuple.destination,
        ) {
            context.refused(FlowKind::Udp, denial);
            return;
        }
        context.allowed(FlowKind::Udp, |_| {});
    }
    let idle = Duration::from_secs(shared.settings.udp_idle_secs.max(1));
    let hub = Arc::clone(&shared.hub);
    let source = tuple.destination;
    let reply =
        match tokio::task::spawn_blocking(move || sys::reply_socket_in_hub(&hub, source, mark))
            .await
        {
            Ok(Ok(reply)) => reply,
            Ok(Err(error)) => {
                tracing::debug!(%error, "a guest UDP session has no reply socket");
                return;
            }
            Err(_) => return,
        };
    let reply = match tokio::net::UdpSocket::from_std(reply) {
        Ok(reply) => reply,
        Err(error) => {
            tracing::debug!(%error, "a guest UDP session's reply socket cannot be served");
            return;
        }
    };
    let live = admission
        .sockets
        .register(sys::descriptor_of_udp(&reply), admission.cut.child_token());
    if dns {
        live.prove(Proof::Node, None);
        answer_queries(context, &reply, tuple.peer, &mut mailbox, live.cut(), idle).await;
        return;
    }
    let (upstream, port) = match upstream_for(&shared.ports, tuple.destination, mark)
        .and_then(|(socket, port)| Ok((tokio::net::UdpSocket::from_std(socket)?, port)))
    {
        Ok(upstream) => upstream,
        Err(error) => {
            tracing::debug!(%error, "a guest UDP session's upstream cannot be reached");
            return;
        }
    };
    let _ended = Ended {
        ports: Arc::clone(&shared.ports),
        port,
        destination: tuple.destination,
        delay: Duration::from_secs(shared.settings.udp_reuse_delay_secs),
    };
    let mut errors = Errors {
        hub: Arc::clone(&shared.hub),
        mark,
        socket: None,
    };
    // The reply and upstream sockets form one live flow: a live update judges it again by its
    // destination, then retags or cuts it.
    live.prove(
        Proof::Address {
            transport: FlowTransport::Udp(tuple.destination.port()),
            destination: tuple.destination.ip(),
        },
        sys::descriptor_of_udp(&upstream),
    );
    // The length of the guest's last datagram, which an ICMP error quotes.
    let mut last = 0;
    loop {
        tokio::select! {
            () = live.cut().cancelled() => return,
            next = mailbox.recv() => match next {
                Some(datagram) => {
                    last = datagram.len();
                    if let Err(error) = upstream.send(&datagram).await {
                        tracing::debug!(%error, "a guest datagram did not go upstream");
                        errors.forward(&upstream, tuple, last).await;
                    }
                }
                None => return,
            },
            // An error alone (EPOLLERR with nothing to read) is seen only by waiting for it.
            ready = upstream.ready(Interest::READABLE | Interest::ERROR) => {
                let Ok(ready) = ready else {
                    return;
                };
                if ready.is_error() {
                    errors.forward(&upstream, tuple, last).await;
                    let _ = upstream.try_io(Interest::ERROR, || {
                        Err::<(), _>(std::io::ErrorKind::WouldBlock.into())
                    });
                }
                if ready.is_readable() {
                    let received = shared
                        .scratch
                        .receive(|buffer| upstream.try_recv(buffer), |length| *length);
                    match received {
                        Ok((_, bytes)) => {
                            if let Err(error) = reply.send_to(&bytes, tuple.peer).await {
                                tracing::debug!(%error, "an answer did not reach the guest");
                            }
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                        Err(error) => {
                            tracing::debug!(%error, "an upstream datagram was not received");
                            errors.forward(&upstream, tuple, last).await;
                        }
                    }
                }
            }
            () = tokio::time::sleep(idle) => return,
        }
    }
}

/// Answers a DNS session's queries, at most [`DNS_QUERIES`] at once, until the session is cut,
/// its mailbox closes, or it idles with nothing in flight.
async fn answer_queries(
    context: Arc<UdpContext>,
    reply: &tokio::net::UdpSocket,
    peer: SocketAddr,
    mailbox: &mut mpsc::Receiver<Vec<u8>>,
    cut: &CancellationToken,
    idle: Duration,
) {
    let mut queries: tokio::task::JoinSet<Option<Vec<u8>>> = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            () = cut.cancelled() => return,
            Some(answered) = queries.join_next(), if !queries.is_empty() => {
                if let Ok(Some(answer)) = answered
                    && let Err(error) = reply.send_to(&answer, peer).await
                {
                    tracing::debug!(%error, "a DNS answer did not reach the guest");
                }
            }
            next = mailbox.recv(), if queries.len() < DNS_QUERIES => match next {
                Some(query) => {
                    let context = Arc::clone(&context);
                    queries.spawn(async move { context.answer_dns(&query, true).await });
                }
                None => return,
            },
            () = tokio::time::sleep(idle), if queries.is_empty() => return,
        }
    }
}

#[cfg(test)]
#[path = "udp.test.rs"]
mod tests;
