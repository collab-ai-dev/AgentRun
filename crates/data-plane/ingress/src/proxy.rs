//! The request flow of the public ingress.
//!
//! 1. Check the head: at most 64 KiB, one `Host`, unambiguous framing, an upgrade only as a
//!    complete WebSocket handshake.
//! 2. Parse the route and take the ticket from the origin's carrier; refuse a second
//!    `Authorization` (a caller's single one travels to the owner).
//! 3. Verify the ticket offline and require the `ingress` profile for this sandbox and port.
//! 4. Take a place for the relay ([`crate::admission`]), or answer `429 connection_limit`.
//! 5. Derive the client's address.
//! 6. Seal the forwarded metadata, set the capability header to the verified ticket, and remove
//!    every cookie (and `X-Access-Token` on the SDK origin).
//! 7. Send the request to the next owner candidate's `/internal/v1/ingress/{id}/{port}/{path}`; a
//!    marked `not_here` or a connection that never opened passes to the next, up to three, while
//!    the body is whole: nothing of it went, or what went is small and still held. A request that an
//!    owner may have acted on is never sent again.
//! 8. Any other answer, a guest's own 421 included, goes to the client; a `101` is bridged byte for
//!    byte.
//!
//! The ingress never wakes, resumes or restores a sandbox, holds no tenant, node or store
//! credential, and never decides that a sandbox is gone: only an API server's answer says so.

use std::error::Error as StdError;
use std::future::poll_fn;
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use agentrun_http_server::UnreadBody;
use agentrun_identity::RequestId;
use agentrun_relay::{
    CopyEnd, Direction, NOT_HERE_HEADER, NOT_SWITCHED_HEADER, REFUSED_HEADER, Silence, StallBody,
    StallBounds, StallTable, StallWatch, Unanswered, await_head, copy_both,
};
use agentrun_telemetry::{InboundId, REQUEST_ID_HEADER, request_id_from_header};
use agentrun_ticket::{
    Access, FORWARDED_AT_HEADER, FORWARDED_FOR_HEADER, FORWARDED_PROTO_HEADER,
    FORWARDED_SIGNATURE_HEADER, ForwardedMetadata, ForwardedScheme, ForwardingKey, SDK_DAEMON_PORT,
    now_secs,
};
use arc_swap::ArcSwap;
use bytes::Bytes;
use http::header::{
    CACHE_CONTROL, CONNECTION, CONTENT_LENGTH, HOST, LOCATION, REFERRER_POLICY,
    SEC_WEBSOCKET_ACCEPT, SET_COOKIE, UPGRADE,
};
use http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode, Uri};
use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt, Empty};
use hyper::body::{Body, Frame, Incoming, SizeHint};
use hyper::upgrade::OnUpgrade;
use hyper_util::client::legacy::connect::capture_connection;
use hyper_util::rt::TokioIo;
use snafu::ResultExt;

use crate::admission::{Admission, AdmissionBounds, RelayPermit};
use crate::body::{BodySlot, client_body};
use crate::checks;
use crate::connection::{ClientConnection, Open, OpenBody};
use crate::crowd::{ClientBounds, Clients};
use crate::drain::{Drain, Phase};
use crate::error::{ConnectionLimitSnafu, RequestError, SdkPortSnafu, TicketSnafu};
use crate::headers::{strip_client, strip_hop_by_hop};
use crate::metrics::{
    AnswerCode, CutSide, EVENTS, ForwardOutcome, IngressEvent, METRICS, REQUESTS, RequestPhase,
    SdkOutcome, count_cut,
};
use crate::owner_client::{OwnerClients, Sent};
use crate::owners::{Attempts, Candidate, ControlPlane, MAX_CANDIDATES, OwnerLookup};
use crate::reload::Live;
use crate::request_log::{RequestLine, RequestLog};
use crate::route::{self, Domains, IngressOrigin, Redirect, Route, host_name};
use crate::sdk::{self, NativeStatus};
use crate::streams::OwnerStream;

