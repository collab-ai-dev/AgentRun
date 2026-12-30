//! The consumer: kept HTTP/2 connections to providers, and the provider as a source of the
//! range broker.
//!
//! 1. A node keeps at most 2 connections to each provider endpoint; range, root and document
//!    reads share them.
//! 2. A read takes the kept connection with fewer reads in flight; the node dials another only
//!    while each kept one has a read in flight.
//! 3. A dial connects to every address the provider states at once; the first connection whose
//!    handshake proves the key the read names carries HTTP/2.
//! 4. A connection unused for 30 s is let go; one a read failed on is let go too.
//! 5. A node has at most the reads in flight to one provider that the provider last granted it
//!    (`concurrency_limit` before the first answer); a read past it is answered busy by the
//!    node itself, with no round trip. Every answer carries the grant to the record by which the
//!    broker chooses among its providers.
//! 6. A range's bytes go on to the broker as they arrive: a guest has its first chunk before the
//!    last byte was sent, and a body cut in the middle leaves the bytes before the cut.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use agentrun_artifact_format::ObjectName;
use agentrun_remote_reads::{
    BoxFuture, FetchRequest, Holder, PeerEndpoint, PeerSources, Priority, RemoteSource, SourceBody,
    SourceFailure, SourceFault, SourceKind,
};
use bytes::{Buf, Bytes, BytesMut};
use http::{Method, Request, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::client::conn::http2::SendRequest;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use parking_lot::Mutex;
use prost::Message;
use tokio::net::TcpStream;
use tokio::time::Instant;
use tokio_rustls::TlsConnector;

use super::identity::{ALPN, RangeIdentity, parse_endpoint_id, server_name};
use super::server::{DOCUMENT_PATH, RANGE_PATH, ROOT_PATH};
use super::wire::{
    DocumentAnswer, DocumentRead, Ends, RangeAnswer, RangePriority, RangeRead, ReadStatus,
    RootAnswer, RootRead, version,
};
use crate::error::RemoteError;
use crate::metrics::METRICS;

/// How a consumer behaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientSettings {
    /// Kept connections to one provider.
    pub per_provider: usize,
    /// A kept connection unused this long is let go.
    pub idle: Duration,
    /// How long a dial may take.
    pub dial_wait: Duration,
    /// Reads in flight to a provider before its first answer.
    pub concurrency_limit: u32,
    /// How often each end pings.
    pub ping: Duration,
}

impl Default for ClientSettings {
    fn default() -> Self {
        ClientSettings {
            per_provider: 2,
            idle: Duration::from_secs(30),
            dial_wait: Duration::from_secs(5),
            concurrency_limit: 8,
            ping: Duration::from_secs(10),
        }
    }
}

/// The largest answer body a consumer takes: a document and its header.
const MAX_ANSWER_BYTES: usize = (16 << 20) + (64 << 10);
/// The largest header of a range's answer.
const MAX_HEAD_BYTES: usize = 64 << 10;

#[derive(Debug)]
struct Kept {
    sender: SendRequest<Full<Bytes>>,
    in_flight: AtomicUsize,
    broken: Arc<AtomicBool>,
    last_used: Mutex<Instant>,
}

impl Kept {
    fn usable(&self) -> bool {
        !self.broken.load(Ordering::Acquire) && !self.sender.is_closed()
    }
}

#[derive(Debug)]
struct Pool {
    kept: Vec<Arc<Kept>>,
    granted: u32,
    reads: u32,
}

/// A read in flight to a provider: it counts against the provider's grant until dropped.
#[derive(Debug)]
struct Turn {
    client: Arc<PeerClient>,
    endpoint: String,
}

impl Drop for Turn {
    fn drop(&mut self) {
        if let Some(pool) = self.client.pools.lock().get_mut(&self.endpoint) {
            pool.reads = pool.reads.saturating_sub(1);
        }
    }
}

#[derive(Debug)]
struct InFlight(Arc<Kept>);

impl Drop for InFlight {
    fn drop(&mut self) {
        self.0.in_flight.fetch_sub(1, Ordering::AcqRel);
        *self.0.last_used.lock() = Instant::now();
    }
}

/// The consumer side of the peer endpoint.
#[derive(Debug)]
pub struct PeerClient {
    identity: RangeIdentity,
    node_instance: String,
    settings: ClientSettings,
    pools: Mutex<HashMap<String, Pool>>,
}

