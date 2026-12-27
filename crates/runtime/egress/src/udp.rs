//! Guest UDP: the admission's transparent listener receives each datagram with its sender and
//! the destination the guest named. One to port 53 is a DNS query, whatever address the guest
//! asked: it is judged by its name and answered by the network's servers, and takes a place among
//! the queries of its sandbox that wait, and no flow's.
//!
//! Of any other datagram, each (sender, destination) tuple is one session with a mailbox of two.
//! It is judged by its destination (the deny set, the node's own addresses, then the policy by
//! address) and relayed over a marked socket of the host namespace, on a port the worker leases,
//! its answers sent back from the address the guest named. The ICMP errors its path answers go
//! back to the guest, quoting the guest's datagram.

use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::os::fd::{AsFd, OwnedFd};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_network_policy::FlowTransport;
use ahash::AHashMap;
use parking_lot::Mutex;
use tokio::io::Interest;
use tokio::sync::mpsc;

use crate::admission::Admission;
use crate::audit::AuditLog;
use crate::cache::Resolver;
use crate::flow::{Course, DNS_PORT, FlowContext, Upstream};
use crate::judge::{Denial, Judge};
use crate::live::{LiveFlowGuard, Marked, Proof};
use crate::metrics::{FlowDecision, FlowKind, count};
use crate::places::{FlowRefusal, Place};
use crate::ports::PortPool;
use crate::serve::MarkedDns;
use crate::settings::WorkerSettings;
use crate::sys::{self, IcmpError, MarkedUpstream};

/// The largest datagram a session takes.
pub const MAX_DATAGRAM: usize = 65_535;
/// The datagrams a session's mailbox holds.
pub const MAILBOX: usize = 2;
/// The longest DNS query taken: one question and some options are far shorter.
pub const MAX_QUERY: usize = 4_096;
/// The reply sockets a listener keeps for its DNS answers, one for each server the guest names.
pub const REPLY_SOCKETS: usize = 8;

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