/// The header that carries the verified ticket to the owner.
pub const CAPABILITY_HEADER: &str = "x-agentrun-capability";

/// The silence that stands for none: longer than a process lives.
const NO_SILENCE: Duration = Duration::from_secs(100 * 365 * 24 * 3600);

/// The body of every answer of the ingress.
pub type ProxyBody = UnsyncBoxBody<Bytes, Box<dyn StdError + Send + Sync>>;

fn boxed<B>(body: B) -> ProxyBody
where
    B: Body<Data = Bytes> + Send + 'static,
    B::Error: Into<Box<dyn StdError + Send + Sync>>,
{
    body.map_err(Into::into).boxed_unsync()
}

fn empty() -> ProxyBody {
    boxed(Empty::<Bytes>::new())
}

/// The settings of the request flow.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IngressSettings {
    /// The scheme sealed into the forwarded metadata.
    pub scheme: ForwardedScheme,
    /// The domains with a host for each port of a sandbox.
    pub domains: Domains,
    /// Relays at once.
    pub admission: AdmissionBounds,
    /// The bounds of client connections.
    pub clients: ClientBounds,
}

/// The public ingress of one replica.
pub struct PublicIngress<C> {
    settings: IngressSettings,
    live: ArcSwap<Live>,
    admission: Arc<Admission>,
    connections: Clients,
    owners: Arc<OwnerLookup<C>>,
    drain: Arc<Drain>,
    stalls: Arc<StallTable>,
    log: Arc<RequestLog>,
}

impl<C> std::fmt::Debug for PublicIngress<C> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PublicIngress")
            .field("settings", &self.settings)
            .field("relays", &self.admission.open())
            .finish_non_exhaustive()
    }
}

/// An owner's answer on its way to the client: it holds the permit, and keeps the client's
/// connection open, until it ends.
struct RelayBody {
    inner: StallBody<Incoming>,
    /// Whether the answer came over a connection that other requests share.
    shared: bool,
    /// Whether the owner's end of the answer came, or its failure.
    ended: bool,
    _permit: Option<RelayPermit>,
    open: Open,
}

impl Drop for RelayBody {
    fn drop(&mut self) {
        if !self.ended && !self.inner.is_end_stream() {
            let side = if self.open.connection().stop().is_cancelled() {
                CutSide::Stop
            } else {
                CutSide::Client
            };
            METRICS.relays_cut_total.with(side).inc();
        }
    }
}

impl Body for RelayBody {
    type Data = Bytes;
    type Error = hyper::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, hyper::Error>>> {
        let polled = Pin::new(&mut self.inner).poll_frame(cx);
        match &polled {
            Poll::Ready(Some(Err(error))) => {
                METRICS.relays_cut_total.with(CutSide::Owner).inc();
                if self.shared {
                    count_cut(error);
                }
                self.ended = true;
            }
            Poll::Ready(None) => self.ended = true,
            _ => {}
        }
        polled
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.inner.size_hint()
    }
}

struct Tunnel;

impl Tunnel {
    fn open() -> Self {
        METRICS.tunnels.inc();
        Tunnel
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        METRICS.tunnels.dec();
    }
}

/// One tunnel between a client and an owner.
struct Bridge {
    silence: Duration,
    /// The longest both sides take to hand over their streams once the heads are answered.
    open_within: Duration,
    stall: Option<StallWatch>,
    shared: bool,
    client: Arc<ClientConnection>,
    _owner: OwnerStream,
    _permit: Option<RelayPermit>,
}

impl Bridge {
    async fn run(self, client: OnUpgrade, owner: OnUpgrade) {
        let _tunnel = Tunnel::open();
        let stop = self.client.stop();
        let both = async { tokio::try_join!(client, owner) };
        let opened = tokio::select! {
            biased;
            () = stop.cancelled() => return,
            opened = tokio::time::timeout(self.open_within, both) => opened,
        };
        let Ok(Ok((client, owner))) = opened else {
            tracing::debug!("an upgrade did not complete on both sides");
            return;
        };
        let copied = copy_both(
            TokioIo::new(client),
            TokioIo::new(owner),
            Silence::Both(self.silence),
            self.stall.map(|watch| (Direction::Down, watch)),
            stop.cancelled(),
        )
        .await;
        match &copied.end {
            CopyEnd::Failed(error) if self.shared => count_cut(error),
            CopyEnd::Stopped(()) | CopyEnd::Silent(_) => {
                METRICS.relays_cut_total.with(CutSide::Stop).inc();
            }
            _ => {}
        }
        tracing::debug!(up = copied.up, down = copied.down, end = ?copied.end, "a tunnel ended");
    }
}