/// What a read came to at the transport.
#[derive(Debug)]
pub enum PeerFailure {
    /// The provider answered busy, `granted` what it grants this node, or this node holds its
    /// grant spent and asked nothing.
    Busy { granted: Option<u32> },
    /// The provider refused; `retryable` where it could not read what it holds.
    Refused { reason: String, retryable: bool },
    /// The exchange failed: a dial, a handshake, a stream, a status other than 200.
    Transport(String),
}

impl From<PeerFailure> for RemoteError {
    fn from(failure: PeerFailure) -> Self {
        match failure {
            PeerFailure::Busy { .. } => RemoteError::Peer {
                reason: "the peer is busy".into(),
                retryable: true,
                location: snafu::location!(),
            },
            PeerFailure::Refused { reason, retryable } => RemoteError::Peer {
                reason,
                retryable,
                location: snafu::location!(),
            },
            PeerFailure::Transport(reason) => RemoteError::Peer {
                reason,
                retryable: true,
                location: snafu::location!(),
            },
        }
    }
}

impl PeerClient {
    /// A consumer of identity `identity`, node incarnation `node_instance`.
    pub fn new(
        identity: RangeIdentity,
        node_instance: String,
        settings: ClientSettings,
    ) -> Arc<Self> {
        Arc::new(PeerClient {
            identity,
            node_instance,
            settings,
            pools: Mutex::new(HashMap::new()),
        })
    }

    /// The ends of a read of `peer`.
    pub fn ends(&self, peer: &PeerEndpoint) -> Ends {
        let provider = peer.provider();
        Ends {
            consumer_endpoint: self.identity.endpoint_id(),
            consumer_node_instance: self.node_instance.clone(),
            provider_endpoint: provider.endpoint,
            provider_node_instance: provider.instance,
        }
    }

    /// Connections kept to `endpoint` now.
    pub fn kept(&self, endpoint: &str) -> usize {
        self.pools
            .lock()
            .get(endpoint)
            .map_or(0, |p| p.kept.iter().filter(|k| k.usable()).count())
    }

    fn take_turn(self: &Arc<Self>, endpoint: &str) -> std::result::Result<Turn, PeerFailure> {
        let mut pools = self.pools.lock();
        let pool = pools.entry(endpoint.to_string()).or_insert(Pool {
            kept: Vec::new(),
            granted: self.settings.concurrency_limit,
            reads: 0,
        });
        if pool.reads >= pool.granted.max(1) {
            return Err(PeerFailure::Busy { granted: None });
        }
        pool.reads += 1;
        Ok(Turn {
            client: Arc::clone(self),
            endpoint: endpoint.to_string(),
        })
    }

    fn note_granted(&self, endpoint: &str, granted: u32) {
        if let Some(pool) = self.pools.lock().get_mut(endpoint) {
            pool.granted = granted;
        }
    }

    /// A kept connection to `peer`, or a new one.
    async fn connection(&self, peer: &PeerEndpoint) -> std::result::Result<Arc<Kept>, PeerFailure> {
        let endpoint = peer.endpoint_id().to_string();
        {
            let mut pools = self.pools.lock();
            if let Some(pool) = pools.get_mut(&endpoint) {
                let idle = self.settings.idle;
                pool.kept.retain(|k| {
                    k.usable()
                        && (k.in_flight.load(Ordering::Acquire) > 0
                            || k.last_used.lock().elapsed() < idle)
                });
                let least = pool
                    .kept
                    .iter()
                    .min_by_key(|k| k.in_flight.load(Ordering::Acquire))
                    .cloned();
                if let Some(kept) = least
                    && (kept.in_flight.load(Ordering::Acquire) == 0
                        || pool.kept.len() >= self.settings.per_provider)
                {
                    METRICS.peer_connection_reuses_total.inc();
                    return Ok(kept);
                }
            }
        }
        let kept = Arc::new(self.dial(peer).await?);
        let mut pools = self.pools.lock();
        let pool = pools.entry(endpoint).or_insert(Pool {
            kept: Vec::new(),
            granted: self.settings.concurrency_limit,
            reads: 0,
        });
        if pool.kept.len() < self.settings.per_provider {
            pool.kept.push(Arc::clone(&kept));
        }
        Ok(kept)
    }

