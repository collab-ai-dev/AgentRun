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

use agentrun_network_policy::{Audit, FlowTransport};
use bytes::Bytes;
use http::{Request, Response};
use http_body_util::BodyExt;
use http_body_util::combinators::BoxBody;
use hyper::body::Incoming;
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::time::Instant;
use tokio_util::task::AbortOnDropHandle;

use crate::admission::Admission;
use crate::audit::{AuditDecision, AuditEvent, AuditLog, AuditProtocol, AuditRecord, AuditSubject};
use crate::cache::{DnsTransport, Resolver};
use crate::dns;
use crate::exports::ExportConnection;
use crate::http1::{self, RequestHost};
use crate::judge::{Denial, Judge};
use crate::live::{LiveFlowGuard, Proof};
use crate::metrics::{FlowDecision, FlowKind, METRICS, count};
use crate::places::{FlowRefusal, Place};
use crate::recognize::{RECOGNITION_BOUND, Recognition, recognize};
use crate::relay::{Broken, Moved, STILL, relay};
use crate::servers::ask_in_order;
use crate::settings::WorkerSettings;
use crate::tls::{CLIENT_HELLO_BOUND, CLIENT_HELLO_READ, HelloParse, parse_client_hello};

/// The DNS port.
pub const DNS_PORT: u16 = 53;

