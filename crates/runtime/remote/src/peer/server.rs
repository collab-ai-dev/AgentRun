//! The provider: the peer endpoint's listener, HTTP/2 on TLS 1.3 with raw Ed25519 keys.
//!
//! A provider serves a request in this order: read it (2 s budget, holding no serve place
//! meanwhile); decode and admit it (identity and size checks, authorization, last a serve
//! place); read the bytes on a blocking thread under that place; send the answer as the stream
//! takes it, letting go of the bytes and the place when the last part is sent, the stream is
//! reset or the connection closes. A range is answered once its first 256 KiB are read, and the
//! rest is read behind them, a few pieces ahead of the stream; a read that fails there resets the
//! stream, and the consumer keeps what it has. A connection that sends no request within 2 s of
//! its handshake is let go; each end pings every 10 s.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;

use agentrun_identity::{ArtifactId, ContentDigest, ObjectDigest};
use bytes::{BufMut, Bytes, BytesMut};
use http::{Method, Request, Response, StatusCode};
use http_body_util::{BodyExt, Limited};
use hyper::body::{Body, Frame, Incoming, SizeHint};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use prost::Message;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::time::Instant;
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;

use super::admission::{Admitted, Busy, ProviderAdmission, ServePlace};
use super::authorize::{Authorization, Verdict};
use super::identity::{ALPN, RangeIdentity, endpoint_id, peer_key};
use super::provider::{HeldBytes, MAX_DOCUMENT_BYTES};
use super::wire::{
    DocumentAnswer, DocumentRead, Ends, RangeAnswer, RangePriority, RangeRead, ReadStatus,
    RootAnswer, RootRead, admits, version,
};
use crate::clock::unix_secs;
use crate::durable::check_root;
use crate::error::Result;
use crate::metrics::METRICS;

/// The path of a range read.
pub const RANGE_PATH: &str = "/artifact-range/1";
/// The path of a root read.
pub const ROOT_PATH: &str = "/artifact-root/1";
/// The path of a document read.
pub const DOCUMENT_PATH: &str = "/artifact-document/1";

/// The largest request body a provider reads.
pub const MAX_REQUEST_BYTES: usize = 64 << 10;
/// The most a root is, with its bundle.
pub const MAX_ROOT_BYTES: u64 = 4 << 20;

/// The bytes of a range that are read before it is answered: a guest's first window.
const FIRST_PIECE: u64 = 256 << 10;
/// The bytes of each read after them.
const NEXT_PIECE: u64 = 1 << 20;
/// The longest a range may take to be read, in milliseconds, whatever its reader asks.
const MAX_SERVE: u64 = 600_000;
/// The pieces read ahead of what the stream took.
const PIECES_AHEAD: usize = 2;

/// How a provider behaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProviderSettings {
    /// Bytes per range read.
    pub max_read_bytes: u64,
    /// The budget for the first request after a handshake, and for each request body.
    pub request_wait: Duration,
    /// How long a handshake may take.
    pub handshake_wait: Duration,
    /// How often each end pings.
    pub ping: Duration,
}

impl Default for ProviderSettings {
    fn default() -> Self {
        ProviderSettings {
            max_read_bytes: 4 << 20,
            request_wait: Duration::from_secs(2),
            handshake_wait: Duration::from_secs(10),
            ping: Duration::from_secs(10),
        }
    }
}

/// The bytes of a range that are read while the ones before them are sent.
#[derive(Debug)]
struct Rest {
    pieces: mpsc::Receiver<io::Result<Bytes>>,
    /// The bytes still to come of them.
    left: u64,
}

/// The body of an answer: its framed header, then its bytes. The serve place is held until the
/// last part is taken, or the body is dropped with its stream.
#[derive(Debug)]
pub struct ServeBody {
    parts: VecDeque<Bytes>,
    rest: Option<Rest>,
    header_taken: bool,
    place: Option<ServePlace>,
}

impl ServeBody {
    fn empty() -> Self {
        ServeBody {
            parts: VecDeque::new(),
            rest: None,
            header_taken: false,
            place: None,
        }
    }

    fn answer(header: &impl Message, payload: Bytes, place: Option<ServePlace>) -> Self {
        let encoded = header.encode_to_vec();
        let mut framed = BytesMut::with_capacity(4 + encoded.len());
        framed.put_u32(u32::try_from(encoded.len()).unwrap_or(u32::MAX));
        framed.put_slice(&encoded);
        let mut parts = VecDeque::with_capacity(2);
        parts.push_back(framed.freeze());
        if !payload.is_empty() {
            parts.push_back(payload);
        }
        ServeBody {
            parts,
            rest: None,
            header_taken: false,
            place,
        }
    }