    async fn dial(&self, peer: &PeerEndpoint) -> std::result::Result<Kept, PeerFailure> {
        let Some(expected) = parse_endpoint_id(peer.endpoint_id()) else {
            return Err(PeerFailure::Transport(
                "the peer's endpoint ID is not a key".into(),
            ));
        };
        if peer.addresses().is_empty() {
            return Err(PeerFailure::Transport("the peer states no address".into()));
        }
        let config = self
            .identity
            .client_config(expected)
            .map_err(|e| PeerFailure::Transport(e.to_string()))?;
        let connector = TlsConnector::from(config);
        let started = Instant::now();
        let mut dials = tokio::task::JoinSet::new();
        for address in peer.addresses() {
            let connector = connector.clone();
            let address: SocketAddr = *address;
            let settings = self.settings;
            dials.spawn(async move { dial_one(connector, address, settings).await });
        }
        let mut last = String::from("no address answered");
        let outcome = tokio::time::timeout(self.settings.dial_wait, async {
            while let Some(joined) = dials.join_next().await {
                match joined {
                    Ok(Ok(kept)) => return Some(kept),
                    Ok(Err(reason)) => last = reason,
                    Err(error) => last = error.to_string(),
                }
            }
            None
        })
        .await;
        dials.abort_all();
        METRICS.peer_dials_total.inc();
        METRICS
            .peer_dial_micros_total
            .add(u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX));
        match outcome {
            Ok(Some(kept)) => Ok(kept),
            Ok(None) => Err(PeerFailure::Transport(last)),
            Err(_) => Err(PeerFailure::Transport(
                "the dial did not finish in time".into(),
            )),
        }
    }

    /// Posts `body` to `path` of `peer`: the body of its answer, which `deadline` bounds too.
    async fn send(
        &self,
        peer: &PeerEndpoint,
        path: &'static str,
        body: Vec<u8>,
        deadline: Instant,
    ) -> std::result::Result<Answered, PeerFailure> {
        let exchange = async {
            let kept = self.connection(peer).await?;
            kept.in_flight.fetch_add(1, Ordering::AcqRel);
            let in_flight = InFlight(Arc::clone(&kept));
            let request = Request::builder()
                .method(Method::POST)
                .uri(format!("https://peer{path}"))
                .body(Full::new(Bytes::from(body)))
                .map_err(|e| PeerFailure::Transport(e.to_string()))?;
            let mut sender = kept.sender.clone();
            let sent = async {
                sender
                    .ready()
                    .await
                    .map_err(|e| PeerFailure::Transport(e.to_string()))?;
                let response = sender
                    .send_request(request)
                    .await
                    .map_err(|e| PeerFailure::Transport(e.to_string()))?;
                if response.status() != StatusCode::OK {
                    return Err(PeerFailure::Refused {
                        reason: format!("the peer answered {}", response.status()),
                        retryable: false,
                    });
                }
                Ok(response.into_body())
            }
            .await;
            if matches!(sent, Err(PeerFailure::Transport(_))) {
                kept.broken.store(true, Ordering::Release);
            }
            sent.map(|body| Answered {
                body,
                in_flight,
                deadline,
            })
        };
        match tokio::time::timeout_at(deadline, exchange).await {
            Ok(result) => result,
            Err(_) => Err(PeerFailure::Transport(PAST_DEADLINE.into())),
        }
    }

    /// Posts `body` to `path` of `peer` and collects its answer whole.
    async fn post(
        &self,
        peer: &PeerEndpoint,
        path: &'static str,
        body: Vec<u8>,
        deadline: Instant,
    ) -> std::result::Result<Bytes, PeerFailure> {
        let mut answered = self.send(peer, path, body, deadline).await?;
        let mut whole = BytesMut::new();
        while let Some(frame) = answered.next().await? {
            if whole.len() + frame.len() > MAX_ANSWER_BYTES {
                return Err(PeerFailure::Transport("an answer past its bound".into()));
            }
            whole.extend_from_slice(&frame);
        }
        Ok(whole.freeze())
    }

    /// Reads a range of an object `peer` holds, whole.
    pub async fn range(
        self: &Arc<Self>,
        peer: &PeerEndpoint,
        read: RangeRead,
        deadline: Instant,
    ) -> std::result::Result<Bytes, PeerFailure> {
        let length = usize::try_from(read.length).unwrap_or(usize::MAX);
        let mut served = self.range_body(peer, read, deadline).await?;
        let mut whole = BytesMut::with_capacity(length.min(MAX_ANSWER_BYTES));
        while let Some(frame) = served.next_frame().await? {
            whole.extend_from_slice(&frame);
        }
        Ok(whole.freeze())
    }

    /// Asks for a range of an object `peer` holds: its bytes stream after.
    pub async fn range_body(
        self: &Arc<Self>,
        peer: &PeerEndpoint,
        read: RangeRead,
        deadline: Instant,
    ) -> std::result::Result<RangeBody, PeerFailure> {
        let turn = self.take_turn(peer.endpoint_id())?;
        let (offset, length) = (read.offset, read.length);
        let request_id = read.request_id.clone();
        let mut body = self
            .send(peer, RANGE_PATH, read.encode_to_vec(), deadline)
            .await?;
        let (answer, first) = body.head::<RangeAnswer>().await?;
        self.note_granted(peer.endpoint_id(), answer.granted_reads);
        if answer.request_id != request_id {
            return Err(PeerFailure::Transport(
                "an answer to another request".into(),
            ));
        }
        match ReadStatus::try_from(answer.status) {
            Ok(ReadStatus::Served) => {
                if answer.offset != offset || answer.length != length {
                    return Err(PeerFailure::Transport(ANOTHER_RANGE.into()));
                }
                Ok(RangeBody {
                    body,
                    first: Some(first).filter(|first| !first.is_empty()),
                    left: length,
                    granted: answer.granted_reads,
                    _turn: turn,
                })
            }
            Ok(ReadStatus::Busy) => Err(PeerFailure::Busy {
                granted: Some(answer.granted_reads),
            }),
            _ => Err(PeerFailure::Refused {
                reason: answer.reason,
                retryable: answer.retryable,
            }),
        }
    }

    /// Reads a publication root `peer` holds.
    pub async fn root(
        self: &Arc<Self>,
        peer: &PeerEndpoint,
        read: RootRead,
        deadline: Instant,
    ) -> std::result::Result<Bytes, PeerFailure> {
        let _turn = self.take_turn(peer.endpoint_id())?;
        let ceiling = read.maximum_bytes;
        let body = self
            .post(peer, ROOT_PATH, read.encode_to_vec(), deadline)
            .await?;
        let (answer, payload) = split::<RootAnswer>(body)?;
        match ReadStatus::try_from(answer.status) {
            Ok(ReadStatus::Served)
                if answer.body_bytes == payload.len() as u64 && answer.body_bytes <= ceiling =>
            {
                Ok(payload)
            }
            Ok(ReadStatus::Served) => Err(PeerFailure::Transport(
                "a root of another length than its answer states".into(),
            )),
            Ok(ReadStatus::Busy) => Err(PeerFailure::Busy { granted: None }),
            _ => Err(PeerFailure::Refused {
                reason: "the peer refused the root".into(),
                retryable: answer.retryable,
            }),
        }
    }

    /// Reads a canonical document `peer` holds.
    pub async fn document(
        self: &Arc<Self>,
        peer: &PeerEndpoint,
        read: DocumentRead,
        deadline: Instant,
    ) -> std::result::Result<Bytes, PeerFailure> {
        let _turn = self.take_turn(peer.endpoint_id())?;
        let ceiling = read.maximum_bytes;
        let body = self
            .post(peer, DOCUMENT_PATH, read.encode_to_vec(), deadline)
            .await?;
        let (answer, payload) = split::<DocumentAnswer>(body)?;
        match ReadStatus::try_from(answer.status) {
            Ok(ReadStatus::Served)
                if answer.body_bytes == payload.len() as u64 && answer.body_bytes <= ceiling =>
            {
                Ok(payload)
            }
            Ok(ReadStatus::Served) => Err(PeerFailure::Transport(
                "a document of another length than its answer states".into(),
            )),
            Ok(ReadStatus::Busy) => Err(PeerFailure::Busy { granted: None }),
            _ => Err(PeerFailure::Refused {
                reason: "the peer refused the document".into(),
                retryable: answer.retryable,
            }),
        }
    }

    /// A fresh request ID.
    pub fn request_id() -> Vec<u8> {
        agentrun_identity::Uuid::now_v7().as_bytes().to_vec()
    }
}

