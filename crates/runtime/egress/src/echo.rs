//! A guest's pings. The hub hands each echo request to its own stack, at the rate it allows one
//! guest and all of them, and passes no ICMP of a guest on. The admission's raw socket on the
//! guest's TAP takes the request with the destination the guest named; the guest's other ICMP, and
//! every other guest's, does not wake it.
//!
//! Each (destination, identifier) is one session, of which a guest has few at once. It is judged by
//! its destination as a datagram is, and asks over a marked ping socket of the host namespace, with
//! the hop limit the guest gave: the kernel picks that socket's identifier and hands it the replies
//! to its own requests alone, so two guests of one snapshot, whose identifiers are the same, never
//! take each other's. A reply goes back as from the address the guest named, with the guest's
//! identifier, and so does an error that a request met, quoting it.
//!
//! The IPv6 socket takes the guest's router solicitations too, where one is answered.

use std::net::{IpAddr, SocketAddr};
use std::os::fd::AsFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentrun_network_policy::FlowTransport;
use tokio::io::Interest;
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::advert::{self, Answers};
use crate::audit::AuditProtocol;
use crate::flow::Upstream;
use crate::icmp::{self, EchoRequest, Quote};
use crate::live::{Marked, Proof};
use crate::metrics::{FlowDecision, FlowKind, count};
use crate::places::{FlowRefusal, Place};
use crate::sys;
use crate::udp::{self, CUT, Shared, UNREACHABLE};

/// The most sessions a guest has open at once in one address family. The ping sockets of the
/// whole host share 65,535 identifiers.
pub const SESSIONS: usize = 8;
/// How long a session lasts after the last message of either side.
pub const IDLE: Duration = Duration::from_secs(10);
/// The requests a session's mailbox holds.
const MAILBOX: usize = 2;

/// A session's key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EchoKey {
    /// The guest, as the hub translated it.
    pub guest: IpAddr,
    /// The destination the guest named.
    pub destination: IpAddr,
    /// The guest's identifier.
    pub identifier: u16,
}

/// What became of a request offered to the sessions.
#[derive(Debug, PartialEq, Eq)]
pub enum EchoOffered {
    /// Its session's mailbox took it.
    Delivered,
    /// Its session's mailbox is full: it is dropped.
    Full,
    /// The guest has as many sessions as it may: it is dropped.
    Sessions,
    /// It has no session open: a new one takes it.
    New(EchoRequest),
}

/// The open sessions of one guest.
#[derive(Debug, Default)]
pub struct EchoSessions(Vec<(EchoKey, mpsc::Sender<EchoRequest>)>);

impl EchoSessions {
    /// Offers `request` to the session of `key`.
    pub fn offer(&mut self, key: EchoKey, request: EchoRequest) -> EchoOffered {
        self.0.retain(|(_, mailbox)| !mailbox.is_closed());
        let Some((_, mailbox)) = self.0.iter().find(|(held, _)| *held == key) else {
            return match self.0.len() < SESSIONS {
                true => EchoOffered::New(request),
                false => EchoOffered::Sessions,
            };
        };
        // A session's flow place pays for one message of the largest size, and not for two.
        if request.message.len() > udp::LARGE && mailbox.capacity() < MAILBOX {
            return EchoOffered::Full;
        }
        match mailbox.try_send(request) {
            Ok(()) => EchoOffered::Delivered,
            Err(_) => EchoOffered::Full,
        }
    }

    /// Opens the session of `key`, its mailbox holding `first`.
    pub fn open(&mut self, key: EchoKey, first: EchoRequest) -> mpsc::Receiver<EchoRequest> {
        let (mailbox, received) = mpsc::channel(MAILBOX);
        let _ = mailbox.try_send(first);
        self.0.push((key, mailbox));
        received
    }
}

/// The transport by which a policy judges an echo request to `destination`.
pub const fn transport(destination: IpAddr) -> FlowTransport {
    match destination {
        IpAddr::V4(_) => FlowTransport::Icmp,
        IpAddr::V6(_) => FlowTransport::Icmpv6,
    }
}