/// The most bytes the HTTP library buffers on each side of an inspected connection, and so the
/// longest head of a request: its own default is three times that.
pub const HTTP_BUFFER_BYTES: usize = 128 * 1024;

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
type Connecting<S> = AbortOnDropHandle<io::Result<S>>;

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
    broken: Arc<AtomicBool>,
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
    fn refused_of(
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

    async fn resolve(&self, name: &str) -> Vec<std::net::IpAddr> {
        let servers: Arc<[SocketAddr]> = self.judge().policy.dns_servers.clone().into();
        self.resolver
            .resolve(&*self.dns, name, self.original.ip(), servers)
            .await
            .map(|addresses| addresses.to_vec())
            .unwrap_or_default()
    }

    async fn http<C>(
        &self,
        client: C,
        prefix: Vec<u8>,
        early: Option<Connecting<U::Stream>>,
    ) -> FlowEnd
    where
        C: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        // The library's buffers of both sides beside the sockets': twice what a place stands for.
        let _second = match self.admission.budget.flows.take() {
            Ok(permit) => permit,
            Err(refusal) => return self.limited(FlowKind::Http, refusal),
        };
        let upstream = match early {
            Some(connect) => connect.await.ok().and_then(Result::ok),
            None => None,
        };
        let state = Arc::new(tokio::sync::Mutex::new(HttpUpstream::<U> {
            sender: None,
            driver: None,
            stream: upstream,
        }));
        let service = hyper::service::service_fn(move |request: Request<Incoming>| {
            let state = Arc::clone(&state);
            async move { Ok::<_, std::convert::Infallible>(self.request(request, &state).await) }
        });
        let _ = hyper::server::conn::http1::Builder::new()
            .half_close(true)
            .max_buf_size(HTTP_BUFFER_BYTES)
            .serve_connection(TokioIo::new(Prefixed::new(prefix, client)), service)
            .await;
        FlowEnd::Http
    }

    async fn request(
        &self,
        request: Request<Incoming>,
        state: &tokio::sync::Mutex<HttpUpstream<U>>,
    ) -> Response<BoxBody<Bytes, hyper::Error>> {
        let (mut head, body) = request.into_parts();
        let claim =
            match http1::check_request(&head.method, &head.uri, head.version, &mut head.headers) {
                Ok(claim) => claim,
                Err(refusal) => {
                    self.refused(FlowKind::Http, Denial::Protocol(refusal.as_str()));
                    return answer(http::StatusCode::BAD_REQUEST, refusal.as_str());
                }
            };
        let resolved = match &claim.host {
            RequestHost::Name(name) => self.resolve(name.as_str()).await,
            RequestHost::Address(_) => Vec::new(),
        };
        // The name a request's record carries is its normalized host; an address literal is
        // the record's address and no name.
        let host = match &claim.host {
            RequestHost::Name(name) => Some(name.as_str().to_owned()),
            RequestHost::Address(_) => None,
        };
        let (method, path) = (head.method.to_string(), head.uri.path().to_owned());
        if let Err(denial) = self.judge().http(&claim, self.original, &resolved) {
            self.refused_of(FlowKind::Http, denial, |record| {
                record.name = host;
                record.method = Some(method);
                record.path = Some(path);
            });
            return answer(http::StatusCode::FORBIDDEN, denial.as_str());
        }
        let full = self.judge().policy.audit() == Audit::Full;
        let names: Option<Vec<String>> = full.then(|| {
            head.headers
                .keys()
                .map(|name| name.as_str().to_owned())
                .collect()
        });
        self.allowed(FlowKind::Http, |record| {
            record.name = host;
            record.method = Some(method);
            record.path = Some(path);
            record.headers = names;
        });
        head.uri = match claim.target.parse() {
            Ok(uri) => uri,
            Err(_) => return answer(http::StatusCode::BAD_REQUEST, "http_target"),
        };
        // Request trailers are discarded: only the data frames go on.
        let body = DataOnly(body).boxed();
        let outbound = Request::from_parts(head, body);
        let mut upstream = state.lock().await;
        // A connection that its upstream ends after an answer may not be known to be closed yet:
        // it says so once it is asked to take a request.
        let ready = match upstream.sender.as_mut() {
            Some(sender) => tokio::time::timeout(self.settings.connect_timeout(), sender.ready())
                .await
                .is_ok_and(|ready| ready.is_ok()),
            None => false,
        };
        if !ready {
            upstream.sender = None;
            upstream.driver = None;
            let stream = match upstream.stream.take() {
                Some(stream) => stream,
                None => {
                    let connect = self
                        .upstream
                        .connect(self.original, self.admission.identity.mark);
                    match tokio::time::timeout(self.settings.connect_timeout(), connect).await {
                        Ok(Ok(stream)) => stream,
                        _ => return answer(http::StatusCode::BAD_GATEWAY, "upstream_unreachable"),
                    }
                }
            };
            if let Some(live) = &self.live {
                live.hold(U::descriptor(&stream));
            }
            let connecting = hyper::client::conn::http1::Builder::new()
                .max_buf_size(HTTP_BUFFER_BYTES)
                .handshake(TokioIo::new(stream));
            match connecting.await {
                Ok((sender, connection)) => {
                    upstream.driver = Some(AbortOnDropHandle::new(
                        self.admission.tasks.spawn(connection),
                    ));
                    upstream.sender = Some(sender);
                }
                Err(_) => return answer(http::StatusCode::BAD_GATEWAY, "upstream_unreachable"),
            }
        }
        let Some(sender) = upstream.sender.as_mut() else {
            return answer(http::StatusCode::BAD_GATEWAY, "upstream_unreachable");
        };
        match sender.send_request(outbound).await {
            Ok(response) => {
                let (mut head, body) = response.into_parts();
                // The version is this hop's: an upstream's HTTP/1.0 would end the guest's
                // connection.
                head.version = http::Version::HTTP_11;
                http1::response_headers(&mut head.headers);
                // An answer that breaks off must not look whole to the guest.
                let broken = Arc::clone(&self.course.broken);
                let body = body.map_err(move |error| {
                    broken.store(true, Ordering::Relaxed);
                    error
                });
                Response::from_parts(head, body.boxed())
            }
            Err(_) => answer(http::StatusCode::BAD_GATEWAY, "upstream_failed"),
        }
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
        loop {
            let Ok(length) = client.read_u16().await else {
                return;
            };
            let mut query = vec![0u8; usize::from(length)];
            if client.read_exact(&mut query).await.is_err() {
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
            if client.write_all(&framed).await.is_err() {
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

/// A body with its trailers discarded.
struct DataOnly<B>(B);

impl<B: hyper::body::Body<Data = Bytes> + Unpin> hyper::body::Body for DataOnly<B> {
    type Data = Bytes;
    type Error = B::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<hyper::body::Frame<Bytes>, B::Error>>> {
        loop {
            match Pin::new(&mut self.0).poll_frame(cx) {
                Poll::Ready(Some(Ok(frame))) if !frame.is_data() => continue,
                other => return other,
            }
        }
    }

    fn is_end_stream(&self) -> bool {
        self.0.is_end_stream()
    }
}

/// The upstream side of an inspected HTTP connection.
struct HttpUpstream<U: Upstream> {
    sender: Option<hyper::client::conn::http1::SendRequest<BoxBody<Bytes, hyper::Error>>>,
    /// The task that carries the connection of `sender`. It ends with the guest's connection,
    /// whatever the upstream does: a server that stops reading would keep it, its socket and
    /// its buffers, while the flow's places are free again.
    driver: Option<AbortOnDropHandle<Result<(), hyper::Error>>>,
    stream: Option<U::Stream>,
}

fn answer(
    status: http::StatusCode,
    reason: &'static str,
) -> Response<BoxBody<Bytes, hyper::Error>> {
    let body = http_body_util::Full::new(Bytes::from_static(reason.as_bytes()))
        .map_err(|never| match never {})
        .boxed();
    let mut response = Response::new(body);
    *response.status_mut() = status;
    response
}

#[cfg(test)]
#[path = "flow.test.rs"]
mod tests;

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