/// Why a read past its deadline failed.
const PAST_DEADLINE: &str = "the read's deadline passed";
/// Why an answer of other bytes than asked failed.
const ANOTHER_RANGE: &str = "an answer of another range than asked";

/// The body of an answer, as it arrives.
#[derive(Debug)]
struct Answered {
    body: Incoming,
    in_flight: InFlight,
    deadline: Instant,
}

impl Answered {
    /// The next bytes, or `None` at the body's end. A connection that a body fails on is let go.
    async fn next(&mut self) -> std::result::Result<Option<Bytes>, PeerFailure> {
        loop {
            let reason = match tokio::time::timeout_at(self.deadline, self.body.frame()).await {
                Ok(None) => return Ok(None),
                Ok(Some(Ok(frame))) => match frame.into_data() {
                    Ok(bytes) if !bytes.is_empty() => return Ok(Some(bytes)),
                    // An empty frame, or trailers.
                    _ => continue,
                },
                Ok(Some(Err(error))) => error.to_string(),
                Err(_) => PAST_DEADLINE.to_owned(),
            };
            self.in_flight.0.broken.store(true, Ordering::Release);
            return Err(PeerFailure::Transport(reason));
        }
    }

    /// The answer's header message, and the bytes that came with its last frame.
    async fn head<M: Message + Default>(&mut self) -> std::result::Result<(M, Bytes), PeerFailure> {
        let mut held = Bytes::new();
        loop {
            if let Some(length) = held.first_chunk::<4>() {
                let length = u32::from_be_bytes(*length) as usize;
                if length > MAX_HEAD_BYTES {
                    return Err(PeerFailure::Transport("a header past its bound".into()));
                }
                if held.len() - 4 >= length {
                    return split(held);
                }
            }
            match self.next().await? {
                Some(more) => held = joined(held, more),
                None => return split(held),
            }
        }
    }
}

