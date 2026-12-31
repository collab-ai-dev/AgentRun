//! Guest UDP: the admission's transparent listener receives each datagram with its sender and
//! the destination the guest named. One to port 53 is a DNS query, whatever address the guest
//! asked: it is judged by its name and answered by the network's servers, and takes a place among
//! the queries of its sandbox that wait, and no flow's.
//!
//! Of any other datagram, each (sender, destination) tuple is one session with a mailbox of two, or
//! of one large datagram.
//! It is judged by its destination (the deny set, the node's own addresses, then the policy by
//! address) and relayed over a marked socket of the host namespace, on a port the worker leases,
//! its answers sent back from the address the guest named. The ICMP errors its path answers go
//! back to the guest, quoting the guest's datagram.

use std::net::{IpAddr, SocketAddr};
use std::ops::Range;
use std::os::fd::{AsFd, OwnedFd};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_network_policy::FlowTransport;
use ahash::AHashMap;
use parking_lot::Mutex;
use tokio::io::Interest;
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::admission::Admission;
use crate::audit::{AuditLog, AuditProtocol};
use crate::cache::Resolver;
use crate::flow::{Course, DNS_PORT, FlowContext, Upstream};
use crate::hub::Hub;
use crate::icmp::{self, Quote};
use crate::judge::{Denial, Judge};
use crate::live::{LiveFlowGuard, Marked, Proof};
use crate::metrics::{FlowDecision, FlowKind, METRICS, count};
use crate::places::{FlowRefusal, Place};
use crate::ports::PortPool;
use crate::relay::{Broken, Moved};
use crate::serve::MarkedDns;
use crate::settings::WorkerSettings;
use crate::sys::{self, MarkedUpstream};

/// The largest datagram a session takes.
pub const MAX_DATAGRAM: usize = 65_535;
/// The datagrams a session's mailbox holds.
pub const MAILBOX: usize = 2;
/// A datagram of more bytes is not kept beside another one: a session's flow place pays for one
/// datagram of the largest size, and not for two.
pub const LARGE: usize = 16 * 1024;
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
    /// The bytes `receive` leaves in the buffer, whose place in it `part` tells of its answer.
    pub(crate) fn receive<T, E>(
        &self,
        receive: impl FnOnce(&mut [u8]) -> Result<T, E>,
        part: impl FnOnce(&T) -> Range<usize>,
    ) -> Result<(T, Vec<u8>), E> {
        let mut buffer = self.0.lock();
        let received = receive(&mut buffer)?;
        let bytes = buffer.get(part(&received)).unwrap_or_default().to_vec();
        Ok((received, bytes))
    }
}

/// What forwards a session's ICMP errors to the guest: the raw socket made at the first.
struct Errors {
    hub: Hub,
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
                let (source, guest) = (tuple.destination.ip(), tuple.peer.ip());
                let make = move || sys::icmp_socket(source, guest, mark);
                match self.hub.make(&self.admission.tasks, make).await {
                    Ok(socket) => self.socket = Some((socket, mark)),
                    Err(error) => {
                        tracing::debug!(%error, "a guest UDP session has no ICMP socket");
                        return;
                    }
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
            let message = icmp::error_message(&error, &quote(tuple, last));
            if let Err(error) = sys::send_icmp(socket, &message, tuple.peer.ip()) {
                tracing::debug!(%error, "an ICMP error did not reach the guest");
            }
        }
    }
}

