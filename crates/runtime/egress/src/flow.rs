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

use agentrun_network_policy::{Audit, DomainName, FlowTransport};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tokio_util::task::AbortOnDropHandle;

use crate::admission::Admission;
use crate::audit::{AuditDecision, AuditEvent, AuditLog, AuditProtocol, AuditRecord};
use crate::cache::{DnsTransport, Resolution, Resolver};
use crate::dns::{self, DnsRefusal};
use crate::exports::ExportConnection;
use crate::judge::{Denial, Judge, VerifiedName};
use crate::live::{Dial, LiveFlowGuard, Proof};
use crate::metrics::{
    DnsOutcome, FlowDecision, FlowKind, METRICS, RelayOutcome, count, count_connect,
};
use crate::places::{FlowRefusal, Place};
use crate::recognize::{RECOGNITION_BOUND, Recognition, recognize};
use crate::relay::{Broken, Moved, STILL, relay};
use crate::servers::{ask_in_order, check_server};
use crate::settings::WorkerSettings;
use crate::tls::{
    CLIENT_HELLO_BOUND, CLIENT_HELLO_READ, ClientHello, HelloParse, parse_client_hello,
};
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

    /// Connects to `destination` with the mark of `dial`, which holds the socket before it
    /// connects.
    fn connect(
        &self,
        destination: SocketAddr,
        dial: Dial,
    ) -> impl Future<Output = io::Result<Self::Stream>> + Send;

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
    /// It dialed its destination, which its address allows, before anything else was known of it.
    dialed: AtomicBool,
    /// It, or a request on it, was allowed or refused.
    decided: AtomicBool,
    /// Its end is to be recorded: it was allowed, and no HTTP request of it.
    open: AtomicBool,
    /// Its relay began.
    relayed: AtomicBool,
    /// What its relay moved.
    pub(crate) moved: Moved,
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
        let binding = self.admission.binding();
        let logged = binding.denial_log.lock().admit(Instant::now());
        match logged {
            Some(held_back) => tracing::info!(
                sandbox = %binding.identity.sandbox_id,
                destination = %self.original,
                reason = denial.as_str(),
                held_back,
                "a flow was refused"
            ),
            None => METRICS.denial_log_held_total.inc(),
        }
        self.course.decided.store(true, Ordering::Relaxed);
        self.record(AuditEvent::Decision, protocol_of(kind), |record| {
            record.decision = Some(AuditDecision::Deny);
            record.reason = Some(denial.as_str());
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
                FlowRefusal::SandboxEchoes => FlowDecision::SandboxEchoes,
            },
        );
        self.course.decided.store(true, Ordering::Relaxed);
        let binding = self.admission.binding();
        let logged = binding.denial_log.lock().admit(Instant::now());
        let Some(held_back) = logged else {
            METRICS.denial_log_held_total.inc();
            return FlowEnd::Refused(denial);
        };
        tracing::info!(
            sandbox = %binding.identity.sandbox_id,
            destination = %self.original,
            reason = denial.as_str(),
            held_back,
            "a flow got no place"
        );
        self.record(AuditEvent::Decision, protocol_of(kind), |record| {
            record.decision = Some(AuditDecision::Limited);
            record.reason = Some(denial.as_str());
        });
        FlowEnd::Refused(denial)
    }

    /// Counts and audits an allowed flow or request.
    pub(crate) fn allowed(&self, kind: FlowKind, fill: impl FnOnce(&mut AuditRecord)) {
        count(kind, FlowDecision::Allowed);
        self.course.decided.store(true, Ordering::Relaxed);
        // A query is over with its decision, and a request has an end of its own.
        if !matches!(kind, FlowKind::Dns | FlowKind::Http) {
            self.course.open.store(true, Ordering::Relaxed);
        }
        self.record(AuditEvent::Decision, protocol_of(kind), |record| {
            record.decision = Some(AuditDecision::Allow);
            fill(record);
        });
    }

    /// Whether the flow's records are kept.
    pub(crate) fn is_audited(&self) -> bool {
        self.audit.is_some() && self.admission.binding().judge.policy.audit() != Audit::None
    }

    /// Queues a record where the policy audits; a flow that is not audited builds none.
    pub(crate) fn record(
        &self,
        event: AuditEvent,
        protocol: AuditProtocol,
        fill: impl FnOnce(&mut AuditRecord),
    ) {
        let Some(audit) = &self.audit else { return };
        let binding = self.admission.binding();
        if binding.judge.policy.audit() == Audit::None {
            return;
        }
        let subject = binding.subject.clone();
        let mut record = AuditRecord::new(event, protocol, self.flow, subject, unix_ms());
        record.ip = Some(self.original.ip());
        // ICMP has no ports.
        record.port = (protocol != AuditProtocol::Icmp).then_some(self.original.port());
        fill(&mut record);
        audit.record(record);
    }

    /// Audits the end of a flow or session that was allowed, once.
    pub(crate) fn ended(
        &self,
        protocol: AuditProtocol,
        started: Instant,
        reason: Option<&'static str>,
    ) {
        if !self.course.open.swap(false, Ordering::Relaxed) {
            return;
        }
        let moved = &self.course.moved;
        self.record(AuditEvent::End, protocol, |record| {
            record.reason = reason;
            record.bytes_up = Some(moved.up.load(Ordering::Relaxed));
            record.bytes_down = Some(moved.down.load(Ordering::Relaxed));
            record.duration = Some(started.elapsed().as_millis() as u64);
        });
    }

    /// Counts and audits the end `end` of a TCP flow.
    fn tcp_ended(&self, started: Instant, end: &FlowEnd) {
        let reason = match end {
            FlowEnd::Relayed { broken, .. } => {
                METRICS
                    .relays_total
                    .with(match broken {
                        None => RelayOutcome::Whole,
                        Some(Broken::Reset) => RelayOutcome::Reset,
                        Some(Broken::Stalled) => RelayOutcome::Stalled,
                        Some(Broken::Cut) => RelayOutcome::Cut,
                    })
                    .inc();
                broken.map(Broken::as_str)
            }
            FlowEnd::Unreachable => Some("unreachable"),
            FlowEnd::Cut => Some(Broken::Cut.as_str()),
            FlowEnd::Refused(_) | FlowEnd::Dns | FlowEnd::Http => None,
        };
        // Its destination heard of it, whatever the guest did not say.
        let course = &self.course;
        if course.dialed.load(Ordering::Relaxed) && !course.decided.load(Ordering::Relaxed) {
            self.allowed(FlowKind::Opaque, |_| {});
        }
        let protocol = match course.tls.load(Ordering::Relaxed) {
            true => AuditProtocol::Tls,
            false => AuditProtocol::Tcp,
        };
        self.ended(protocol, started, reason);
    }

    /// What ends the flow: its admission's end, or a live update that denies it.
    fn cut(&self) -> &CancellationToken {
        match &self.live {
            Some(live) => live.cut(),
            None => &self.admission.cut,
        }
    }

    /// Whether the flow was ended so.
    pub(crate) fn is_cut(&self) -> bool {
        self.cut().is_cancelled()
    }

    /// How the flow is judged now.
    pub(crate) fn judge(&self) -> Judge {
        self.admission.binding().judge.clone()
    }

    /// Waits for the end of a live update that is under way, before a verdict: the policy that
    /// stands then gives it.
    pub(crate) async fn ready(&self) {
        let within = self.settings.connect_timeout();
        self.admission.sockets.ready(within).await;
    }

    /// Records what the flow proved, among the admission's live flows.
    pub(crate) fn prove(&self, proof: Proof) {
        if let Some(live) = &self.live {
            live.prove(proof);
        }
    }

    /// With what the flow's upstream sockets are made.
    pub(crate) fn dial(&self) -> Dial {
        match &self.live {
            Some(live) => live.dial(),
            None => Dial::alone(self.admission.mark()),
        }
    }

    /// Whether a live update closed the upstream connection the flow had.
    pub(crate) fn is_left_behind(&self) -> bool {
        self.live.as_ref().is_some_and(|live| live.is_left_behind())
    }

    /// That the flow reached its destination, and proved nothing it goes by there.
    pub(crate) fn reached(&self) -> Proof {
        Proof::Reached {
            transport: FlowTransport::Tcp(self.original.port()),
            destination: self.original.ip(),
        }
    }

    /// The proof of a flow whose verdict rests on its destination and the name it verified there,
    /// if it did.
    pub(crate) fn verified(&self, name: Option<VerifiedName>) -> Proof {
        let transport = FlowTransport::Tcp(self.original.port());
        let destination = self.original.ip();
        match name {
            Some(name) => Proof::Named {
                transport,
                destination,
                name,
            },
            None => Proof::Address {
                transport,
                destination,
            },
        }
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
        let cut = self.cut().clone();
        let started = Instant::now();
        let end = tokio::select! {
            end = self.tcp(client) => end,
            () = cut.cancelled() => match self.course.relayed.load(Ordering::Relaxed) {
                true => self.course.relayed(Some(Broken::Cut)),
                false => FlowEnd::Cut,
            },
        };
        self.tcp_ended(started, &end);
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
        self.ready().await;
        if self.admission.is_listener(original) {
            return self.refused(FlowKind::Opaque, Denial::Protocol("listener"));
        }
        if let Some(service) = self.admission.export_server(original) {
            // The worker serves the export port itself, past every policy.
            self.allowed(FlowKind::Export, |_| {});
            self.prove(Proof::Node);
            let connection = ExportConnection {
                service,
                key: self.admission.key(),
                execution_reads: Arc::clone(&self.admission.export_reads),
                cut: self.cut().clone(),
            };
            self.course.relayed.store(true, Ordering::Relaxed);
            let served = connection.serve(client, &self.course.moved).await;
            return self.course.relayed(served.err());
        }
        if let Some(forward) = self.admission.forward_of(original) {
            self.allowed(FlowKind::Forward, |_| {});
            self.prove(Proof::Node);
            let dial = self.dial().to_own_server();
            return match self.reach_with(dial, forward.host).await {
                Ok(upstream) => self.relay(client, upstream, Vec::new()).await,
                Err(_) => FlowEnd::Unreachable,
            };
        }
        // A DNS flow is judged by its query and answers, whatever address the guest asked: the
        // worker asks the network's servers, never that address.
        if original.port() == DNS_PORT {
            self.dns_over_tcp(&mut client).await;
            return FlowEnd::Dns;
        }
        let judge = self.judge();
        if let Err(denial) = judge.address(original.ip()) {
            return self.refused(FlowKind::Opaque, denial);
        }
        // Every connect of a flow dials its original destination, so this covers opaque, HTTP
        // and TLS flows alike.
        if self.node_holds(original.ip()) {
            return self.refused(FlowKind::Opaque, Denial::NodeAddress);
        }
        let transport = FlowTransport::Tcp(original.port());
        let authorized = judge.by_address(transport, original.ip());
        if !judge.policy.inspection {
            return match authorized {
                Ok(()) => {
                    self.allowed(FlowKind::Opaque, |_| {});
                    self.prove(self.verified(None));
                    self.relay_to(client, None, original, Vec::new()).await
                }
                Err(denial) => self.refused(FlowKind::Opaque, denial),
            };
        }

        // An address-authorized flow connects at once, and goes on with that connect whatever its
        // client turns out to speak: a second one would send a second SYN.
        let mut early = authorized.is_ok().then(|| {
            let upstream = Arc::clone(&self.upstream);
            self.prove(self.reached());
            self.course.dialed.store(true, Ordering::Relaxed);
            let dial = self.dial();
            let within = self.settings.connect_timeout();
            Connecting::new(self.admission.tasks.spawn(async move {
                let connected = tokio::time::timeout(within, upstream.connect(original, dial))
                    .await
                    .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()));
                count_connect(&connected);
                connected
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
            Recognition::Opaque | Recognition::NeedMore => {
                self.opaque(client, prefix, early.take()).await
            }
        }
    }

    /// A flow that is neither HTTP nor TLS, judged by its destination, by the policy that stands
    /// once it is known to be that.
    async fn opaque<C>(
        &self,
        client: C,
        prefix: Vec<u8>,
        early: Option<Connecting<U::Stream>>,
    ) -> FlowEnd
    where
        C: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        self.ready().await;
        let transport = FlowTransport::Tcp(self.original.port());
        match self.judge().by_address(transport, self.original.ip()) {
            Ok(()) => {
                self.allowed(FlowKind::Opaque, |_| {});
                self.prove(self.verified(None));
                self.relay_to(client, early, self.original, prefix).await
            }
            Err(_) => self.refused(FlowKind::Opaque, Denial::Unrecognized),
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
                // Where a live update denied the address, nothing of the guest went there.
                if self.is_left_behind() {
                    self.course.broken.store(true, Ordering::Relaxed);
                    return FlowEnd::Cut;
                }
                self.allowed(FlowKind::Opaque, |_| {});
                self.prove(self.verified(None));
                if client.write_all(&spoken_first[..spoken]).await.is_err() {
                    return self.course.relayed(Some(Broken::Reset));
                }
                self.course.moved.down.fetch_add(spoken as u64, Ordering::Relaxed);
                self.relay(client, upstream, Vec::new()).await
            }
            read = client.read(&mut chunk) => {
                let Ok(first) = read else {
                    return self.course.relayed(Some(Broken::Reset));
                };
                if first == 0 {
                    // It only listens: what the server says still goes to it.
                    let ready = Connecting::new(tokio::spawn(async move { Ok(upstream) }));
                    return self.opaque(client, Vec::new(), Some(ready)).await;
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
                    Recognition::Tls => {
                        self.course.tls.store(true, Ordering::Relaxed);
                        self.tls(client, prefix, ready).await
                    }
                    Recognition::Http => self.http(client, prefix, ready).await,
                    Recognition::Opaque | Recognition::NeedMore => {
                        self.opaque(client, prefix, ready).await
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
        match self.verify_tls(&hello).await {
            Ok(verified) => {
                // The name is the one the flow proved; the SNI is what its ClientHello said.
                self.allowed(FlowKind::Tls, |record| {
                    let proven = verified.as_ref();
                    record.name = proven.map(|proven| proven.name.as_str().to_owned());
                    record.sni = hello.server_name;
                    record.ech = hello.ech.then_some(true);
                });
                self.prove(self.verified(verified));
                self.relay_to(client, early, self.original, prefix).await
            }
            Err(denial) => self.refused_of(FlowKind::Tls, denial, |record| {
                record.sni = hello.server_name;
                record.ech = hello.ech.then_some(true);
            }),
        }
    }

    /// The name a ClientHello claims, verified, by the policy that stands once it is resolved.
    async fn verify_tls(&self, hello: &ClientHello) -> Result<Option<VerifiedName>, Denial> {
        self.ready().await;
        let name = self.judge().claimed_tls(hello)?;
        let resolved = match &name {
            Some(name) => self.resolve(name).await,
            None => Arc::default(),
        };
        self.ready().await;
        self.judge().named(name.as_ref(), self.original, &resolved)
    }

    /// What a name that may be asked about resolves to; nothing where it does not.
    pub(crate) async fn resolve(&self, name: &DomainName) -> Arc<Resolution> {
        let judge = self.judge();
        let servers = &judge.policy.dns_servers;
        let family = self.original.ip();
        let resolved = (self.resolver)
            .resolve(&*self.dns, name, family, servers, || {
                self.permitted_servers(&judge)
            })
            .await;
        resolved.unwrap_or_default()
    }

    /// The network's DNS servers that may be asked now: the node may have come to hold the address
    /// of one since the admission. None where the network names servers and may ask none of them:
    /// the node's own resolver is not to hear its names then.
    fn permitted_servers(&self, judge: &Judge) -> Option<Arc<[SocketAddr]>> {
        let servers = &judge.policy.dns_servers;
        let permitted = |server: &SocketAddr| {
            let holds = |address| self.upstream.holds(address);
            let Err(refusal) = check_server(*server, &judge.denials, holds) else {
                return true;
            };
            let denial = Denial::Protocol(refusal.reason());
            self.refused_of(FlowKind::Dns, denial, |record| {
                record.ip = Some(server.ip());
                record.port = Some(server.port());
            });
            false
        };
        let permitted: Vec<SocketAddr> = servers.iter().copied().filter(permitted).collect();
        if permitted.len() == servers.len() {
            return Some(Arc::clone(servers));
        }
        (!permitted.is_empty()).then(|| permitted.into())
    }

    /// Relays a flow that proved where it may go to `destination`: over the connect `early` that
    /// it began with, or over one of its own.
    async fn relay_to<C>(
        &self,
        client: C,
        early: Option<Connecting<U::Stream>>,
        destination: SocketAddr,
        prefix: Vec<u8>,
    ) -> FlowEnd
    where
        C: AsyncRead + AsyncWrite + Unpin + 'static,
    {
        // The early one may have been closed by a live update since.
        let reached = match early.filter(|_| !self.is_left_behind()) {
            Some(connect) => connect.await.map_err(io::Error::other).flatten(),
            None => self.reach(destination).await,
        };
        match reached {
            Ok(upstream) => self.relay(client, upstream, prefix).await,
            Err(_) => FlowEnd::Unreachable,
        }
    }

    /// Connects to `destination`, within the bound of a connect.
    pub(crate) async fn reach(&self, destination: SocketAddr) -> io::Result<U::Stream> {
        self.reach_with(self.dial(), destination).await
    }

    async fn reach_with(&self, dial: Dial, destination: SocketAddr) -> io::Result<U::Stream> {
        let connect = self.upstream.connect(destination, dial);
        let connected = tokio::time::timeout(self.settings.connect_timeout(), connect)
            .await
            .unwrap_or_else(|_| Err(io::ErrorKind::TimedOut.into()));
        count_connect(&connected);
        connected
    }

    /// Relays an authorized flow whose upstream connected.
    async fn relay<C>(&self, client: C, upstream: U::Stream, prefix: Vec<u8>) -> FlowEnd
    where
        C: AsyncRead + AsyncWrite + Unpin + 'static,
    {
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
        let refused = |reason, outcome| {
            METRICS.dns_queries_total.with(outcome).inc();
            self.refused_of(FlowKind::Dns, Denial::Protocol(reason), |record| {
                record.name = Some(query.question.name.clone());
            });
            Some(dns::refused(message, &query))
        };
        self.ready().await;
        let judge = self.judge();
        let name = match judge.dns_query(&query) {
            Ok(name) => name,
            Err(refusal) => return refused(refusal.as_str(), refusal.outcome()),
        };
        let Some(servers) = self.permitted_servers(&judge) else {
            let refusal = DnsRefusal::Servers;
            return refused(refusal.as_str(), refusal.outcome());
        };
        let transport = &*self.dns;
        let asked = ask_in_order(
            &servers,
            self.settings.dns_resolver,
            self.settings.dns_timeout(),
            |server| async move {
                match udp {
                    true => transport.udp(server, message).await,
                    false => transport.tcp(server, message).await,
                }
            },
        )
        .await;
        let Ok((answer, _server)) = asked else {
            return refused("dns_unanswered", DnsOutcome::Unanswered);
        };
        match judge.dns_answer(message, &query, &name, answer, udp) {
            Ok(answered) => {
                METRICS.dns_queries_total.with(DnsOutcome::Answered).inc();
                self.allowed(FlowKind::Dns, |record| {
                    record.name = Some(name.as_str().to_owned());
                    record.answers = Some(answered.addresses);
                });
                Some(answered.message)
            }
            Err(refusal) => refused(refusal.as_str(), refusal.outcome()),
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
        FlowKind::Icmp => AuditProtocol::Icmp,
        FlowKind::Opaque | FlowKind::Forward | FlowKind::Export => AuditProtocol::Tcp,
    }
}

fn unix_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}