    /// The same answer, `rest` behind what it has.
    fn followed_by(mut self, rest: Option<Rest>) -> Self {
        self.rest = rest;
        self
    }

    /// `part` goes to the stream: its share of the buffer goes back, and with the last part the
    /// place.
    fn taken(&mut self, part: &Bytes) {
        // The header is no byte of an object: a refusal serves none.
        if std::mem::replace(&mut self.header_taken, true) {
            METRICS.peer_serve_bytes.add(part.len() as u64);
            if let Some(place) = self.place.as_mut() {
                place.release_bytes(part.len() as u64);
            }
        }
        if self.is_end_stream() {
            self.place = None;
        }
    }
}

impl Body for ServeBody {
    type Data = Bytes;
    type Error = io::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<io::Result<Frame<Bytes>>>> {
        if let Some(part) = self.parts.pop_front() {
            self.taken(&part);
            return Poll::Ready(Some(Ok(Frame::data(part))));
        }
        let Some(rest) = self.rest.as_mut() else {
            return Poll::Ready(None);
        };
        let piece = match rest.pieces.poll_recv(cx) {
            Poll::Pending => return Poll::Pending,
            Poll::Ready(piece) => {
                piece.unwrap_or_else(|| Err(io::Error::other("the range's reads stopped")))
            }
        };
        match piece {
            Ok(part) => {
                rest.left = rest.left.saturating_sub(part.len() as u64);
                if rest.left == 0 {
                    self.rest = None;
                }
                self.taken(&part);
                Poll::Ready(Some(Ok(Frame::data(part))))
            }
            Err(error) => {
                self.rest = None;
                self.place = None;
                Poll::Ready(Some(Err(error)))
            }
        }
    }

    fn is_end_stream(&self) -> bool {
        self.parts.is_empty() && self.rest.is_none()
    }

    fn size_hint(&self) -> SizeHint {
        let parts: u64 = self.parts.iter().map(|p| p.len() as u64).sum();
        SizeHint::with_exact(parts + self.rest.as_ref().map_or(0, |rest| rest.left))
    }
}

/// The reads of one admitted range.
struct RangeReads {
    held: Arc<dyn HeldBytes>,
    digest: ObjectDigest,
    size: u64,
    deadline: Instant,
}

/// Why a read of a range brought no bytes.
enum Unread {
    NotHeld,
    Failed(String),
}

impl RangeReads {
    /// The `length` bytes at `offset`, read on a blocking thread.
    async fn piece(&self, offset: u64, length: u64) -> std::result::Result<Bytes, Unread> {
        let (held, digest, size) = (Arc::clone(&self.held), self.digest, self.size);
        let reading = tokio::task::spawn_blocking(move || {
            let mut buf = vec![0u8; length as usize];
            held.read_object(&digest, size, offset, &mut buf)
                .map(|found| found.then_some(buf))
        });
        match tokio::time::timeout_at(self.deadline, reading).await {
            Ok(Ok(Ok(Some(buf)))) => Ok(Bytes::from(buf)),
            Ok(Ok(Ok(None))) => {
                METRICS.peer_serve_not_held.inc();
                Err(Unread::NotHeld)
            }
            Ok(Ok(Err(error))) => {
                METRICS.peer_serve_read_failures.inc();
                Err(Unread::Failed(error.to_string()))
            }
            Ok(Err(_)) | Err(_) => {
                METRICS.peer_serve_read_failures.inc();
                Err(Unread::Failed("the read did not finish in time".into()))
            }
        }
    }

    /// Reads the bytes from `from` to `until` behind an answer, [`PIECES_AHEAD`] pieces before
    /// the stream takes them. The reads end with the body that takes them.
    fn follow(self, from: u64, until: u64) -> Option<Rest> {
        let left = until.saturating_sub(from);
        if left == 0 {
            return None;
        }
        let (ready, pieces) = mpsc::channel(PIECES_AHEAD);
        tokio::spawn(async move {
            let mut at = from;
            while at < until {
                let read = self.piece(at, (until - at).min(NEXT_PIECE)).await;
                let read = read.map_err(|unread| match unread {
                    Unread::NotHeld => io::Error::other("the object is no longer held here"),
                    Unread::Failed(reason) => io::Error::other(reason),
                });
                at += read.as_ref().map_or(0, |piece| piece.len() as u64);
                let failed = read.is_err();
                if ready.send(read).await.is_err() || failed {
                    return;
                }
            }
        });
        Some(Rest { pieces, left })
    }
}

