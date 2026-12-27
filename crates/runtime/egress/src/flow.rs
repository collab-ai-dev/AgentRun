//! One intercepted flow, from its accept to its end.
//!
//! A flow to the admission's own listener is refused; a flow to a forward's port goes to its
//! server past every policy; node-wide denials are judged before any protocol byte is read. A
//! binding that does not inspect judges every flow by its address. On an inspecting binding a
//! flow is recognized from at most 64 bytes of its prefix: an address-authorized flow may
//! connect upstream before recognition, a connect it goes on with and that ends with it, but
//! sends no client payload before authorization; its deadline starts at its first byte, and an
//! upstream that speaks first makes it opaque. Any other flow must be recognized within the inspect bound.
//! Recognized HTTP and TLS never downgrade after a parser failure.

use std::future::Future;
use std::io;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;

use agentrun_network_policy::{Audit, FlowTransport};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::time::Instant;
use tokio_util::task::AbortOnDropHandle;

use crate::admission::Admission;
use crate::audit::{AuditDecision, AuditEvent, AuditLog, AuditProtocol, AuditRecord, AuditSubject};
use crate::cache::{DnsTransport, Resolver};
use crate::dns;
use crate::exports::ExportConnection;
use crate::judge::{Denial, Judge};
use crate::live::{LiveFlowGuard, Proof};
use crate::metrics::{FlowDecision, FlowKind, METRICS, count};
use crate::places::{FlowRefusal, Place};
use crate::recognize::{RECOGNITION_BOUND, Recognition, recognize};
use crate::relay::{Broken, Moved, STILL, relay};
use crate::servers::ask_in_order;
use crate::settings::WorkerSettings;
use crate::tls::{CLIENT_HELLO_BOUND, CLIENT_HELLO_READ, HelloParse, parse_client_hello};
use crate::udp::MAX_QUERY;

/// The DNS port.
pub const DNS_PORT: u16 = 53;

/// The shortest DNS message, a header alone.
const MIN_QUERY: usize = 12;

/// How long a DNS connection stays without a query, and how long it takes to give an answer to its
/// client.
const DNS_IDLE: Duration = Duration::from_secs(10);

/// How long the bytes of a query may take after its length.
const DNS_QUERY: Duration = Duration::from_secs(5);

/// How the worker opens upstream connections: from the host namespace, each socket carrying
/// the admission's mark, so it leaves the host only while the host gate is open.
pub trait Upstream: Send + Sync + 'static {
    /// The stream a connect answers.
    type Stream: AsyncRead + AsyncWrite + Unpin + Send + 'static;

    /// Connects to `destination` with `mark`.
    fn connect(
        &self,
        destination: SocketAddr,
        mark: u32,
    ) -> impl Future<Output = io::Result<Self::Stream>> + Send;

    /// A descriptor of a connected stream's socket, which a live update retags; none where
    /// the stream has no socket of its own.
    fn descriptor(_stream: &Self::Stream) -> Option<std::os::fd::OwnedFd> {
        None
    }

    /// Whether the node holds `address`: a flow to it is refused before any connect. A
    /// question the host cannot answer counts as held.
    fn holds(&self, address: IpAddr) -> bool;
}

/// A flow's connect under way, or the stream it answered. It ends with its flow: one that went on
/// alone would hold a socket and a port of a guest that is gone, past the guest's flow places.
pub(crate) type Connecting<S> = AbortOnDropHandle<io::Result<S>>;

/// How a flow ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlowEnd {
    /// Relayed: the bytes up and down, and why it did not end as its two ends wanted.
    Relayed {
        up: u64,
        down: u64,
        broken: Option<Broken>,
    },
    /// Refused, and why.
    Refused(Denial),
    /// The upstream could not be reached.
    Unreachable,
    /// The admission retired, or a live update denied the flow, before it was relayed.
    Cut,
    /// DNS answered on the flow.
    Dns,
    /// An HTTP flow served its requests.
    Http,
}