/// `held` and `more` as one.
fn joined(held: Bytes, more: Bytes) -> Bytes {
    if held.is_empty() {
        return more;
    }
    let mut both = BytesMut::from(held);
    both.extend_from_slice(&more);
    both.freeze()
}

/// The bytes of a range a provider serves, in order from the range's start. The read counts
/// against the provider's grant until this is dropped, which also ends its stream.
#[derive(Debug)]
pub struct RangeBody {
    body: Answered,
    /// The bytes that came with the header.
    first: Option<Bytes>,
    /// The bytes still to come.
    left: u64,
    granted: u32,
    _turn: Turn,
}

impl RangeBody {
    /// The reads in flight the provider grants this node.
    pub fn granted(&self) -> u32 {
        self.granted
    }

    /// The next bytes, or `None` once every byte asked arrived. A body that ends before is a
    /// failure, and so is one of more bytes than asked.
    pub async fn next_frame(&mut self) -> std::result::Result<Option<Bytes>, PeerFailure> {
        if self.left == 0 {
            return Ok(None);
        }
        let bytes = match self.first.take() {
            Some(first) => first,
            None => match self.body.next().await? {
                Some(bytes) => bytes,
                None => {
                    return Err(PeerFailure::Transport("an early end of the range".into()));
                }
            },
        };
        self.left = (self.left)
            .checked_sub(bytes.len() as u64)
            .ok_or_else(|| PeerFailure::Transport(ANOTHER_RANGE.into()))?;
        Ok(Some(bytes))
    }
}

async fn dial_one(
    connector: TlsConnector,
    address: SocketAddr,
    settings: ClientSettings,
) -> std::result::Result<Kept, String> {
    let tcp = TcpStream::connect(address)
        .await
        .map_err(|e| format!("{address}: {e}"))?;
    let _ = tcp.set_nodelay(true);
    let tls = connector
        .connect(server_name(), tcp)
        .await
        .map_err(|e| format!("{address}: {e}"))?;
    if tls.get_ref().1.alpn_protocol() != Some(ALPN) {
        return Err(format!("{address} does not speak h2"));
    }
    let mut builder = hyper::client::conn::http2::Builder::new(TokioExecutor::new());
    builder
        .timer(TokioTimer::new())
        .keep_alive_interval(Some(settings.ping))
        .keep_alive_timeout(settings.ping * 2)
        .keep_alive_while_idle(true);
    let (sender, connection) = builder
        .handshake(TokioIo::new(tls))
        .await
        .map_err(|e| format!("{address}: {e}"))?;
    let broken = Arc::new(AtomicBool::new(false));
    let ended = Arc::clone(&broken);
    tokio::spawn(async move {
        let _ = connection.await;
        ended.store(true, Ordering::Release);
    });
    Ok(Kept {
        sender,
        in_flight: AtomicUsize::new(0),
        broken,
        last_used: Mutex::new(Instant::now()),
    })
}