fn status(code: StatusCode) -> Response<ServeBody> {
    let mut response = Response::new(ServeBody::empty());
    *response.status_mut() = code;
    response
}

fn ok(body: ServeBody) -> Response<ServeBody> {
    Response::new(body)
}

/// The provider of one remote process.
pub struct PeerServer {
    identity: RangeIdentity,
    endpoint: String,
    node_instance: String,
    tls: TlsAcceptor,
    authorization: Authorization,
    admission: ProviderAdmission,
    held: Arc<dyn HeldBytes>,
    settings: ProviderSettings,
    /// The consumers served a range so far, each logged at its first: at most
    /// [`MOST_LOGGED_CONSUMERS`].
    served: parking_lot::Mutex<ahash::AHashSet<String>>,
}

/// The most consumers whose first served read a provider logs.
pub const MOST_LOGGED_CONSUMERS: usize = 4_096;

impl std::fmt::Debug for PeerServer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PeerServer")
            .field("endpoint", &self.endpoint)
            .field("node_instance", &self.node_instance)
            .finish_non_exhaustive()
    }
}

/// A request's claim checked against what the transport proved and who this provider is.
enum Caller {
    Admitted(String),
    Answer(ReadStatus, String, bool),
}

impl PeerServer {
    /// The provider of `identity`, node incarnation `node_instance`.
    pub fn new(
        identity: RangeIdentity,
        node_instance: String,
        authorization: Authorization,
        admission: ProviderAdmission,
        held: Arc<dyn HeldBytes>,
        settings: ProviderSettings,
    ) -> Result<Arc<Self>> {
        let tls = TlsAcceptor::from(identity.server_config()?);
        Ok(Arc::new(PeerServer {
            endpoint: identity.endpoint_id(),
            identity,
            node_instance,
            tls,
            authorization,
            admission,
            held,
            settings,
            served: parking_lot::Mutex::new(ahash::AHashSet::new()),
        }))
    }

    /// Logs the first range served to `consumer`, of `object`.
    fn first_served(&self, consumer: &str, object: &ObjectDigest) {
        let first = {
            let mut served = self.served.lock();
            served.len() < MOST_LOGGED_CONSUMERS
                && !served.contains(consumer)
                && served.insert(consumer.to_owned())
        };
        if first {
            tracing::info!(%consumer, %object, "a peer is served its first range");
        }
    }

    /// The provider's endpoint ID.
    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// The identity.
    pub fn identity(&self) -> &RangeIdentity {
        &self.identity
    }

    /// The admission.
    pub fn admission(&self) -> &ProviderAdmission {
        &self.admission
    }

    /// Accepts connections on `listener` until `stop`.
    pub async fn serve(self: Arc<Self>, listener: TcpListener, stop: CancellationToken) {
        loop {
            let accepted = tokio::select! {
                accepted = listener.accept() => accepted,
                () = stop.cancelled() => return,
            };
            match accepted {
                Ok((tcp, _)) => {
                    let this = Arc::clone(&self);
                    let stop = stop.clone();
                    tokio::spawn(async move { this.connection(tcp, stop).await });
                }
                Err(error) => {
                    tracing::warn!(%error, "the peer endpoint's accept failed");
                    tokio::time::sleep(Duration::from_millis(50)).await;
                }
            }
        }
    }

    async fn connection(self: Arc<Self>, tcp: TcpStream, stop: CancellationToken) {
        let _ = tcp.set_nodelay(true);
        let tls =
            match tokio::time::timeout(self.settings.handshake_wait, self.tls.accept(tcp)).await {
                Ok(Ok(tls)) => tls,
                Ok(Err(error)) => {
                    tracing::debug!(%error, "a peer's handshake failed");
                    return;
                }
                Err(_) => return,
            };
        let (_, state) = tls.get_ref();
        if state.alpn_protocol() != Some(ALPN) {
            return;
        }
        let Some(caller) = peer_key(state) else {
            return;
        };
        let seen = Arc::new(AtomicBool::new(false));
        let this = Arc::clone(&self);
        let marked = Arc::clone(&seen);
        let service = hyper::service::service_fn(move |request: Request<Incoming>| {
            marked.store(true, Ordering::Release);
            let this = Arc::clone(&this);
            async move { Ok::<_, Infallible>(this.handle(caller, request).await) }
        });
        let mut builder = hyper::server::conn::http2::Builder::new(TokioExecutor::new());
        builder
            .timer(TokioTimer::new())
            .max_pending_accept_reset_streams(agentrun_tls::MAX_PENDING_RESETS)
            .keep_alive_interval(Some(self.settings.ping))
            .keep_alive_timeout(self.settings.ping * 2);
        let connection = builder.serve_connection(TokioIo::new(tls), service);
        tokio::pin!(connection);
        let first = tokio::time::sleep(self.settings.request_wait);
        tokio::pin!(first);
        let (mut first_checked, mut stopping) = (false, false);
        loop {
            tokio::select! {
                _ = connection.as_mut() => return,
                () = &mut first, if !first_checked => {
                    first_checked = true;
                    if !seen.load(Ordering::Acquire) {
                        connection.as_mut().graceful_shutdown();
                    }
                }
                () = stop.cancelled(), if !stopping => {
                    stopping = true;
                    connection.as_mut().graceful_shutdown();
                }
            }
        }
    }