/// One request on its way to an owner.
struct Forward {
    live: Arc<Live>,
    request_id: RequestId,
    method: Method,
    headers: HeaderMap,
    route: Route,
    upgrade: bool,
    on_upgrade: Option<OnUpgrade>,
    cookie: Option<String>,
    permit: Option<RelayPermit>,
    slot: Arc<BodySlot>,
    client: Arc<ClientConnection>,
    open: Open,
}

/// Sends a browser to another URL. No cache keeps the answer: it names a ticket.
fn see_other(
    redirect: &Redirect,
    cookie: Option<&str>,
) -> Result<Response<ProxyBody>, RequestError> {
    let value = |text: &str| {
        HeaderValue::from_str(text)
            .map_err(|_| RequestError::malformed("the URL cannot be named in a header"))
    };
    let mut response = Response::new(empty());
    *response.status_mut() = StatusCode::SEE_OTHER;
    let headers = response.headers_mut();
    headers.insert(LOCATION, value(&redirect.location)?);
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    if let Some(cookie) = cookie {
        headers.insert(SET_COOKIE, value(cookie)?);
    }
    Ok(response)
}

/// The status of a guest that did not switch protocols, as an owner names it over HTTP/2.
fn not_switched(headers: &HeaderMap) -> Option<StatusCode> {
    StatusCode::from_bytes(headers.get(NOT_SWITCHED_HEADER)?.as_bytes()).ok()
}

/// The status an answer is counted and logged with: a sandbox that does not run is no failure of
/// the platform, though the SDK reads it as a `502`.
fn native_status<B>(response: &Response<B>) -> StatusCode {
    let native = response.extensions().get::<NativeStatus>();
    native.map_or(response.status(), |status| status.0)
}

fn is_not_here(response: &Response<Incoming>) -> bool {
    response.status() == StatusCode::MISDIRECTED_REQUEST
        && response
            .headers()
            .get(NOT_HERE_HEADER)
            .is_some_and(|v| v.as_bytes() == b"1")
}

fn text(body: &'static str, status: StatusCode) -> Response<ProxyBody> {
    let mut response = Response::new(boxed(http_body_util::Full::new(Bytes::from_static(
        body.as_bytes(),
    ))));
    *response.status_mut() = status;
    response
}

impl<C: ControlPlane> PublicIngress<C> {
    /// The ingress of one replica.
    pub fn new(
        settings: IngressSettings,
        live: Live,
        owners: Arc<OwnerLookup<C>>,
        drain: Arc<Drain>,
    ) -> Self {
        PublicIngress {
            admission: Admission::new(settings.admission),
            connections: Clients::new(settings.clients),
            settings,
            live: ArcSwap::from_pointee(live),
            owners,
            drain,
            stalls: StallTable::new(StallBounds::default()),
            log: Arc::default(),
        }
    }

    /// The client connections.
    pub(crate) fn connections(&self) -> &Clients {
        &self.connections
    }

    /// Whether `peer` is a trusted proxy, whose connections are those of many clients.
    pub(crate) fn is_proxy(&self, peer: std::net::IpAddr) -> bool {
        self.live.load().trusted.trusts(peer)
    }

    /// What a request that begins now works with.
    pub fn live(&self) -> Arc<Live> {
        self.live.load_full()
    }

    /// Gives the next requests another [`Live`]. One in hand keeps the one it has.
    pub fn install(&self, live: Live) {
        self.live.store(Arc::new(live));
    }