/// Serves the requests that come by the admission's raw socket `listener` until the admission is
/// cut.
pub(crate) async fn serve(listener: tokio::net::UdpSocket, shared: Arc<Shared>) {
    let admission = &shared.admission;
    let mut sessions = EchoSessions::default();
    let mut answers = Answers::default();
    let mut control = sys::echo_control();
    loop {
        let ready = tokio::select! {
            () = admission.cut.cancelled() => return,
            ready = listener.readable() => ready,
        };
        if ready.is_err() {
            return;
        }
        let received = shared.scratch.receive(
            |buffer| {
                listener.try_io(Interest::READABLE, || {
                    sys::receive_echo(listener.as_fd(), buffer, &mut control)
                })
            },
            |packet| packet.message.clone(),
        );
        let (packet, message) = match received {
            Ok(received) => received,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(error) => {
                tracing::debug!(%error, "a guest's echo request is dropped");
                continue;
            }
        };
        if advert::is_solicitation(packet.destination, packet.hops, &message) {
            if answers.take(Instant::now()) {
                admission.tasks.spawn(advertise(Arc::clone(&shared)));
            }
            continue;
        }
        let Some(request) = EchoRequest::of(packet.destination, packet.hops, message) else {
            continue;
        };
        let key = EchoKey {
            guest: packet.guest,
            destination: packet.destination,
            identifier: request.identifier(),
        };
        let limited = |refusal| {
            let context = udp::context(&shared, SocketAddr::new(key.destination, 0));
            context.limited(FlowKind::Icmp, refusal);
        };
        match sessions.offer(key, request) {
            EchoOffered::Delivered => {}
            EchoOffered::Full => count(FlowKind::Icmp, FlowDecision::Capacity),
            EchoOffered::Sessions => limited(FlowRefusal::SandboxEchoes),
            EchoOffered::New(first) => match admission.budget.flows.take() {
                Ok(place) => {
                    let mailbox = sessions.open(key, first);
                    let session = session(Arc::clone(&shared), key, mailbox, place);
                    admission.tasks.spawn(session);
                }
                Err(refusal) => limited(refusal),
            },
        }
    }
}

/// Tells the guest the node's resolver, as the gateway of its link.
async fn advertise(shared: Arc<Shared>) {
    let admission = &shared.admission;
    let IpAddr::V6(resolver) = shared.settings.dns_resolver.ip() else {
        return;
    };
    let interface = admission.interface.clone();
    let make = move || sys::advertise(&interface, &advert::advertisement(resolver));
    if let Err(error) = shared.hub.make(&admission.tasks, make).await {
        tracing::debug!(%error, "a guest's router solicitation is not answered");
    }
}

/// Says once that the host lets the worker open no ping socket: every guest's pings stay without
/// an answer.
fn say_not_permitted() {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Ordering::Relaxed) {
        tracing::warn!(
            "no guest's ping is answered: net.ipv4.ping_group_range of this host leaves out the \
             worker's group (agentrund --setup-host sets it)"
        );
    }
}