    async fn handle(&self, caller: [u8; 32], request: Request<Incoming>) -> Response<ServeBody> {
        if request.method() != Method::POST {
            return status(StatusCode::METHOD_NOT_ALLOWED);
        }
        let path = request.uri().path().to_string();
        let body = Limited::new(request.into_body(), MAX_REQUEST_BYTES).collect();
        let bytes = match tokio::time::timeout(self.settings.request_wait, body).await {
            Ok(Ok(collected)) => collected.to_bytes(),
            Ok(Err(_)) => return status(StatusCode::PAYLOAD_TOO_LARGE),
            Err(_) => return status(StatusCode::REQUEST_TIMEOUT),
        };
        let caller = endpoint_id(&caller);
        match path.as_str() {
            RANGE_PATH => self.range(&caller, &bytes).await,
            ROOT_PATH => self.root(&caller, &bytes).await,
            DOCUMENT_PATH => self.document(&caller, &bytes).await,
            _ => status(StatusCode::NOT_FOUND),
        }
    }

    fn check_caller(&self, caller: &str, ends: Option<&Ends>) -> Caller {
        let Some(ends) = ends else {
            return Caller::Answer(ReadStatus::Refused, "the read names no ends".into(), false);
        };
        if ends.consumer_endpoint != caller {
            METRICS.peer_serve_unauthorized.inc();
            return Caller::Answer(
                ReadStatus::Refused,
                "the read names another consumer than the key it proved".into(),
                false,
            );
        }
        if ends.provider_endpoint != self.endpoint
            || ends.provider_node_instance != self.node_instance
        {
            return Caller::Answer(
                ReadStatus::Refused,
                "the read names another provider".into(),
                false,
            );
        }
        match self
            .authorization
            .judge(caller, &ends.consumer_node_instance, unix_secs())
        {
            Verdict::Admit => Caller::Admitted(caller.to_string()),
            Verdict::Busy => {
                // The answer's kinds carry no reason the consumer logs: the provider says why.
                tracing::warn!(
                    consumer = %caller,
                    consumer_instance = %ends.consumer_node_instance,
                    "a peer read is answered busy: the caller is not a current member"
                );
                Caller::Answer(
                    ReadStatus::Busy,
                    "the caller is not a current member".into(),
                    true,
                )
            }
            Verdict::Refuse => {
                METRICS.peer_serve_unauthorized.inc();
                Caller::Answer(
                    ReadStatus::Refused,
                    "the caller is not authorized".into(),
                    false,
                )
            }
        }
    }

    fn place(&self, consumer: &str, background: bool, bytes: u64) -> Result<ServePlace, u32> {
        match self.admission.admit(consumer, background, bytes) {
            Admitted::Place(place) => Ok(place),
            Admitted::Busy { reason, granted } => {
                METRICS.peer_serve_busy.inc();
                if reason == Busy::Background {
                    METRICS.peer_serve_busy_background.inc();
                }
                Err(granted)
            }
        }
    }