    /// The settings.
    pub fn settings(&self) -> &IngressSettings {
        &self.settings
    }

    /// The streams of shared connections whose clients may take nothing.
    pub fn stalls(&self) -> &Arc<StallTable> {
        &self.stalls
    }

    /// The owner lookup.
    pub fn owners(&self) -> &Arc<OwnerLookup<C>> {
        &self.owners
    }

    /// The drain.
    pub fn drain(&self) -> &Arc<Drain> {
        &self.drain
    }

    /// Answers one request that came over `client`.
    pub async fn handle(
        &self,
        request: Request<UnreadBody<Incoming>>,
        client: &Arc<ClientConnection>,
    ) -> Response<ProxyBody> {
        let open = client.open();
        let started = Instant::now();
        let (request_id, inbound) =
            request_id_from_header(request.headers().get(REQUEST_ID_HEADER));
        if inbound == InboundId::Replaced {
            EVENTS.record_invalid_request_id();
        }
        let mut line = RequestLine::new(request.method(), request_id);
        let to_sdk = self.names_the_sdk_origin(request.headers());
        let served = self.serve(request, client, open, &mut line).await;
        // Counted and timed at the answer's head: a relay's or a tunnel's life is not a
        // request's duration.
        let took = started.elapsed();
        let mut response = match served {
            Ok(response) => {
                if to_sdk {
                    METRICS.sdk_calls_total.with(SdkOutcome::PassedOn).inc();
                }
                self.log.answered(&line, native_status(&response), took);
                response
            }
            Err(error) => {
                let code = AnswerCode::from(error.data_plane_code());
                METRICS.refusals_total.with(code).inc();
                let answer = if to_sdk {
                    METRICS.sdk_calls_total.with(code.into()).inc();
                    error.refused().answer(line.port(), request_id)
                } else {
                    error.answer(request_id)
                }
                .map(boxed);
                self.log
                    .refused(&line, &error, native_status(&answer), took);
                answer
            }
        };
        // Last, and in the place of what a guest may have written there: this is the ID to ask for.
        if let Ok(id) = HeaderValue::from_str(&request_id.to_string()) {
            response.headers_mut().insert(REQUEST_ID_HEADER, id);
        }
        if self.drain.phase() != Phase::Open && response.status() != StatusCode::SWITCHING_PROTOCOLS
        {
            // The client's next request opens a connection, which the balancer leads elsewhere.
            response
                .headers_mut()
                .insert(CONNECTION, HeaderValue::from_static("close"));
        }
        REQUESTS.record(native_status(&response).as_u16(), took);
        response
    }

    /// Whether the request came to the SDK origin, also where it is refused before it is read.
    fn names_the_sdk_origin(&self, headers: &HeaderMap) -> bool {
        self.settings.domains.sdk.is_some()
            && headers
                .get(HOST)
                .and_then(|host| host.to_str().ok())
                .and_then(|host| Some(self.settings.domains.label(&host_name(host))?.0))
                == Some(IngressOrigin::Sdk)
    }

    /// The answer to a health probe. On a host that names a sandbox the path is the sandbox's.
    fn health(&self, parts: &http::request::Parts) -> Option<Response<ProxyBody>> {
        if !matches!(parts.method, Method::GET | Method::HEAD)
            || !matches!(parts.uri.path(), "/livez" | "/readyz")
        {
            return None;
        }
        let mut hosts = parts.headers.get_all(HOST).iter();
        if let Some(host) = hosts.next()
            && (hosts.next().is_some()
                || self
                    .settings
                    .domains
                    .label(&host_name(host.to_str().ok()?))
                    .is_some())
        {
            return None;
        }
        match parts.uri.path() {
            "/livez" => Some(text("ok\n", StatusCode::OK)),
            "/readyz" if self.drain.phase() != Phase::Open => {
                Some(text("stopping\n", StatusCode::SERVICE_UNAVAILABLE))
            }
            "/readyz" if self.owners.ready() => Some(text("ready\n", StatusCode::OK)),
            "/readyz" => Some(text("no node table yet\n", StatusCode::SERVICE_UNAVAILABLE)),
            _ => None,
        }
    }