/// Splits a `200` body into its header message and the bytes after it.
fn split<M: Message + Default>(mut body: Bytes) -> std::result::Result<(M, Bytes), PeerFailure> {
    if body.len() < 4 {
        return Err(PeerFailure::Transport(
            "an answer shorter than its frame".into(),
        ));
    }
    let length = body.get_u32() as usize;
    if body.len() < length {
        return Err(PeerFailure::Transport(
            "an answer shorter than its header".into(),
        ));
    }
    let header = body.split_to(length);
    let message = M::decode(header)
        .map_err(|e| PeerFailure::Transport(format!("an undecodable answer: {e}")))?;
    Ok((message, body))
}

/// What a broker reads a provider for: the artifact and blob its objects belong to, and the
/// reader.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadContext {
    /// Empty: content named by the manifest digest alone.
    pub artifact_id: String,
    pub manifest_digest: [u8; 32],
    pub blob: String,
    pub tenant: String,
}

/// One provider as a source of a broker.
#[derive(Debug)]
pub struct PeerSource {
    client: Arc<PeerClient>,
    peer: PeerEndpoint,
    context: Arc<ReadContext>,
}

impl PeerSource {
    /// The source of `peer` for reads of `context`.
    pub fn new(client: Arc<PeerClient>, peer: PeerEndpoint, context: Arc<ReadContext>) -> Self {
        PeerSource {
            client,
            peer,
            context,
        }
    }
}

impl SourceBody for RangeBody {
    fn next(&mut self) -> BoxFuture<'_, std::result::Result<Option<Bytes>, SourceFailure>> {
        Box::pin(async move { self.next_frame().await.map_err(SourceFailure::from) })
    }

    fn granted(&self) -> Option<u32> {
        Some(self.granted)
    }
}

impl From<PeerFailure> for SourceFailure {
    fn from(failure: PeerFailure) -> Self {
        match failure {
            PeerFailure::Busy { granted } => {
                SourceFailure::new(SourceFault::Busy, "busy").granting(granted)
            }
            PeerFailure::Refused { reason, retryable } => SourceFailure::new(
                if retryable {
                    SourceFault::NotNow
                } else {
                    SourceFault::NotHere
                },
                reason,
            ),
            PeerFailure::Transport(reason) => SourceFailure::new(SourceFault::NotNow, reason),
        }
    }
}

impl RemoteSource for PeerSource {
    fn kind(&self) -> SourceKind {
        SourceKind::Peer(self.peer.provider())
    }

    fn fetch(
        &self,
        request: FetchRequest,
    ) -> BoxFuture<'_, std::result::Result<Box<dyn SourceBody>, SourceFailure>> {
        Box::pin(async move {
            let ObjectName::Content(digest) = request.object.name else {
                return Err(SourceFailure::new(
                    SourceFault::NotHere,
                    "a peer serves content-named objects only",
                ));
            };
            let span = request.object.chunk_span(request.offset, request.length);
            let read = RangeRead {
                version: version(),
                request_id: PeerClient::request_id(),
                artifact_id: self.context.artifact_id.clone(),
                manifest_digest: self.context.manifest_digest.to_vec(),
                blob: self.context.blob.clone(),
                object_digest: digest.as_bytes().to_vec(),
                object_size: request.object.size,
                first_chunk: span.start,
                chunk_count: span.end - span.start,
                offset: request.offset,
                length: request.length,
                tenant_id: self.context.tenant.clone(),
                ends: Some(self.client.ends(&self.peer)),
                max_returned_bytes: request.length,
                deadline_ms: u64::try_from(request.time_left().as_millis()).unwrap_or(u64::MAX),
                priority: match request.priority {
                    Priority::Foreground => RangePriority::Foreground,
                    Priority::Background => RangePriority::Background,
                } as i32,
            };
            let body = self
                .client
                .range_body(&self.peer, read, request.deadline)
                .await?;
            Ok(Box::new(body) as Box<dyn SourceBody>)
        })
    }
}

/// The providers discovery names, as sources of a broker reading `context`.
#[derive(Debug)]
pub struct PeerSet {
    client: Arc<PeerClient>,
    context: Arc<ReadContext>,
}

impl PeerSet {
    /// Providers read through `client` for `context`.
    pub fn new(client: Arc<PeerClient>, context: ReadContext) -> Self {
        PeerSet {
            client,
            context: Arc::new(context),
        }
    }
}

impl PeerSources for PeerSet {
    fn source(&self, holder: &Holder) -> Option<Arc<dyn RemoteSource>> {
        Some(Arc::new(PeerSource::new(
            Arc::clone(&self.client),
            holder.endpoint.clone(),
            Arc::clone(&self.context),
        )))
    }
}

#[cfg(test)]
#[path = "client.test.rs"]
mod tests;