    async fn range(&self, caller: &str, bytes: &[u8]) -> Response<ServeBody> {
        let Ok(read) = RangeRead::decode(bytes) else {
            return status(StatusCode::BAD_REQUEST);
        };
        if let Err(code) = check_range(&read, self.settings.max_read_bytes) {
            return status(code);
        }
        METRICS.peer_serve_requests.inc();
        let answer =
            |status: ReadStatus, reason: String, retryable: bool, granted: u32| RangeAnswer {
                version: version(),
                request_id: read.request_id.clone(),
                status: status as i32,
                offset: 0,
                length: 0,
                reason,
                retryable,
                granted_reads: granted,
            };
        let consumer = match self.check_caller(caller, read.ends.as_ref()) {
            Caller::Admitted(consumer) => consumer,
            Caller::Answer(status, reason, retryable) => {
                let granted = if status == ReadStatus::Busy {
                    self.admission.granted(caller)
                } else {
                    0
                };
                return ok(ServeBody::answer(
                    &answer(status, reason, retryable, granted),
                    Bytes::new(),
                    None,
                ));
            }
        };
        let background = read.priority == RangePriority::Background as i32;
        let place = match self.place(&consumer, background, read.length) {
            Ok(place) => place,
            Err(granted) => {
                return ok(ServeBody::answer(
                    &answer(ReadStatus::Busy, String::new(), true, granted),
                    Bytes::new(),
                    None,
                ));
            }
        };
        let granted = place.granted();
        let digest =
            ObjectDigest::from_bytes(read.object_digest.as_slice().try_into().unwrap_or([0; 32]));
        self.first_served(&consumer, &digest);
        let (offset, length) = (read.offset, read.length);
        let reads = RangeReads {
            held: Arc::clone(&self.held),
            digest,
            size: read.object_size,
            deadline: Instant::now() + Duration::from_millis(read.deadline_ms.clamp(1, MAX_SERVE)),
        };
        let first = match reads.piece(offset, length.min(FIRST_PIECE)).await {
            Ok(first) => first,
            Err(Unread::NotHeld) => {
                return ok(ServeBody::answer(
                    &answer(
                        ReadStatus::Refused,
                        "the object is not held here".into(),
                        false,
                        granted,
                    ),
                    Bytes::new(),
                    None,
                ));
            }
            Err(Unread::Failed(reason)) => {
                return ok(ServeBody::answer(
                    &answer(ReadStatus::Refused, reason, true, granted),
                    Bytes::new(),
                    None,
                ));
            }
        };
        let rest = reads.follow(offset + first.len() as u64, offset + length);
        let header = RangeAnswer {
            offset,
            length,
            ..answer(ReadStatus::Served, String::new(), false, granted)
        };
        ok(ServeBody::answer(&header, first, Some(place)).followed_by(rest))
    }

    async fn root(&self, caller: &str, bytes: &[u8]) -> Response<ServeBody> {
        let Ok(read) = RootRead::decode(bytes) else {
            return status(StatusCode::BAD_REQUEST);
        };
        let valid = admits(read.version.as_ref())
            && read.request_id.len() == 16
            && read.manifest_digest.len() == 32
            && read.root_digest.len() == 32
            && (read.operation_id.is_empty() || read.operation_id.len() == 16)
            && (1..=MAX_DOCUMENT_BYTES).contains(&read.maximum_bytes);
        let (Some(artifact), true) = (ArtifactId::parse(&read.artifact_id).ok(), valid) else {
            return status(StatusCode::BAD_REQUEST);
        };
        METRICS.peer_serve_requests.inc();
        let answer = |status: ReadStatus, body_bytes: u64, retryable: bool| RootAnswer {
            version: version(),
            request_id: read.request_id.clone(),
            status: status as i32,
            root_digest: read.root_digest.clone(),
            body_bytes,
            retryable,
        };
        let consumer = match self.check_caller(caller, read.ends.as_ref()) {
            Caller::Admitted(consumer) => consumer,
            Caller::Answer(status, _, retryable) => {
                return ok(ServeBody::answer(
                    &answer(status, 0, retryable),
                    Bytes::new(),
                    None,
                ));
            }
        };
        let reserve = read.maximum_bytes.min(MAX_ROOT_BYTES);
        let Ok(place) = self.place(&consumer, false, reserve) else {
            return ok(ServeBody::answer(
                &answer(ReadStatus::Busy, 0, true),
                Bytes::new(),
                None,
            ));
        };
        let digest =
            ObjectDigest::from_bytes(read.root_digest.as_slice().try_into().unwrap_or([0; 32]));
        let manifest = ContentDigest::from_bytes(
            read.manifest_digest
                .as_slice()
                .try_into()
                .unwrap_or([0; 32]),
        );
        let held = Arc::clone(&self.held);
        let found = tokio::task::spawn_blocking(move || held.root(&digest)).await;
        let root = match found {
            Ok(Ok(Some(root))) => root,
            Ok(Ok(None)) => {
                METRICS.peer_serve_not_held.inc();
                return ok(ServeBody::answer(
                    &answer(ReadStatus::Refused, 0, false),
                    Bytes::new(),
                    None,
                ));
            }
            Ok(Err(_)) | Err(_) => {
                METRICS.peer_serve_read_failures.inc();
                return ok(ServeBody::answer(
                    &answer(ReadStatus::Refused, 0, true),
                    Bytes::new(),
                    None,
                ));
            }
        };
        if root.len() as u64 > read.maximum_bytes
            || check_root(&root, &digest, &artifact, &manifest).is_err()
        {
            return ok(ServeBody::answer(
                &answer(ReadStatus::Refused, 0, false),
                Bytes::new(),
                None,
            ));
        }
        let header = answer(ReadStatus::Served, root.len() as u64, false);
        ok(ServeBody::answer(&header, Bytes::from(root), Some(place)))
    }