    async fn serve(
        &self,
        request: Request<UnreadBody<Incoming>>,
        connection: &Arc<ClientConnection>,
        open: Open,
        line: &mut RequestLine,
    ) -> Result<Response<ProxyBody>, RequestError> {
        let request_id = line.request_id;
        let (mut parts, body) = request.into_parts();
        // Before every rule for requests: a probe may be HTTP/1.0 without a Host, and one that
        // meets a drain asks whether the process lives.
        if let Some(health) = self.health(&parts) {
            return Ok(health);
        }
        if !self.drain.is_open() {
            return Err(RequestError::owner_unavailable(
                "the ingress replica is draining",
            ));
        }
        let shape = checks::check(&parts)?;
        let route = route::parse(
            parts.uri.path(),
            parts.uri.query(),
            &shape.host,
            &self.settings.domains,
        )?;
        line.routed(&route);
        if route.port == SDK_DAEMON_PORT {
            match route.origin {
                IngressOrigin::Path | IngressOrigin::Browser => {
                    return SdkPortSnafu { port: route.port }.fail();
                }
                IngressOrigin::Sdk if shape.upgrade.is_some() => {
                    return Err(RequestError::malformed("an upgrade on the SDK route"));
                }
                IngressOrigin::Sdk => {}
            }
        }
        let token = route::ticket(&route, &parts.headers)?;
        let now = now_secs();
        let live = self.live();
        let access = Access::Ingress(route.port);
        let began = Instant::now();
        let checked = live
            .verifier
            .authorize(token.as_bytes(), now, &route.sandbox, access);
        METRICS.observe(RequestPhase::Verify, began);
        METRICS.ticket_checks_total.with((&checked).into()).inc();
        let ticket = checked.context(TicketSnafu)?.ticket;
        connection.prove();
        let redirect = route::redirect(
            &route,
            &parts.method,
            &parts.headers,
            &shape.host,
            self.settings.scheme,
            &self.settings.domains,
            &token,
        );
        if let Some(redirect) = redirect {
            let cookie = redirect
                .keep
                .then(|| route::set_cookie(&route, &token, ticket.remaining_secs(now)));
            return see_other(&redirect, cookie.as_deref());
        }
        let permit = self
            .admission
            .admit(route.sandbox)
            .map_err(|bound| ConnectionLimitSnafu { bound }.build())?;
        let peer = connection.peer().ip();
        if live.trusted.is_ambiguous(peer, &parts.headers) {
            EVENTS.record(IngressEvent::AmbiguousForwardedFor);
        }
        let client = live.trusted.client(peer, &parts.headers).to_string();
        let upgrade = shape.upgrade.is_some();
        let on_upgrade = if upgrade {
            parts.extensions.remove::<OnUpgrade>()
        } else {
            None
        };
        let headers = self.forward_headers(
            &live.forwarding,
            std::mem::take(&mut parts.headers),
            &parts.method,
            &route,
            &shape.host,
            upgrade,
            &token,
            &client,
            now,
            request_id,
        )?;
        let cookie = route
            .cap
            .as_ref()
            .map(|_| route::set_cookie(&route, &token, ticket.remaining_secs(now)));
        let forward = Forward {
            live,
            request_id,
            method: parts.method,
            headers,
            route,
            upgrade,
            on_upgrade,
            cookie,
            permit: Some(permit),
            slot: BodySlot::new(if body.is_end_stream() {
                client_body(body)
            } else {
                OpenBody::new(body, open.clone()).boxed_unsync()
            }),
            client: Arc::clone(connection),
            open,
        };
        self.forward(forward).await
    }