/// Serves one session to its end, its flow place held for its life.
async fn session(
    shared: Arc<Shared>,
    key: EchoKey,
    mut mailbox: mpsc::Receiver<EchoRequest>,
    _place: Place,
) {
    let admission = &shared.admission;
    let context = udp::context(&shared, SocketAddr::new(key.destination, 0));
    let node = Arc::clone(&context.upstream);
    context.ready().await;
    // Among the live flows before its first socket: a live update finds it, and judges it again by
    // its destination.
    let cut = admission.cut.child_token();
    let live = admission.sockets.register(None, cut);
    let transport = transport(key.destination);
    let holds = |address| node.holds(address);
    if let Err(denial) = udp::verdict(&context.judge(), holds, transport, key.destination) {
        context.refused(FlowKind::Icmp, denial);
        return;
    }
    live.prove(Proof::Address {
        transport,
        destination: key.destination,
    });
    let started = Instant::now();
    context.allowed(FlowKind::Icmp, |_| {});
    let ended = |reason| context.ended(AuditProtocol::Icmp, started, reason);
    let mark = admission.mark();
    let upstream = sys::ping_socket(key.destination, mark);
    let upstream = match upstream.and_then(tokio::net::UdpSocket::from_std) {
        Ok(upstream) => upstream,
        Err(error) => {
            if error.kind() == std::io::ErrorKind::PermissionDenied {
                say_not_permitted();
            }
            tracing::debug!(%error, "a guest's ping has no socket to its destination");
            ended(Some(UNREACHABLE));
            return;
        }
    };
    if let Some(descriptor) = sys::descriptor_of_udp(&upstream) {
        live.hold_upstream(Marked::new(descriptor, mark));
    }
    let mark = admission.mark();
    let (source, guest) = (key.destination, key.guest);
    let make = move || sys::icmp_socket(source, guest, mark);
    let made = shared.hub.make(&admission.tasks, make).await;
    let reply = match made.and_then(|socket| Ok((socket.try_clone()?, socket))) {
        Ok((held, socket)) => {
            live.hold_guest(Marked::new(held, mark));
            socket
        }
        Err(error) => {
            tracing::debug!(%error, "a guest's ping has no reply socket");
            ended(Some(UNREACHABLE));
            return;
        }
    };
    let to_guest = |message: &[u8]| {
        if let Err(error) = sys::send_icmp(&reply, message, key.guest) {
            tracing::debug!(%error, "an ICMP message did not reach the guest");
        }
    };
    // What the last request was, which an error quotes.
    let mut last = ([0; icmp::HEADER], 0);
    let errors = |last: ([u8; icmp::HEADER], usize)| {
        while let Ok(Some(error)) = sys::upstream_error(upstream.as_fd()) {
            let quote = Quote::of_echo(key.guest, key.destination, last.0, last.1, &error);
            to_guest(&icmp::error_message(&error, &quote));
        }
    };
    let mut hops = 0;
    let moved = &context.course.moved;
    let reason = loop {
        tokio::select! {
            () = live.cut().cancelled() => break Some(CUT),
            next = mailbox.recv() => {
                let Some(request) = next else {
                    break Some(CUT);
                };
                if hops != request.hops
                    && let Err(error) = sys::set_hops(upstream.as_fd(), key.destination, request.hops)
                {
                    tracing::debug!(%error, "a guest's ping goes nowhere without its hop limit");
                    continue;
                }
                hops = request.hops;
                last = (request.header(), request.message.len());
                match upstream.send(&request.message).await {
                    Ok(sent) => {
                        moved.up.fetch_add(sent as u64, Ordering::Relaxed);
                    }
                    Err(error) => {
                        tracing::debug!(%error, "a guest's echo request did not go upstream");
                        errors(last);
                    }
                }
            }
            // An error alone (EPOLLERR with nothing to read) is seen only by waiting for it.
            ready = upstream.ready(Interest::READABLE | Interest::ERROR) => {
                let Ok(ready) = ready else {
                    break Some(UNREACHABLE);
                };
                if ready.is_error() {
                    errors(last);
                    let _ = upstream.try_io(Interest::ERROR, || {
                        Err::<(), _>(std::io::ErrorKind::WouldBlock.into())
                    });
                }
                if ready.is_readable() {
                    let received = shared
                        .scratch
                        .receive(|buffer| upstream.try_recv_from(buffer), |(length, _)| 0..*length);
                    match received {
                        // Only the address the guest named answers it.
                        Ok(((_, from), mut message)) if from.ip() == key.destination => {
                            if icmp::address_reply(&mut message, from.ip(), key.identifier) {
                                to_guest(&message);
                                moved.down.fetch_add(message.len() as u64, Ordering::Relaxed);
                            }
                        }
                        Ok(_) => {}
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                        Err(error) => {
                            tracing::debug!(%error, "an echo reply was not received");
                            errors(last);
                        }
                    }
                }
            }
            () = tokio::time::sleep(IDLE) => break None,
        }
    };
    ended(reason);
}

#[cfg(test)]
#[path = "echo.test.rs"]
mod tests;