    async fn document(&self, caller: &str, bytes: &[u8]) -> Response<ServeBody> {
        let Ok(read) = DocumentRead::decode(bytes) else {
            return status(StatusCode::BAD_REQUEST);
        };
        let valid = admits(read.version.as_ref())
            && read.request_id.len() == 16
            && read.digest.len() == 32
            && (1..=MAX_DOCUMENT_BYTES).contains(&read.maximum_bytes);
        if !valid {
            return status(StatusCode::BAD_REQUEST);
        }
        METRICS.peer_serve_requests.inc();
        let answer = |status: ReadStatus, body_bytes: u64, retryable: bool| DocumentAnswer {
            version: version(),
            request_id: read.request_id.clone(),
            status: status as i32,
            digest: read.digest.clone(),
            body_bytes,
            retryable,
        };
        let consumer = match self.check_caller(caller, read.ends.as_ref()) {
            Caller::Admitted(consumer) => consumer,
            Caller::Answer(status, _, retryable) => {
                return ok(ServeBody::answer(
                    &answer(status, 0, retryable),
                    Bytes::new(),
                    None,
                ));
            }
        };
        let Ok(place) = self.place(&consumer, false, read.maximum_bytes) else {
            return ok(ServeBody::answer(
                &answer(ReadStatus::Busy, 0, true),
                Bytes::new(),
                None,
            ));
        };
        let digest = ObjectDigest::from_bytes(read.digest.as_slice().try_into().unwrap_or([0; 32]));
        let held = Arc::clone(&self.held);
        let found = tokio::task::spawn_blocking(move || held.document(&digest)).await;
        match found {
            Ok(Ok(Some(document))) if document.len() as u64 <= read.maximum_bytes => {
                let header = answer(ReadStatus::Served, document.len() as u64, false);
                ok(ServeBody::answer(
                    &header,
                    Bytes::from(document),
                    Some(place),
                ))
            }
            Ok(Ok(Some(_))) => ok(ServeBody::answer(
                &answer(ReadStatus::Refused, 0, false),
                Bytes::new(),
                None,
            )),
            Ok(Ok(None)) => {
                METRICS.peer_serve_not_held.inc();
                ok(ServeBody::answer(
                    &answer(ReadStatus::Refused, 0, false),
                    Bytes::new(),
                    None,
                ))
            }
            Ok(Err(_)) | Err(_) => {
                METRICS.peer_serve_read_failures.inc();
                ok(ServeBody::answer(
                    &answer(ReadStatus::Refused, 0, true),
                    Bytes::new(),
                    None,
                ))
            }
        }
    }
}

/// The checks of a range read that decodes: a refusal answered by an HTTP status, not asked
/// again.
pub fn check_range(read: &RangeRead, max_read_bytes: u64) -> std::result::Result<(), StatusCode> {
    let bad = Err(StatusCode::BAD_REQUEST);
    if !admits(read.version.as_ref())
        || read.request_id.len() != 16
        || read.manifest_digest.len() != 32
        || read.object_digest.len() != 32
    {
        return bad;
    }
    if !matches!(
        RangePriority::try_from(read.priority),
        Ok(RangePriority::Foreground | RangePriority::Background)
    ) {
        return bad;
    }
    if !read.artifact_id.is_empty() && ArtifactId::parse(&read.artifact_id).is_err() {
        return bad;
    }
    let end = read.offset.checked_add(read.length);
    if read.length == 0
        || end.is_none_or(|end| end > read.object_size)
        || read.length > max_read_bytes
        || read.length > read.max_returned_bytes
    {
        return bad;
    }
    Ok(())
}

#[cfg(test)]
#[path = "server.test.rs"]
mod tests;