    #[allow(clippy::too_many_arguments)]
    fn forward_headers(
        &self,
        forwarding: &ForwardingKey,
        mut headers: HeaderMap,
        method: &Method,
        route: &Route,
        host: &str,
        upgrade: bool,
        token: &str,
        client: &str,
        now: i64,
        request_id: RequestId,
    ) -> Result<HeaderMap, RequestError> {
        strip_client(&mut headers, route.origin);
        let metadata = ForwardedMetadata {
            at: now,
            client,
            scheme: self.settings.scheme,
            sandbox_id: &route.sandbox_text,
            port: route.port,
            method: method.as_str(),
            path: &route.guest_path,
            host,
            ticket: token,
        };
        let signature = metadata.sign(forwarding);
        let value = |text: &str| {
            HeaderValue::from_str(text)
                .map_err(|_| RequestError::malformed("a forwarded value is not a header value"))
        };
        headers.insert(CAPABILITY_HEADER, value(token)?);
        headers.insert(FORWARDED_FOR_HEADER, value(client)?);
        headers.insert(
            FORWARDED_PROTO_HEADER,
            HeaderValue::from_static(self.settings.scheme.as_str()),
        );
        headers.insert(FORWARDED_AT_HEADER, HeaderValue::from(now));
        headers.insert(FORWARDED_SIGNATURE_HEADER, value(signature.as_str())?);
        headers.insert(REQUEST_ID_HEADER, value(&request_id.to_string())?);
        if upgrade {
            headers.insert(CONNECTION, HeaderValue::from_static("upgrade"));
            headers.insert(UPGRADE, HeaderValue::from_static("websocket"));
        }
        Ok(headers)
    }

    fn owner_request(
        &self,
        origin: &str,
        forward: &Forward,
    ) -> Result<Request<crate::body::LentBody>, RequestError> {
        let uri = format!(
            "{origin}/internal/v1/ingress/{}/{}{}",
            forward.route.sandbox_text, forward.route.port, forward.route.guest_path
        );
        let mut request = Request::new(forward.slot.lend());
        *request.uri_mut() = Uri::try_from(uri)
            .map_err(|_| RequestError::malformed("the path cannot be forwarded"))?;
        // Another owner may have to follow this one.
        *request.headers_mut() = forward.headers.clone();
        *request.method_mut() = forward.method.clone();
        if OwnerClients::is_tls(origin) {
            let headers = request.headers_mut();
            headers.remove(CONNECTION);
            headers.remove(UPGRADE);
            if forward.upgrade {
                // An upgrade to a TLS owner is an extended CONNECT stream.
                *request.method_mut() = Method::CONNECT;
                request
                    .extensions_mut()
                    .insert(hyper::ext::Protocol::from("websocket"));
            }
        }
        Ok(request)
    }

    /// Waits for an owner's answer head: the wait restarts with each frame of the request's body.
    async fn send(
        &self,
        origin: &str,
        forward: &Forward,
        mut request: Request<crate::body::LentBody>,
    ) -> Result<Sent, Unanswered> {
        let live = &forward.live;
        let began = Instant::now();
        let mut connected = capture_connection(&mut request);
        let mut connected = pin!(connected.wait_for_connection_metadata());
        let mut connected_at = None;
        let sent = live.clients.send(origin, &forward.route.sandbox, request);
        let mut answered = pin!(await_head(sent, forward.slot.progress(), live.head_bounds));
        let answered = poll_fn(|cx| {
            // The request first: one that finds an open connection has it after this poll.
            let polled = answered.as_mut().poll(cx);
            if connected_at.is_none()
                && let Poll::Ready(connection) = connected.as_mut().poll(cx)
                && connection.is_some()
            {
                connected_at = Some(METRICS.observe(RequestPhase::Connect, began));
            }
            polled
        })
        .await;
        match connected_at {
            Some(at) => METRICS.observe(RequestPhase::Head, at),
            None => METRICS.observe(RequestPhase::Connect, began),
        };
        answered
    }