/// What a flow needs beside its streams.
pub struct FlowContext<U, T> {
    /// The admission the flow belongs to.
    pub admission: Arc<Admission>,
    /// The flow's pre-NAT destination.
    pub original: SocketAddr,
    /// The worker's settings.
    pub settings: Arc<WorkerSettings>,
    /// The resolver of claimed names.
    pub resolver: Arc<Resolver>,
    /// Upstream connections.
    pub upstream: Arc<U>,
    /// DNS exchanges.
    pub dns: Arc<T>,
    /// The audit, where the worker has a file.
    pub audit: Option<Arc<AuditLog>>,
    /// The number that joins the flow's records.
    pub flow: u64,
    /// What became of the flow so far.
    pub course: Course,
    /// The flow's place among the admission's live sockets, where it registered one.
    pub live: Option<LiveFlowGuard>,
}

/// What became of a flow so far, which is there however the flow ends.
#[derive(Debug, Default)]
pub struct Course {
    /// It was recognized as TLS.
    tls: AtomicBool,
    /// Its relay began.
    relayed: AtomicBool,
    /// What its relay moved.
    moved: Moved,
    /// The answer to one of its HTTP requests broke off.
    pub(crate) broken: Arc<AtomicBool>,
}

impl Course {
    /// The end of the flow's relay.
    fn relayed(&self, broken: Option<Broken>) -> FlowEnd {
        FlowEnd::Relayed {
            up: self.moved.up.load(Ordering::Relaxed),
            down: self.moved.down.load(Ordering::Relaxed),
            broken,
        }
    }
}

impl<U, T> std::fmt::Debug for FlowContext<U, T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FlowContext")
            .field("original", &self.original)
            .finish_non_exhaustive()
    }
}

/// A stream that replays a prefix read for recognition before its own bytes.
#[derive(Debug)]
pub struct Prefixed<S> {
    prefix: Vec<u8>,
    at: usize,
    inner: S,
}