/// A datagram of `payload` bytes of the guest's, as an error quotes it.
fn quote(tuple: Tuple, payload: usize) -> Quote {
    let length = 8 + payload;
    let mut head = [0; 8];
    head[0..2].copy_from_slice(&tuple.peer.port().to_be_bytes());
    head[2..4].copy_from_slice(&tuple.destination.port().to_be_bytes());
    head[4..6].copy_from_slice(&u16::try_from(length).unwrap_or(u16::MAX).to_be_bytes());
    Quote {
        protocol: icmp::UDP,
        from: tuple.peer.ip(),
        to: tuple.destination.ip(),
        head,
        length,
    }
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
        if datagram.len() > LARGE && mailbox.capacity() < MAILBOX && !mailbox.is_closed() {
            return Offered::Full;
        }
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

/// Closes a session's mailbox and answers what was given to it before that. A datagram offered
/// later opens a new session.
async fn close(mailbox: &mut mpsc::Receiver<Vec<u8>>) -> Vec<Vec<u8>> {
    mailbox.close();
    let mut given = Vec::new();
    while let Some(datagram) = mailbox.recv().await {
        given.push(datagram);
    }
    given
}

/// Whether a datagram from `sender` is one of the server at `destination`.
fn is_from(sender: SocketAddr, destination: SocketAddr) -> bool {
    (sender.ip(), sender.port()) == (destination.ip(), destination.port())
}

/// The verdict on what a guest sends to `destination` and is no connection and no DNS query: the
/// deny set, then any address of the destination the node holds (`holds`), then the policy by
/// address.
pub fn verdict(
    judge: &Judge,
    holds: impl Fn(IpAddr) -> bool,
    transport: FlowTransport,
    destination: IpAddr,
) -> Result<(), Denial> {
    judge.address(destination)?;
    let named = judge.denials.destination(destination);
    if named.addresses().any(holds) {
        return Err(Denial::NodeAddress);
    }
    judge.by_address(transport, destination)
}

/// What the sessions of an admission share: its datagrams' and its pings'.
pub(crate) struct Shared {
    /// The admission its listeners were bound for: its cut ends them.
    pub admission: Arc<Admission>,
    /// The hub, where what answers the guest is made.
    pub hub: Hub,
    pub settings: Arc<WorkerSettings>,
    pub resolver: Arc<Resolver>,
    pub audit: Option<Arc<AuditLog>>,
    pub flows: Arc<AtomicU64>,
    /// The source ports of the worker's sessions.
    pub ports: Arc<PortPool>,
    /// Where every datagram and ICMP message of the worker is received.
    pub scratch: Arc<Scratch>,
}

/// Serves the admission's UDP `listener` until the admission is cut.
pub(crate) async fn serve(listener: tokio::net::UdpSocket, shared: Arc<Shared>) {
    let Ok(own) = listener.local_addr() else {
        return;
    };
    let admission = &shared.admission;
    let mut sessions = Sessions::default();
    let mut replies = Replies::default();
    let mut sweep = tokio::time::interval(Duration::from_secs(1));
    sweep.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut control = sys::datagram_control();
    let mut dropped = 0;
    let mut count_dropped = || {
        let now = sys::dropped(listener.as_fd());
        count_drops(now.wrapping_sub(dropped));
        dropped = now;
    };
    loop {
        let ready = tokio::select! {
            () = admission.cut.cancelled() => {
                count_dropped();
                return;
            }
            _ = sweep.tick(), if !sessions.is_empty() => {
                sessions.sweep();
                count_dropped();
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
            |datagram| 0..datagram.length,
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
                context(&shared, tuple.destination)
                    .refused(FlowKind::Dns, Denial::Protocol("dns_query_too_long"));
                continue;
            }
            // Past the queries that may wait one is dropped: the guest's resolver asks again.
            let Ok(place) = Arc::clone(&admission.budget.queries).try_acquire_owned() else {
                context(&shared, tuple.destination)
                    .limited(FlowKind::Dns, FlowRefusal::SandboxQueries);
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
                        context(&shared, tuple.destination).limited(FlowKind::Udp, refusal);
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

pub(crate) type UdpContext = FlowContext<MarkedUpstream, MarkedDns>;

/// The context of a flow to `original`.
pub(crate) fn context(shared: &Shared, original: SocketAddr) -> UdpContext {
    FlowContext {
        admission: Arc::clone(&shared.admission),
        original,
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
    let mark = shared.admission.mark();
    let make = move || sys::reply_socket(source, mark);
    let socket = shared.hub.make(&shared.admission.tasks, make).await?;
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
        let context = context(shared, tuple.destination);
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
    let context = context(&shared, tuple.destination);
    let node = Arc::clone(&context.upstream);
    context.ready().await;
    // Among the live flows before its first socket: a live update finds it, and judges it again by
    // its destination.
    let live = admission
        .sockets
        .register(None, admission.cut.child_token());
    let transport = FlowTransport::Udp(tuple.destination.port());
    let destination = tuple.destination.ip();
    let holds = |address| node.holds(address);
    if let Err(denial) = verdict(&context.judge(), holds, transport, destination) {
        context.refused(FlowKind::Udp, denial);
        return;
    }
    live.prove(Proof::Address {
        transport,
        destination,
    });
    let budget = &admission.budget.tuples;
    let mark = admission.mark();
    let started = Instant::now();
    // The tuple is let go after its socket: what is declared last is dropped first.
    let (_port, upstream) = match shared.ports.open(budget, tuple.destination, mark) {
        Ok(Ok(opened)) => opened,
        Ok(Err(refusal)) => {
            context.limited(FlowKind::Udp, refusal);
            return;
        }
        Err(error) => {
            tracing::debug!(%error, "a guest UDP session's upstream cannot be reached");
            context.allowed(FlowKind::Udp, |_| {});
            context.ended(AuditProtocol::Udp, started, Some(UNREACHABLE));
            return;
        }
    };
    context.allowed(FlowKind::Udp, |_| {});
    let session = Session {
        shared: &shared,
        tuple,
        live: &live,
        moved: &context.course.moved,
    };
    let ended = match tokio::net::UdpSocket::from_std(upstream) {
        Ok(upstream) => {
            if let Some(descriptor) = sys::descriptor_of_udp(&upstream) {
                live.hold_upstream(Marked::new(descriptor, mark));
            }
            let ended = session.run(&mut mailbox, &upstream).await;
            count_drops(sys::dropped(upstream.as_fd()));
            ended
        }
        Err(error) => Err(error),
    };
    let reason = match ended {
        Ok(reason) => reason,
        Err(error) => {
            tracing::debug!(%error, "a guest UDP session cannot be served");
            Some(UNREACHABLE)
        }
    };
    context.ended(AuditProtocol::Udp, started, reason);
}

/// Why a session that has no way to its destination or to its guest ended.
pub(crate) const UNREACHABLE: &str = "unreachable";

/// Why a session of an admission that ended, or that a live update denied, ended.
pub(crate) const CUT: &str = Broken::Cut.as_str();

/// Counts datagrams that the kernel dropped at a full queue.
fn count_drops(dropped: u32) {
    if dropped > 0 {
        METRICS.udp_receive_drops_total.add(u64::from(dropped));
    }
}

/// An allowed session.
struct Session<'a> {
    shared: &'a Shared,
    tuple: Tuple,
    live: &'a LiveFlowGuard,
    moved: &'a Moved,
}

impl Session<'_> {
    /// Carries the session's datagrams until it is idle or cut; answers why it ended, where that
    /// was not by its idle time.
    async fn run(
        &self,
        mailbox: &mut mpsc::Receiver<Vec<u8>>,
        upstream: &tokio::net::UdpSocket,
    ) -> std::io::Result<Option<&'static str>> {
        let (shared, tuple) = (self.shared, self.tuple);
        let reply = reply_socket(shared, tuple.destination, self.live).await?;
        let idle = Duration::from_secs(shared.settings.udp_idle_secs.max(1));
        let mut errors = Errors {
            hub: shared.hub.clone(),
            admission: Arc::clone(&shared.admission),
            socket: None,
        };
        // The length of the guest's last datagram, which an ICMP error quotes.
        let mut last = 0;
        // Whether a datagram of the tuple still comes here, and does not open another session.
        let mut takes = true;
        loop {
            tokio::select! {
                () = self.live.cut().cancelled() => return Ok(Some(CUT)),
                next = mailbox.recv(), if takes => match next {
                    Some(datagram) => {
                        last = datagram.len();
                        self.up(&datagram, upstream, &mut errors).await;
                    }
                    None => return Ok(Some(CUT)),
                },
                // An error alone (EPOLLERR with nothing to read) is seen only by waiting for it.
                ready = upstream.ready(Interest::READABLE | Interest::ERROR) => {
                    let ready = ready?;
                    if ready.is_error() {
                        errors.forward(upstream, tuple, last).await;
                        let _ = upstream.try_io(Interest::ERROR, || {
                            Err::<(), _>(std::io::ErrorKind::WouldBlock.into())
                        });
                    }
                    if ready.is_readable() {
                        let received = shared
                            .scratch
                            .receive(|buffer| upstream.try_recv_from(buffer), |(length, _)| 0..*length);
                        match received {
                            // It came for another sandbox's session of the port, before this one's
                            // socket was connected.
                            Ok(((_, from), _)) if !is_from(from, tuple.destination) => {}
                            Ok((_, bytes)) => match reply.send_to(&bytes, tuple.peer).await {
                                Ok(sent) => {
                                    self.moved.down.fetch_add(sent as u64, Ordering::Relaxed);
                                }
                                Err(error) => {
                                    tracing::debug!(%error, "an answer did not reach the guest");
                                }
                            },
                            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                            Err(error) => {
                                tracing::debug!(%error, "an upstream datagram was not received");
                                errors.forward(upstream, tuple, last).await;
                            }
                        }
                    }
                }
                () = tokio::time::sleep(idle) => {
                    if !takes {
                        return Ok(None);
                    }
                    // From here on the tuple opens a new session. What was given to this one in
                    // the meantime still goes out, and its answer has the same time to come.
                    takes = false;
                    let late = close(mailbox).await;
                    if late.is_empty() {
                        return Ok(None);
                    }
                    for datagram in late {
                        last = datagram.len();
                        self.up(&datagram, upstream, &mut errors).await;
                    }
                }
            }
        }
    }

    /// Sends a datagram of the guest upstream.
    async fn up(&self, datagram: &[u8], upstream: &tokio::net::UdpSocket, errors: &mut Errors) {
        match upstream.send(datagram).await {
            Ok(sent) => {
                self.moved.up.fetch_add(sent as u64, Ordering::Relaxed);
            }
            Err(error) => {
                tracing::debug!(%error, "a guest datagram did not go upstream");
                errors.forward(upstream, self.tuple, datagram.len()).await;
            }
        }
    }
}

#[cfg(test)]
#[path = "udp.test.rs"]
mod tests;