/// What forwards a session's ICMP errors to the guest: the raw socket made at the first.
struct Errors {
    hub: Arc<OwnedFd>,
    admission: Arc<Admission>,
    /// The socket, and its mark.
    socket: Option<(OwnedFd, u32)>,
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
            let mark = self.admission.mark();
            if self.socket.is_none() {
                let hub = Arc::clone(&self.hub);
                let source = tuple.destination.ip();
                let made = self
                    .admission
                    .tasks
                    .spawn_blocking(move || sys::icmp_socket_in_hub(&hub, source, mark));
                match made.await {
                    Ok(Ok(socket)) => self.socket = Some((socket, mark)),
                    Ok(Err(error)) => {
                        tracing::debug!(%error, "a guest UDP session has no ICMP socket");
                        return;
                    }
                    Err(_) => return,
                }
            }
            let Some((socket, has)) = &mut self.socket else {
                return;
            };
            // A live update since the last error gave the admission another mark.
            let mark = self.admission.mark();
            if *has != mark {
                if let Err(error) = sys::set_mark(socket, mark) {
                    tracing::debug!(%error, "a guest UDP session's ICMP socket has a stale mark");
                    return;
                }
                *has = mark;
            }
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

/// Whether a datagram from `sender` is one of the server at `destination`.
fn is_from(sender: SocketAddr, destination: SocketAddr) -> bool {
    (sender.ip(), sender.port()) == (destination.ip(), destination.port())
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
    /// The source ports of the worker's sessions.
    pub ports: Arc<PortPool>,
    /// Where every datagram of the worker is received.
    pub scratch: Arc<Scratch>,
}

/// Serves the admission's UDP listener `socket` until the admission is cut.
pub(crate) async fn serve(socket: std::net::UdpSocket, shared: Shared) {
    let shared = Arc::new(shared);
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
    let admission = &shared.admission;
    let mut sessions = Sessions::default();
    let mut replies = Replies::default();
    let mut sweep = tokio::time::interval(Duration::from_secs(1));
    sweep.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut control = sys::datagram_control();
    loop {
        let ready = tokio::select! {
            () = admission.cut.cancelled() => return,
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
        if tuple.destination.port() == DNS_PORT {
            if bytes.len() > MAX_QUERY {
                context(&shared, tuple)
                    .refused(FlowKind::Dns, Denial::Protocol("dns_query_too_long"));
                continue;
            }
            // Past the queries that may wait one is dropped: the guest's resolver asks again.
            let Ok(place) = Arc::clone(&admission.budget.queries).try_acquire_owned() else {
                context(&shared, tuple).limited(FlowKind::Dns, FlowRefusal::SandboxQueries);
                continue;
            };
            let reply = replies.of(tuple.destination);
            let shared = Arc::clone(&shared);
            admission.tasks.spawn(async move {
                answer(&shared, tuple, &bytes, &reply).await;
                drop(place);
            });
            continue;
        }
        match sessions.offer(tuple, bytes) {
            Offered::Delivered => {}
            Offered::Full => count(FlowKind::Udp, FlowDecision::Capacity),
            Offered::New(first) => {
                let permit = match admission.budget.flows.take() {
                    Ok(permit) => permit,
                    Err(refusal) => {
                        context(&shared, tuple).limited(FlowKind::Udp, refusal);
                        continue;
                    }
                };
                let mailbox = sessions.open(tuple, first);
                let session = session(Arc::clone(&shared), tuple, mailbox, permit);
                admission.tasks.spawn(session);
            }
        }
    }
}

type UdpContext = FlowContext<MarkedUpstream, MarkedDns>;

fn context(shared: &Shared, tuple: Tuple) -> UdpContext {
    FlowContext {
        admission: Arc::clone(&shared.admission),
        original: tuple.destination,
        settings: Arc::clone(&shared.settings),
        resolver: Arc::clone(&shared.resolver),
        upstream: Arc::new(MarkedUpstream),
        dns: Arc::new(MarkedDns(Arc::clone(&shared.admission))),
        audit: shared.audit.clone(),
        flow: shared.flows.fetch_add(1, Ordering::Relaxed),
        course: Course::default(),
        live: None,
    }
}

/// The socket a DNS answer leaves by, as from the server the guest named; empty until a first
/// answer is there.
type Reply = tokio::sync::OnceCell<(tokio::net::UdpSocket, LiveFlowGuard)>;

/// The reply sockets of a listener's DNS answers, by the server the guest named. A guest names one
/// or two, and a socket of the hub costs a thread that enters it: so they are kept, and a query
/// makes none.
#[derive(Default)]
struct Replies {
    kept: AHashMap<SocketAddr, (u64, Arc<Reply>)>,
    asked: u64,
}

impl Replies {
    /// The reply socket of `server`.
    fn of(&mut self, server: SocketAddr) -> Arc<Reply> {
        self.asked += 1;
        // One that did not take the mark of a live update is made again.
        let stale = |reply: &Reply| {
            let made = reply.get();
            made.is_some_and(|(_, live)| live.cut().is_cancelled())
        };
        if self
            .kept
            .get(&server)
            .is_some_and(|(_, reply)| stale(reply))
        {
            self.kept.remove(&server);
        }
        if !self.kept.contains_key(&server) && self.kept.len() >= REPLY_SOCKETS {
            let oldest = self.kept.iter().min_by_key(|(_, (asked, _))| *asked);
            if let Some(oldest) = oldest.map(|(server, _)| *server) {
                self.kept.remove(&oldest);
            }
        }
        let (asked, reply) = self.kept.entry(server).or_default();
        *asked = self.asked;
        Arc::clone(reply)
    }
}

/// A socket of the hub that sends the guest datagrams as from `source`, the guest's side of the
/// flow `live`.
async fn reply_socket(
    shared: &Shared,
    source: SocketAddr,
    live: &LiveFlowGuard,
) -> std::io::Result<tokio::net::UdpSocket> {
    let (hub, mark) = (Arc::clone(&shared.hub), shared.admission.mark());
    let tasks = &shared.admission.tasks;
    let socket = tasks.spawn_blocking(move || sys::reply_socket_in_hub(&hub, source, mark));
    let socket = socket.await.map_err(std::io::Error::other)??;
    let socket = tokio::net::UdpSocket::from_std(socket)?;
    if let Some(descriptor) = sys::descriptor_of_udp(&socket) {
        live.hold_guest(Marked::new(descriptor, mark));
    }
    Ok(socket)
}

/// Answers one DNS query of the guest, unless its admission is cut before.
async fn answer(shared: &Shared, tuple: Tuple, query: &[u8], reply: &Reply) {
    let admission = &shared.admission;
    let answered = async {
        let context = context(shared, tuple);
        let answer = context.answer_dns(query, true).await?;
        let made = reply.get_or_try_init(async || {
            let cut = admission.cut.child_token();
            let live = admission.sockets.register(None, cut);
            live.prove(Proof::Node);
            let socket = reply_socket(shared, tuple.destination, &live).await?;
            Ok::<_, std::io::Error>((socket, live))
        });
        let sent = match made.await {
            Ok((socket, _)) => socket.send_to(&answer, tuple.peer).await.map(drop),
            Err(error) => Err(error),
        };
        if let Err(error) = sent {
            tracing::debug!(%error, "a DNS answer did not reach the guest");
        }
        Some(())
    };
    tokio::select! {
        () = admission.cut.cancelled() => {}
        _ = answered => {}
    }
}

/// Serves one tuple's session to its end, its flow place held for its life; its source port cools
/// after it.
async fn session(
    shared: Arc<Shared>,
    tuple: Tuple,
    mut mailbox: mpsc::Receiver<Vec<u8>>,
    _permit: Place,
) {
    let admission = &shared.admission;
    let context = context(&shared, tuple);
    let node = Arc::clone(&context.upstream);
    context.ready().await;
    // Among the live flows before its first socket: a live update finds it, and judges it again by
    // its destination.
    let live = admission
        .sockets
        .register(None, admission.cut.child_token());
    if let Err(denial) = verdict(
        &context.judge(),
        |address| node.holds(address),
        tuple.destination,
    ) {
        context.refused(FlowKind::Udp, denial);
        return;
    }
    live.prove(Proof::Address {
        transport: FlowTransport::Udp(tuple.destination.port()),
        destination: tuple.destination.ip(),
    });
    let budget = &admission.budget.tuples;
    let mark = admission.mark();
    // The tuple is let go after its socket: what is declared last is dropped first.
    let (_port, upstream) = match shared.ports.open(budget, tuple.destination, mark) {
        Ok(Ok(opened)) => opened,
        Ok(Err(refusal)) => {
            context.limited(FlowKind::Udp, refusal);
            return;
        }
        Err(error) => {
            tracing::debug!(%error, "a guest UDP session's upstream cannot be reached");
            return;
        }
    };
    let upstream = match tokio::net::UdpSocket::from_std(upstream) {
        Ok(upstream) => upstream,
        Err(error) => {
            tracing::debug!(%error, "a guest UDP session's upstream cannot be served");
            return;
        }
    };
    if let Some(descriptor) = sys::descriptor_of_udp(&upstream) {
        live.hold_upstream(Marked::new(descriptor, mark));
    }
    context.allowed(FlowKind::Udp, |_| {});
    let reply = match reply_socket(&shared, tuple.destination, &live).await {
        Ok(made) => made,
        Err(error) => {
            tracing::debug!(%error, "a guest UDP session has no reply socket");
            return;
        }
    };
    let idle = Duration::from_secs(shared.settings.udp_idle_secs.max(1));
    let mut errors = Errors {
        hub: Arc::clone(&shared.hub),
        admission: Arc::clone(admission),
        socket: None,
    };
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
                        .receive(|buffer| upstream.try_recv_from(buffer), |(length, _)| *length);
                    match received {
                        // It came for another sandbox's session of the port, before this one's
                        // socket was connected.
                        Ok(((_, from), _)) if !is_from(from, tuple.destination) => {}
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

#[cfg(test)]
#[path = "udp.test.rs"]
mod tests;