impl<S> Prefixed<S> {
    /// `inner` with `prefix` read first.
    pub fn new(prefix: Vec<u8>, inner: S) -> Self {
        Prefixed {
            prefix,
            at: 0,
            inner,
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Prefixed<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if self.at < self.prefix.len() {
            let count = buf.remaining().min(self.prefix.len() - self.at);
            let at = self.at;
            buf.put_slice(&self.prefix[at..at + count]);
            self.at += count;
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Prefixed<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

impl<U: Upstream, T: DnsTransport + 'static> FlowContext<U, T> {
    /// Counts, logs (within the admission's bound) and audits a refusal.
    pub(crate) fn refused(&self, kind: FlowKind, denial: Denial) -> FlowEnd {
        self.refused_of(kind, denial, |_| {})
    }

    /// A refusal whose record also carries what the flow claimed, which `fill` writes.
    pub(crate) fn refused_of(
        &self,
        kind: FlowKind,
        denial: Denial,
        fill: impl FnOnce(&mut AuditRecord),
    ) -> FlowEnd {
        count(kind, FlowDecision::Denied);
        match self.admission.denial_log.lock().admit(Instant::now()) {
            Some(held_back) => tracing::info!(
                sandbox = %self.admission.identity.sandbox_id,
                destination = %self.original,
                reason = denial.as_str(),
                held_back,
                "a flow was refused"
            ),
            None => METRICS.denial_log_held_total.inc(),
        }
        self.record(AuditEvent::Decision, protocol_of(kind), |record| {
            record.decision = Some(AuditDecision::Deny);
            record.reason = Some(denial.as_str().to_owned());
            fill(record);
        });
        FlowEnd::Refused(denial)
    }

    /// Counts a flow that got no place, and logs and audits it within the bound of the
    /// admission's denial log: a guest tries again as fast as it sends, and its records must not
    /// push those of the worker's other guests out of the audit's queue.
    pub(crate) fn limited(&self, kind: FlowKind, refusal: FlowRefusal) -> FlowEnd {
        let denial = Denial::Flows(refusal);
        count(
            kind,
            match refusal {
                FlowRefusal::SandboxFlows => FlowDecision::SandboxFlows,
                FlowRefusal::WorkerFlows => FlowDecision::WorkerFlows,
                FlowRefusal::SandboxTuples => FlowDecision::SandboxUdpTuples,
                FlowRefusal::WorkerTuples => FlowDecision::WorkerUdpTuples,
                FlowRefusal::UdpPorts => FlowDecision::UdpPorts,
                FlowRefusal::SandboxQueries => FlowDecision::SandboxDnsQueries,
            },
        );
        let Some(held_back) = self.admission.denial_log.lock().admit(Instant::now()) else {
            METRICS.denial_log_held_total.inc();
            return FlowEnd::Refused(denial);
        };
        tracing::info!(
            sandbox = %self.admission.identity.sandbox_id,
            destination = %self.original,
            reason = denial.as_str(),
            held_back,
            "a flow got no place"
        );
        self.record(AuditEvent::Decision, protocol_of(kind), |record| {
            record.decision = Some(AuditDecision::Limited);
            record.reason = Some(denial.as_str().to_owned());
        });
        FlowEnd::Refused(denial)
    }

    /// Counts and audits an allowed flow or request.
    pub(crate) fn allowed(&self, kind: FlowKind, fill: impl FnOnce(&mut AuditRecord)) {
        count(kind, FlowDecision::Allowed);
        self.record(AuditEvent::Decision, protocol_of(kind), |record| {
            record.decision = Some(AuditDecision::Allow);
            fill(record);
        });
    }

    /// Queues a record where the policy audits; a flow that is not audited builds none.
    fn record(
        &self,
        event: AuditEvent,
        protocol: AuditProtocol,
        fill: impl FnOnce(&mut AuditRecord),
    ) {
        let Some(audit) = &self.audit else { return };
        if self.judge().policy.audit() == Audit::None {
            return;
        }
        let identity = &self.admission.identity;
        let tenant = agentrun_identity::SandboxId::parse(&identity.sandbox_id)
            .map(|id| id.tenant().as_str().to_owned())
            .unwrap_or_default();
        let subject = AuditSubject {
            sandbox: identity.sandbox_id.clone(),
            tenant,
            run: identity.generation,
            admission: identity.admission,
            policy: identity.policy_digest.clone(),
        };
        let mut record = AuditRecord::new(event, protocol, self.flow, subject, unix_ms());
        record.ip = Some(self.original.ip().to_string());
        record.port = Some(self.original.port());
        fill(&mut record);
        audit.record(record);
    }

    /// Audits the end of a relayed flow.
    fn ended(&self, protocol: AuditProtocol, started: Instant, end: FlowEnd) -> FlowEnd {
        if let FlowEnd::Relayed { up, down, broken } = end {
            self.record(AuditEvent::End, protocol, |record| {
                record.reason = broken.map(|broken| broken.as_str().to_owned());
                record.bytes_up = Some(up);
                record.bytes_down = Some(down);
                record.duration = Some(started.elapsed().as_millis() as u64);
            });
        }
        end
    }

    pub(crate) fn judge(&self) -> &Judge {
        &self.admission.judge
    }

    /// Whether the node holds the destination `address`: itself in its canonical form (an
    /// IPv4-mapped address as IPv4), or the IPv4 address a NAT64 prefix embeds.
    pub(crate) fn node_holds(&self, address: IpAddr) -> bool {
        self.judge()
            .denials
            .destination(address)
            .addresses()
            .any(|held| self.upstream.holds(held))
    }

    /// Serves one TCP flow of the guest to its end, in the flow place `permit` the accept took
    /// (or one it takes now). The place is free once the kernel holds nothing of the flow.
    pub async fn serve_tcp<C>(mut self, client: C, permit: Option<Place>) -> FlowEnd
    where
        C: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let _place = match permit.map_or_else(|| self.admission.budget.flows.take(), Ok) {
            Ok(place) => place,
            Err(refusal) => return self.limited(FlowKind::Opaque, refusal),
        };
        let cut = match &self.live {
            Some(live) => live.cut().clone(),
            None => self.admission.cut.clone(),
        };
        let started = Instant::now();
        let end = tokio::select! {
            end = self.tcp(client) => end,
            () = cut.cancelled() => match self.course.relayed.load(Ordering::Relaxed) {
                true => self.course.relayed(Some(Broken::Cut)),
                false => FlowEnd::Cut,
            },
        };
        let protocol = match self.course.tls.load(Ordering::Relaxed) {
            true => AuditProtocol::Tls,
            false => AuditProtocol::Tcp,
        };
        let end = self.ended(protocol, started, end);
        if let Some(live) = self.live.take() {
            let broken = match &end {
                FlowEnd::Relayed { broken, .. } => broken.is_some(),
                _ => self.course.broken.load(Ordering::Relaxed),
            };
            live.close(!broken, STILL).await;
        }
        end
    }

    async fn tcp<C>(&self, mut client: C) -> FlowEnd
    where
        C: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let original = self.original;
        if self.admission.is_listener(original) {
            return self.refused(FlowKind::Opaque, Denial::Protocol("listener"));
        }
        if self.admission.is_export_server(original)
            && let Some(service) = &self.admission.exports
        {
            // The worker serves the export port itself, past every policy.
            self.allowed(FlowKind::Forward, |_| {});
            self.prove(Proof::Node, None);
            let connection = ExportConnection {
                service: Arc::clone(service),
                key: self.admission.key(),
                execution_reads: Arc::clone(&self.admission.export_reads),
                cut: self
                    .live
                    .as_ref()
                    .map_or_else(|| self.admission.cut.clone(), |live| live.cut().clone()),
            };
            connection.serve(client).await;
            return self.course.relayed(None);
        }
        if let Some(forward) = self.admission.forward_of(original).copied() {
            self.allowed(FlowKind::Forward, |_| {});
            return self
                .relay_to(client, forward.host, Vec::new(), Proof::Node)
                .await;
        }
        // A DNS flow is judged by its query and answers, whatever address the guest asked: the
        // worker asks the network's servers, never that address.
        if original.port() == DNS_PORT {
            self.dns_over_tcp(&mut client).await;
            return FlowEnd::Dns;
        }
        if let Err(denial) = self.judge().address(original.ip()) {
            return self.refused(FlowKind::Opaque, denial);
        }
        // Every connect of a flow dials its original destination, so this covers opaque, HTTP
        // and TLS flows alike.
        if self.node_holds(original.ip()) {
            return self.refused(FlowKind::Opaque, Denial::NodeAddress);
        }
        let transport = FlowTransport::Tcp(original.port());
        let authorized = self.judge().by_address(transport, original.ip());
        let by_address = Proof::Address {
            transport,
            destination: original.ip(),
        };
        if !self.judge().policy.inspection {
            return match authorized {
                Ok(()) => {
                    self.allowed(FlowKind::Opaque, |_| {});
                    self.relay_to(client, original, Vec::new(), by_address)
                        .await
                }
                Err(denial) => self.refused(FlowKind::Opaque, denial),
            };
        }

        // An address-authorized flow connects at once, and goes on with that connect whatever its
        // client turns out to speak: a second one would send a second SYN.
        let mut early = authorized.is_ok().then(|| {
            let upstream = Arc::clone(&self.upstream);
            let mark = self.admission.identity.mark;
            let within = self.settings.connect_timeout();
            Connecting::new(self.admission.tasks.spawn(async move {
                tokio::time::timeout(within, upstream.connect(original, mark))
                    .await
                    .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()))
            }))
        });
        let inspect = self.settings.inspect_timeout();
        let mut prefix = Vec::with_capacity(RECOGNITION_BOUND);
        let mut deadline = authorized.is_err().then(|| Instant::now() + inspect);
        let recognition = loop {
            let decided = recognize(&prefix, false);
            if decided != Recognition::NeedMore {
                break decided;
            }
            let mut chunk = [0u8; RECOGNITION_BOUND];
            let room = RECOGNITION_BOUND - prefix.len();
            let read = match (deadline, early.take()) {
                (Some(at), early_connect) => {
                    early = early_connect;
                    match tokio::time::timeout_at(at, client.read(&mut chunk[..room])).await {
                        Ok(read) => read,
                        Err(_) => break recognize(&prefix, true),
                    }
                }
                (None, Some(mut connect)) => {
                    // Idle with no deadline until the first byte.
                    tokio::select! {
                        read = client.read(&mut chunk[..room]) => {
                            early = Some(connect);
                            read
                        }
                        connected = &mut connect => {
                            return match connected {
                                Ok(Ok(upstream)) => self.idle_with_upstream(client, upstream).await,
                                _ => FlowEnd::Unreachable,
                            };
                        }
                    }
                }
                (None, None) => client.read(&mut chunk[..room]).await,
            };
            match read {
                Ok(0) | Err(_) => break recognize(&prefix, true),
                Ok(count) => {
                    prefix.extend_from_slice(&chunk[..count]);
                    if deadline.is_none() {
                        deadline = Some(Instant::now() + inspect);
                    }
                }
            }
        };
        match recognition {
            Recognition::Tls => {
                self.course.tls.store(true, Ordering::Relaxed);
                self.tls(client, prefix, early.take()).await
            }
            Recognition::Http => self.http(client, prefix, early.take()).await,
            Recognition::Opaque | Recognition::NeedMore => match authorized {
                Ok(()) => {
                    self.allowed(FlowKind::Opaque, |_| {});
                    match early.take() {
                        Some(connect) => match connect.await {
                            Ok(Ok(upstream)) => {
                                self.relay_proven(client, upstream, prefix, by_address)
                                    .await
                            }
                            _ => FlowEnd::Unreachable,
                        },
                        None => self.relay_to(client, original, prefix, by_address).await,
                    }
                }
                Err(_) => self.refused(FlowKind::Opaque, Denial::Unrecognized),
            },
        }
    }

    /// An address-authorized flow connected before its client spoke: a server that speaks
    /// first makes it opaque; a client that speaks first is recognized as usual.
    async fn idle_with_upstream<C>(&self, mut client: C, mut upstream: U::Stream) -> FlowEnd
    where
        C: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let mut chunk = [0u8; RECOGNITION_BOUND];
        let mut spoken_first = [0u8; RECOGNITION_BOUND];
        tokio::select! {
            read = upstream.read(&mut spoken_first) => {
                let Ok(spoken) = read else { return FlowEnd::Unreachable };
                self.allowed(FlowKind::Opaque, |_| {});
                if client.write_all(&spoken_first[..spoken]).await.is_err() {
                    return self.course.relayed(Some(Broken::Reset));
                }
                self.course.moved.down.fetch_add(spoken as u64, Ordering::Relaxed);
                let proof = Proof::Address {
                    transport: FlowTransport::Tcp(self.original.port()),
                    destination: self.original.ip(),
                };
                self.relay_proven(client, upstream, Vec::new(), proof).await
            }
            read = client.read(&mut chunk) => {
                let Ok(first) = read else {
                    return self.course.relayed(Some(Broken::Reset));
                };
                if first == 0 {
                    // It only listens: what the server says still goes to it.
                    self.allowed(FlowKind::Opaque, |_| {});
                    let proof = Proof::Address {
                        transport: FlowTransport::Tcp(self.original.port()),
                        destination: self.original.ip(),
                    };
                    return self.relay_proven(client, upstream, Vec::new(), proof).await;
                }
                let mut prefix = chunk[..first].to_vec();
                let deadline = Instant::now() + self.settings.inspect_timeout();
                let recognition = loop {
                    let decided = recognize(&prefix, false);
                    if decided != Recognition::NeedMore {
                        break decided;
                    }
                    let room = RECOGNITION_BOUND - prefix.len();
                    match tokio::time::timeout_at(deadline, client.read(&mut chunk[..room])).await {
                        Ok(Ok(count)) if count > 0 => prefix.extend_from_slice(&chunk[..count]),
                        _ => break recognize(&prefix, true),
                    }
                };
                let ready = Some(Connecting::new(
                    self.admission.tasks.spawn(async move { Ok(upstream) }),
                ));
                match recognition {
                    Recognition::Tls => self.tls(client, prefix, ready).await,
                    Recognition::Http => self.http(client, prefix, ready).await,
                    Recognition::Opaque | Recognition::NeedMore => {
                        self.allowed(FlowKind::Opaque, |_| {});
                        let proof = Proof::Address {
                            transport: FlowTransport::Tcp(self.original.port()),
                            destination: self.original.ip(),
                        };
                        match ready {
                            Some(connect) => match connect.await {
                                Ok(Ok(upstream)) => {
                                    self.relay_proven(client, upstream, prefix, proof).await
                                }
                                _ => FlowEnd::Unreachable,
                            },
                            None => FlowEnd::Unreachable,
                        }
                    }
                }
            }
        }
    }

    async fn tls<C>(
        &self,
        mut client: C,
        mut prefix: Vec<u8>,
        early: Option<Connecting<U::Stream>>,
    ) -> FlowEnd
    where
        C: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let deadline = Instant::now() + self.settings.inspect_timeout();
        let hello = loop {
            match parse_client_hello(&prefix) {
                HelloParse::Hello(hello) => break hello,
                HelloParse::Invalid(reason) => {
                    return self.refused(FlowKind::Tls, Denial::Protocol(reason));
                }
                HelloParse::NeedMore => {}
            }
            let room = CLIENT_HELLO_READ.min(CLIENT_HELLO_BOUND - prefix.len());
            let mut chunk = vec![0u8; room];
            match tokio::time::timeout_at(deadline, client.read(&mut chunk)).await {
                Ok(Ok(count)) if count > 0 => prefix.extend_from_slice(&chunk[..count]),
                _ => return self.refused(FlowKind::Tls, Denial::Protocol("tls_incomplete")),
            }
        };
        let resolved = match &hello.server_name {
            Some(name) => self.resolve(name).await,
            None => Vec::new(),
        };
        match self.judge().tls(&hello, self.original, &resolved) {
            Ok(verified) => {
                let sni = hello.server_name.clone();
                let ech = hello.ech;
                // The name is the one the flow proved; the SNI is what its ClientHello said.
                let proven = verified.as_ref().map(|name| name.as_str().to_owned());
                self.allowed(FlowKind::Tls, |record| {
                    record.name = proven;
                    record.sni = sni;
                    record.ech = ech.then_some(true);
                });
                let transport = FlowTransport::Tcp(self.original.port());
                let destination = self.original.ip();
                let proof = match verified {
                    Some(name) => Proof::Named {
                        transport,
                        destination,
                        name,
                    },
                    None => Proof::Address {
                        transport,
                        destination,
                    },
                };
                match early {
                    Some(connect) => match connect.await {
                        Ok(Ok(upstream)) => {
                            self.relay_proven(client, upstream, prefix, proof).await
                        }
                        _ => FlowEnd::Unreachable,
                    },
                    None => self.relay_to(client, self.original, prefix, proof).await,
                }
            }
            Err(denial) => {
                let sni = hello.server_name.clone();
                let ech = hello.ech;
                self.refused_of(FlowKind::Tls, denial, |record| {
                    record.sni = sni;
                    record.ech = ech.then_some(true);
                })
            }
        }
    }

    pub(crate) async fn resolve(&self, name: &str) -> Vec<std::net::IpAddr> {
        let servers: Arc<[SocketAddr]> = self.judge().policy.dns_servers.clone().into();
        self.resolver
            .resolve(&*self.dns, name, self.original.ip(), servers)
            .await
            .map(|addresses| addresses.to_vec())
            .unwrap_or_default()
    }

    async fn relay_to<C>(
        &self,
        client: C,
        destination: SocketAddr,
        prefix: Vec<u8>,
        proof: Proof,
    ) -> FlowEnd
    where
        C: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let connect = self
            .upstream
            .connect(destination, self.admission.identity.mark);
        match tokio::time::timeout(self.settings.connect_timeout(), connect).await {
            Ok(Ok(upstream)) => self.relay_proven(client, upstream, prefix, proof).await,
            _ => FlowEnd::Unreachable,
        }
    }

    /// Records what the flow proved, with its upstream socket, among the admission's live
    /// sockets.
    fn prove(&self, proof: Proof, upstream: Option<std::os::fd::OwnedFd>) {
        if let Some(live) = &self.live {
            live.prove(proof, upstream);
        }
    }

    /// Relays an authorized flow whose upstream connected, its proof recorded so a live
    /// update can keep it.
    async fn relay_proven<C>(
        &self,
        client: C,
        upstream: U::Stream,
        prefix: Vec<u8>,
        proof: Proof,
    ) -> FlowEnd
    where
        C: AsyncRead + AsyncWrite + Unpin + 'static,
    {
        if self.live.is_some() {
            self.prove(proof, U::descriptor(&upstream));
        }
        self.course.relayed.store(true, Ordering::Relaxed);
        let relayed = relay(client, upstream, prefix, &self.course.moved).await;
        self.course.relayed(relayed.err())
    }

    async fn dns_over_tcp<C>(&self, client: &mut C)
    where
        C: AsyncRead + AsyncWrite + Unpin,
    {
        use tokio::time::timeout;
        loop {
            // No buffer while it waits: a connection costs its sockets alone.
            let Ok(Ok(length)) = timeout(DNS_IDLE, client.read_u16()).await else {
                return;
            };
            let length = usize::from(length);
            if !(MIN_QUERY..=MAX_QUERY).contains(&length) {
                return;
            }
            let mut query = vec![0u8; length];
            let read = timeout(DNS_QUERY, client.read_exact(&mut query)).await;
            if !read.is_ok_and(|read| read.is_ok()) {
                return;
            }
            let Some(answer) = self.answer_dns(&query, false).await else {
                return;
            };
            let Ok(length) = u16::try_from(answer.len()) else {
                return;
            };
            let mut framed = Vec::with_capacity(answer.len() + 2);
            framed.extend_from_slice(&length.to_be_bytes());
            framed.extend_from_slice(&answer);
            let written = timeout(DNS_IDLE, client.write_all(&framed)).await;
            if !written.is_ok_and(|written| written.is_ok()) {
                return;
            }
        }
    }

    /// Answers one guest DNS query (over UDP where `udp`): the upstream's answer judged, or
    /// `REFUSED`; `None` for a message that is no query at all.
    pub async fn answer_dns(&self, message: &[u8], udp: bool) -> Option<Vec<u8>> {
        let query = dns::parse_query(message).ok()?;
        let judge = self.judge();
        let name = match judge.dns_query(&query) {
            Ok(name) => name,
            Err(refusal) => {
                self.refused(FlowKind::Dns, Denial::Protocol(refusal.as_str()));
                return Some(dns::refused(message, &query));
            }
        };
        let servers = &judge.policy.dns_servers;
        let asked = ask_in_order(
            servers,
            self.settings.dns_resolver,
            self.settings.dns_timeout(),
            |server| {
                let transport = Arc::clone(&self.dns);
                let message = message.to_vec();
                async move {
                    if udp {
                        transport.udp(server, &message).await
                    } else {
                        transport.tcp(server, &message).await
                    }
                }
            },
        )
        .await;
        let Ok((answer, _server)) = asked else {
            self.refused(FlowKind::Dns, Denial::Protocol("dns_unanswered"));
            return Some(dns::refused(message, &query));
        };
        match judge.dns_answer(message, &query, &name, &answer, udp) {
            Ok(answer) => {
                let addresses = dns::parse_response(&answer)
                    .map(|response| {
                        dns::answer_addresses(&response)
                            .map(|address| address.to_string())
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                let queried = name.as_str().to_owned();
                self.allowed(FlowKind::Dns, |record| {
                    record.name = Some(queried);
                    record.answers = Some(addresses);
                });
                Some(answer)
            }
            Err(refusal) => {
                self.refused(FlowKind::Dns, Denial::Protocol(refusal.as_str()));
                Some(dns::refused(message, &query))
            }
        }
    }
}

#[cfg(test)]
#[path = "flow.test.rs"]
pub(crate) mod tests;

fn protocol_of(kind: FlowKind) -> AuditProtocol {
    match kind {
        FlowKind::Dns => AuditProtocol::Dns,
        FlowKind::Http => AuditProtocol::Http,
        FlowKind::Tls => AuditProtocol::Tls,
        FlowKind::Udp => AuditProtocol::Udp,
        FlowKind::Opaque | FlowKind::Forward => AuditProtocol::Tcp,
    }
}

fn unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}