    async fn forward(&self, mut forward: Forward) -> Result<Response<ProxyBody>, RequestError> {
        let sandbox = forward.route.sandbox;
        let mut attempts = Attempts::of(forward.request_id);
        let mut redial: Option<Arc<str>> = None;
        let mut redialed = false;
        let mut tried = false;
        while attempts.count() < MAX_CANDIDATES {
            let origin = match redial.take() {
                Some(origin) => origin,
                None => {
                    let began = Instant::now();
                    let found = self.owners.next(&sandbox, &attempts).await;
                    METRICS.observe(RequestPhase::Lookup, began);
                    match found {
                        Candidate::Owner { origin, .. } => origin,
                        Candidate::Refuse {
                            refusal,
                            retry_after,
                        } => return Err(refusal.error(retry_after)),
                    }
                }
            };
            if std::mem::replace(&mut tried, true) && !forward.slot.take_back() {
                METRICS.body_resend_refused_total.inc();
                return Err(RequestError::owner_unavailable(
                    "the request's body already went",
                ));
            }
            let request = self.owner_request(&origin, &forward)?;
            let sent = self.send(&origin, &forward, request).await;
            if let Ok(Sent::Answered(response)) = &sent {
                self.owners.peers().answered(&origin);
                if !is_not_here(response) {
                    forward.slot.settle();
                }
            }
            match sent {
                Ok(Sent::Answered(response)) if is_not_here(&response) => {
                    METRICS.forwards_total.with(ForwardOutcome::NotHere).inc();
                    self.owners.passed(&sandbox, &origin);
                    attempts.not_here(&origin);
                    if !forward.slot.is_whole() {
                        METRICS.body_resend_refused_total.inc();
                        // This request is not sent again. An owner found now serves the client's
                        // retry; a settled refusal spares it one.
                        if let Candidate::Refuse {
                            refusal,
                            retry_after,
                        } = self.owners.resolve(&sandbox, &attempts).await
                            && refusal.is_settled()
                        {
                            return Err(refusal.error(retry_after));
                        }
                        return Err(RequestError::owner_unavailable(
                            "the sandbox moved after the request's body went",
                        ));
                    }
                }
                Ok(Sent::Answered(response))
                    if forward.route.origin == IngressOrigin::Sdk
                        && sdk::is_refusal(response.headers()) =>
                {
                    METRICS.forwards_total.with(ForwardOutcome::Answered).inc();
                    let refused = sdk::read(response).await;
                    return Ok(refused
                        .answer(Some(forward.route.port), forward.request_id)
                        .map(boxed));
                }
                Ok(Sent::Answered(response)) => {
                    return self.answer(response, &origin, &mut forward);
                }
                Ok(Sent::NeverConnected { reason, dialed }) => {
                    if !dialed && !std::mem::replace(&mut redialed, true) {
                        tracing::debug!(owner = %origin, reason = %reason, "another request's dial was given up; dialling again");
                        redial = Some(origin);
                        continue;
                    }
                    METRICS
                        .forwards_total
                        .with(ForwardOutcome::Unreachable)
                        .inc();
                    tracing::debug!(owner = %origin, reason = %reason, "an owner could not be reached");
                    self.owners.peers().unreachable(&origin);
                    self.owners.passed(&sandbox, &origin);
                    attempts.unreachable(&origin);
                }
                Ok(Sent::Failed(reason)) => {
                    METRICS.forwards_total.with(ForwardOutcome::Failed).inc();
                    tracing::debug!(owner = %origin, reason = %reason, "an owner did not answer");
                    if !forward.slot.is_broken() {
                        self.owners.peers().silent(&origin);
                    }
                    return Err(RequestError::outcome_unknown(
                        "the owner did not answer",
                        &forward.method,
                    ));
                }
                Err(unanswered) => {
                    METRICS.forwards_total.with(ForwardOutcome::TimedOut).inc();
                    let reason = match unanswered {
                        Unanswered::Head => {
                            self.owners.peers().silent(&origin);
                            "the owner did not answer in time"
                        }
                        Unanswered::BodyIdle => "the request's body stood still",
                    };
                    return Err(RequestError::outcome_unknown(reason, &forward.method));
                }
            }
        }
        Err(RequestError::owner_unavailable(
            "no candidate owner holds the sandbox",
        ))
    }

    fn answer(
        &self,
        mut response: Response<Incoming>,
        origin: &Arc<str>,
        forward: &mut Forward,
    ) -> Result<Response<ProxyBody>, RequestError> {
        // The connection to a TLS owner carries the streams of many sandboxes.
        let shared = response.version() == http::Version::HTTP_2;
        let kept_status = if shared && forward.upgrade {
            not_switched(response.headers())
        } else {
            None
        };
        let switched = response.status() == StatusCode::SWITCHING_PROTOCOLS
            || (forward.upgrade
                && shared
                && kept_status.is_none()
                && response.status() == StatusCode::OK);
        if switched {
            let Some(client_upgrade) = forward.on_upgrade.take() else {
                METRICS.forwards_total.with(ForwardOutcome::Failed).inc();
                return Err(RequestError::outcome_unknown(
                    "the owner switched protocols unasked",
                    &forward.method,
                ));
            };
            if !response.headers().contains_key(SEC_WEBSOCKET_ACCEPT) {
                // The client would refuse this handshake without saying why. The value is not
                // computed here: a guest that serves no WebSocket would then look like one.
                METRICS.forwards_total.with(ForwardOutcome::Failed).inc();
                tracing::warn!(
                    sandbox = %forward.route.sandbox, port = forward.route.port,
                    "an upgrade was answered without the client's accept value"
                );
                return Err(RequestError::outcome_unknown(
                    "the upgrade was answered without an accept value",
                    &forward.method,
                ));
            }
            METRICS.forwards_total.with(ForwardOutcome::Upgraded).inc();
            let owner_upgrade = hyper::upgrade::on(&mut response);
            let (mut parts, _) = response.into_parts();
            parts.status = StatusCode::SWITCHING_PROTOCOLS;
            parts.version = http::Version::HTTP_11;
            strip_hop_by_hop(&mut parts.headers);
            parts.headers.remove(NOT_HERE_HEADER);
            parts.headers.remove(CONTENT_LENGTH);
            parts
                .headers
                .insert(CONNECTION, HeaderValue::from_static("upgrade"));
            parts
                .headers
                .insert(UPGRADE, HeaderValue::from_static("websocket"));
            if let Some(cookie) = &forward.cookie
                && let Ok(value) = HeaderValue::from_str(cookie)
            {
                parts.headers.append(SET_COOKIE, value);
            }
            let tunnel = Bridge {
                silence: forward.live.connection.silence.unwrap_or(NO_SILENCE),
                open_within: forward.live.head_bounds.head,
                stall: shared.then(|| {
                    let end = forward.client.stop().clone();
                    self.stalls.watch(forward.route.sandbox, end)
                }),
                shared,
                client: Arc::clone(&forward.client),
                _owner: self
                    .owners
                    .streams()
                    .open(origin, forward.client.stop().clone()),
                _permit: forward.permit.take(),
            };
            tokio::spawn(tunnel.run(client_upgrade, owner_upgrade));
            return Ok(Response::from_parts(parts, empty()));
        }
        METRICS.forwards_total.with(ForwardOutcome::Answered).inc();
        let (mut parts, body) = response.into_parts();
        // The version is this hop's: an owner's HTTP/1.0 would end the client's connection.
        parts.version = http::Version::HTTP_11;
        strip_hop_by_hop(&mut parts.headers);
        parts.headers.remove(NOT_HERE_HEADER);
        parts.headers.remove(NOT_SWITCHED_HEADER);
        parts.headers.remove(REFUSED_HEADER);
        if let Some(status) = kept_status {
            parts.status = status;
        }
        if let Some(cookie) = &forward.cookie
            && let Ok(value) = HeaderValue::from_str(cookie)
        {
            parts.headers.append(SET_COOKIE, value);
        }
        let permit = forward.permit.take();
        let watch = shared.then(|| {
            let end = forward.client.stop().clone();
            self.stalls.watch(forward.route.sandbox, end)
        });
        Ok(Response::from_parts(
            parts,
            boxed(RelayBody {
                inner: StallBody::new(body, watch),
                shared,
                ended: false,
                _permit: permit,
                open: forward.open.clone(),
            }),
        ))
    }
}
