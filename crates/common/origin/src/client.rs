//! The origin's HTTP client.
//!
//! HTTP/1 only, one request on a connection at a time, over rustls (ring) with the host's native
//! roots. A new connection tries the other address family after 50 ms; the receive buffer is set
//! to 4 MiB where the kernel grants all of it, and left to the kernel elsewhere. A response is at most 64 MiB. Only a `206` answers a ranged GET: a `200` is refused
//! before its body is read, `Content-Range` must name exactly the interval asked (absent is
//! accepted), and a clean body of the wrong length is refused. At most 5 redirects; the
//! credential is dropped on a redirect to another origin.
//!
//! A request's timeout bounds its response head and each body frame. A body that delivers no
//! byte for `body_stall_percent` of the timeout is given up as retryable and its connection
//! closed, if a stall token is held: completed requests earn five tokens in a hundred, eight
//! held. A stall bound under 1 s gives nothing up.

use std::fmt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use http::header::{AUTHORIZATION, CONTENT_LENGTH, CONTENT_RANGE, HOST, LOCATION, RANGE};
use http::{HeaderMap, HeaderValue, Method, Request, StatusCode, Uri};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::{TokioExecutor, TokioTimer};
use snafu::ResultExt;
use tokio::time::Instant;

use crate::error::{
    AddressDeniedSnafu, BodySnafu, Fault, OriginError, RequestSnafu, Result, StalledSnafu,
    StatusSnafu, TimeoutSnafu, TlsRootsSnafu, TransportSnafu, config, refused,
};
use crate::filter::{AddressFilter, Resolver, denied_host};
use crate::latency::FirstByteTimes;
use crate::outage::{Asked, Outage};
use crate::refusal::{Refusal, name_the_clocks};
use crate::xml;

/// A response is at most this long.
pub const MAX_RESPONSE_BYTES: u64 = 64 << 20;
/// The receive buffer of a connection.
pub const RECV_BUFFER_BYTES: usize = 4 << 20;
/// The wait before a new connection tries the other address family.
pub const HAPPY_EYEBALLS: Duration = Duration::from_millis(50);
/// Redirects followed at most.
pub const MAX_REDIRECTS: u32 = 5;
/// The default share of a request's timeout a body may stay silent.
pub const BODY_STALL_PERCENT: u32 = 50;
/// The shortest stall bound that gives a body up.
pub const MIN_STALL: Duration = Duration::from_secs(1);
/// Stall tokens held at most, in hundredths.
const STALL_TOKENS_MAX: u32 = 800;
/// What one completed request earns, in hundredths of a token.
const STALL_TOKEN_EARNED: u32 = 5;
/// The longest error body read for its code.
const MAX_ERROR_BODY: u64 = 64 << 10;

/// The longest an error body is waited for.
const ERROR_BODY_WAIT: Duration = Duration::from_millis(250);

/// The most a process may ask for as a socket's receive buffer, read once.
static RECV_BUFFER_LIMIT: LazyLock<Option<usize>> = LazyLock::new(|| {
    let limit = std::fs::read_to_string("/proc/sys/net/core/rmem_max")
        .ok()
        .and_then(|text| text.trim().parse().ok());
    if cfg!(target_os = "linux") && granted_buffer(RECV_BUFFER_BYTES, limit).is_none() {
        tracing::warn!(
            limit,
            wanted = RECV_BUFFER_BYTES,
            "net.core.rmem_max is below the receive buffer of an origin's connection: the kernel sizes it"
        );
    }
    limit
});

/// The receive buffer to ask for where the kernel's limit is `limit`. The kernel cuts a larger
/// request without an error, and a buffer that was set grows no more: one that would be cut is
/// not asked for, and a limit that cannot be read counts as too small.
fn granted_buffer(wanted: usize, limit: Option<usize>) -> Option<usize> {
    limit.is_some_and(|limit| limit >= wanted).then_some(wanted)
}

/// The client's settings.
#[derive(Clone, Debug)]
pub struct ClientSettings {
    /// The wait before a new connection tries the other address family.
    pub happy_eyeballs: Duration,
    /// The receive buffer set on each connection, where the kernel grants all of it.
    pub recv_buffer_bytes: usize,
    /// The longest response body.
    pub max_response_bytes: u64,
    /// Redirects followed at most.
    pub max_redirects: u32,
    /// The share of a request's timeout a body may stay silent before it is given up: 0 gives
    /// nothing up; above 100 is refused.
    pub body_stall_percent: u32,
    /// How long an idle connection stays pooled.
    pub pool_idle_timeout: Duration,
}

impl Default for ClientSettings {
    fn default() -> Self {
        ClientSettings {
            happy_eyeballs: HAPPY_EYEBALLS,
            recv_buffer_bytes: RECV_BUFFER_BYTES,
            max_response_bytes: MAX_RESPONSE_BYTES,
            max_redirects: MAX_REDIRECTS,
            body_stall_percent: BODY_STALL_PERCENT,
            pool_idle_timeout: Duration::from_secs(90),
        }
    }
}

/// Adds a credential to a request about to be sent.
pub trait Authorize: Send + Sync {
    /// Adds the credential headers to `request`, whose body is `body`.
    fn authorize(&self, request: &mut http::request::Parts, body: &Bytes) -> Result<()>;
}

/// A fixed `Authorization` value; it prints as nothing.
#[derive(Clone)]
pub struct StaticAuthorization(HeaderValue);

impl StaticAuthorization {
    /// An authorization of `value`, trimmed.
    pub fn new(value: &str) -> Result<Self> {
        let mut header = HeaderValue::from_str(value.trim()).map_err(|_| {
            RequestSnafu {
                reason: "an authorization that is not a header value",
            }
            .build()
        })?;
        header.set_sensitive(true);
        Ok(StaticAuthorization(header))
    }
}

impl fmt::Debug for StaticAuthorization {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StaticAuthorization(..)")
    }
}

impl Authorize for StaticAuthorization {
    fn authorize(&self, request: &mut http::request::Parts, _body: &Bytes) -> Result<()> {
        request.headers.insert(AUTHORIZATION, self.0.clone());
        Ok(())
    }
}

/// One request to an origin.
#[derive(Clone, Debug)]
pub struct OriginRequest {
    /// The method.
    pub method: Method,
    /// The absolute URI.
    pub uri: Uri,
    /// Headers besides `Host` and the credential.
    pub headers: HeaderMap,
    /// The body; empty for none.
    pub body: Bytes,
    /// The bound on the response head and on each body frame.
    pub timeout: Duration,
    /// An end-to-end bound, if any: no wait passes it.
    pub deadline: Option<Instant>,
    /// What the request does, for its errors.
    pub what: &'static str,
}

impl OriginRequest {
    /// A request with an empty body and no deadline.
    pub fn new(method: Method, uri: Uri, timeout: Duration, what: &'static str) -> Self {
        OriginRequest {
            method,
            uri,
            headers: HeaderMap::new(),
            body: Bytes::new(),
            timeout,
            deadline: None,
            what,
        }
    }
}

/// Stall tokens: completed requests earn them, a give-up spends one.
#[derive(Debug)]
struct StallTokens {
    hundredths: AtomicU32,
}

impl StallTokens {
    fn earn(&self) {
        let _ = self
            .hundredths
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |held| {
                (held < STALL_TOKENS_MAX).then(|| (held + STALL_TOKEN_EARNED).min(STALL_TOKENS_MAX))
            });
    }

    fn spend(&self) -> bool {
        self.hundredths
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |held| {
                held.checked_sub(100)
            })
            .is_ok()
    }
}

type Connector = HttpsConnector<HttpConnector<Resolver>>;

struct ClientInner {
    http: Client<Connector, Full<Bytes>>,
    settings: ClientSettings,
    /// The addresses it may dial; any without one.
    filter: Option<AddressFilter>,
    stall_tokens: StallTokens,
    first_byte: FirstByteTimes,
    outage: Outage,
}

/// The HTTP client of one origin: its connections, its stall tokens and its recent times to the
/// first byte. Cheap to clone; every clone shares them.
#[derive(Clone)]
pub struct OriginClient {
    inner: Arc<ClientInner>,
}

impl fmt::Debug for OriginClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OriginClient")
            .field("settings", &self.inner.settings)
            .field("stall_tokens", &self.stall_tokens())
            .field("first_byte", &self.inner.first_byte)
            .finish()
    }
}

impl OriginClient {
    /// A client that trusts the host's native roots.
    pub fn new(settings: ClientSettings) -> Result<Self> {
        Self::over(settings, None, Resolver::new(None))
    }

    /// The same, dialling only the addresses `filter` admits: for a URL that somebody else
    /// wrote.
    pub fn within(settings: ClientSettings, filter: AddressFilter) -> Result<Self> {
        let resolver = Resolver::new(Some(filter.clone()));
        Self::over(settings, Some(filter), resolver)
    }

    /// A client with its own TLS configuration (a private gateway's CA; tests).
    pub fn with_tls_config(settings: ClientSettings, tls: rustls::ClientConfig) -> Result<Self> {
        let builder = HttpsConnectorBuilder::new().with_tls_config(tls);
        Self::build(settings, builder, None, Resolver::new(None))
    }

    /// A client of plain-HTTP origins: TLS with no trusted root, so an `https` origin is refused
    /// at its handshake (single-host drills; tests).
    pub fn plain(settings: ClientSettings) -> Result<Self> {
        let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .map_err(|error| {
            RequestSnafu {
                reason: format!("TLS configuration: {error}"),
            }
            .build()
        })?
        .with_root_certificates(rustls::RootCertStore::empty())
        .with_no_client_auth();
        Self::with_tls_config(settings, tls)
    }

    /// A client with the host's native roots that asks `resolver` for the addresses of a name.
    pub(crate) fn over(
        settings: ClientSettings,
        filter: Option<AddressFilter>,
        resolver: Resolver,
    ) -> Result<Self> {
        let builder = HttpsConnectorBuilder::new()
            .with_provider_and_native_roots(rustls::crypto::ring::default_provider())
            .context(TlsRootsSnafu)?;
        Self::build(settings, builder, filter, resolver)
    }

    fn build(
        settings: ClientSettings,
        builder: HttpsConnectorBuilder<hyper_rustls::builderstates::WantsSchemes>,
        filter: Option<AddressFilter>,
        resolver: Resolver,
    ) -> Result<Self> {
        if settings.body_stall_percent > 100 {
            return config(format!(
                "body_stall_percent {} is above 100",
                settings.body_stall_percent
            ));
        }
        if settings.max_redirects > 20 {
            return config("more than 20 redirects");
        }
        let mut http = HttpConnector::new_with_resolver(resolver);
        http.enforce_http(false);
        http.set_happy_eyeballs_timeout(Some(settings.happy_eyeballs));
        http.set_recv_buffer_size(granted_buffer(
            settings.recv_buffer_bytes,
            *RECV_BUFFER_LIMIT,
        ));
        http.set_nodelay(true);
        let connector = builder.https_or_http().enable_http1().wrap_connector(http);
        let client = Client::builder(TokioExecutor::new())
            .pool_timer(TokioTimer::new())
            .pool_idle_timeout(settings.pool_idle_timeout)
            // A kept connection that the origin closed as the request was given to it carried
            // nothing of it: the request goes on another one and costs no attempt.
            .retry_canceled_requests(true)
            .build(connector);
        Ok(OriginClient {
            inner: Arc::new(ClientInner {
                http: client,
                settings,
                filter,
                stall_tokens: StallTokens {
                    hundredths: AtomicU32::new(STALL_TOKENS_MAX),
                },
                first_byte: FirstByteTimes::new(),
                outage: Outage::default(),
            }),
        })
    }

    /// The client's settings.
    pub fn settings(&self) -> &ClientSettings {
        &self.inner.settings
    }

    /// The recent times to the first byte of the ranged reads the origin served, and of no other
    /// request: the head of an upload's answer comes after its body, and one of a HEAD or of a
    /// refusal needs no object read.
    pub fn first_byte_times(&self) -> &FirstByteTimes {
        &self.inner.first_byte
    }

    /// Whether the origin answers at all, as the requests of every clone saw it.
    pub fn outage(&self) -> &Outage {
        &self.inner.outage
    }

    /// Stall tokens held, in hundredths.
    pub fn stall_tokens(&self) -> u32 {
        self.inner.stall_tokens.hundredths.load(Ordering::Relaxed)
    }

    /// The stall bound of a request with `timeout`, if a stall gives the body up.
    pub fn stall_bound(&self, timeout: Duration) -> Option<Duration> {
        let percent = self.inner.settings.body_stall_percent;
        let bound = timeout * percent / 100;
        (percent > 0 && bound >= MIN_STALL).then_some(bound)
    }

    /// Sends `request`, following redirects, and answers its head; the body streams after.
    pub async fn send(
        &self,
        request: OriginRequest,
        auth: Option<&dyn Authorize>,
    ) -> Result<OriginResponse> {
        let OriginRequest {
            mut method,
            mut uri,
            headers,
            mut body,
            timeout,
            deadline,
            what,
        } = request;
        let origin = OriginOf::of(&uri)?;
        let mut redirects = 0;
        // Once a redirect named another host, that host chose the way: the credential is not sent
        // again, wherever the way leads.
        let mut same_origin = true;
        loop {
            same_origin &= OriginOf::of(&uri)? == origin;
            if let Some(filter) = &self.inner.filter {
                filter.check(&uri)?;
            }
            let mut builder = Request::builder().method(method.clone()).uri(uri.clone());
            if let Some(map) = builder.headers_mut() {
                for (name, value) in &headers {
                    if name != HOST && name != AUTHORIZATION {
                        map.append(name, value.clone());
                    }
                }
                if !body.is_empty() || method == Method::PUT || method == Method::POST {
                    map.insert(CONTENT_LENGTH, HeaderValue::from(body.len()));
                }
            }
            let built = builder.body(()).map_err(|error| {
                RequestSnafu {
                    reason: error.to_string(),
                }
                .build()
            })?;
            let (mut parts, ()) = built.into_parts();
            if let Some(authority) = uri.authority() {
                let host = HeaderValue::from_str(authority.as_str()).map_err(|_| {
                    RequestSnafu {
                        reason: "an authority that is not a header value",
                    }
                    .build()
                })?;
                parts.headers.insert(HOST, host);
            }
            if same_origin && let Some(auth) = auth {
                auth.authorize(&mut parts, &body)?;
            }
            let wire = Request::from_parts(parts, Full::new(body.clone()));
            let head_wait = bounded(timeout, deadline);
            let asked = (redirects == 0)
                .then(|| Asked::new(&self.inner.outage, Instant::now() + head_wait));
            let response =
                match tokio::time::timeout(head_wait, self.inner.http.request(wire)).await {
                    Ok(Ok(response)) => response,
                    Ok(Err(error)) => {
                        let denied = denied_host(&error);
                        if let Some(asked) = asked {
                            match denied {
                                Some(_) => asked.unsent(),
                                None => asked.settle(false),
                            }
                        }
                        return match denied {
                            Some(host) => AddressDeniedSnafu { host }.fail(),
                            None => Err(error).context(TransportSnafu),
                        };
                    }
                    Err(_) => {
                        if let Some(asked) = asked {
                            asked.settle(false);
                        }
                        return TimeoutSnafu {
                            what: "the response head",
                            after: head_wait,
                        }
                        .fail();
                    }
                };
            let status = response.status();
            if let Some(asked) = asked {
                asked.settle(Fault::of_status(status.as_u16()) != Fault::NotNow);
            }
            if is_redirect(status) {
                redirects += 1;
                if redirects > self.inner.settings.max_redirects {
                    return refused(what, format!("more than {} redirects", redirects - 1));
                }
                let Some(next) = response
                    .headers()
                    .get(LOCATION)
                    .and_then(|l| l.to_str().ok())
                    .and_then(|l| resolve(&uri, l))
                else {
                    return refused(what, "a bad redirect");
                };
                if status == StatusCode::SEE_OTHER {
                    method = Method::GET;
                    body = Bytes::new();
                }
                uri = next;
                continue;
            }
            let (parts, incoming) = response.into_parts();
            let stall = self.stall_bound(timeout);
            return Ok(OriginResponse {
                status: parts.status,
                headers: parts.headers,
                body: ResponseBody {
                    incoming: Some(incoming),
                    client: Arc::clone(&self.inner),
                    timeout,
                    deadline,
                    stall,
                    received: 0,
                    limit: self.inner.settings.max_response_bytes,
                    what,
                },
                what,
            });
        }
    }

    /// Sends a ranged GET for `length` bytes at `offset` and checks its head: only a `206` whose
    /// `Content-Range` names exactly the interval asked. One without it may carry any bytes, and
    /// they would reach a reader before their length is known.
    pub async fn get_range(
        &self,
        mut request: OriginRequest,
        offset: u64,
        length: u64,
        auth: Option<&dyn Authorize>,
    ) -> Result<RangeBody> {
        if length == 0 {
            return RequestSnafu {
                reason: "a ranged read of no bytes",
            }
            .fail();
        }
        if length > self.inner.settings.max_response_bytes {
            return RequestSnafu {
                reason: format!("a ranged read of {length} bytes passes the response bound"),
            }
            .fail();
        }
        let Some(last) = offset.checked_add(length - 1) else {
            return RequestSnafu {
                reason: "a range past 2^64",
            }
            .fail();
        };
        let range = HeaderValue::from_str(&format!("bytes={offset}-{last}")).map_err(|_| {
            RequestSnafu {
                reason: "a range header",
            }
            .build()
        })?;
        request.headers.insert(RANGE, range);
        let what = request.what;
        let asked = Instant::now();
        let response = self.send(request, auth).await?;
        match response.status.as_u16() {
            206 => self.inner.first_byte.record(asked.elapsed()),
            200 => return refused(what, "a 200 to a ranged read"),
            status => return response.fail(status).await,
        }
        let named = response.header(CONTENT_RANGE.as_str());
        let Some((first, end, total)) = named.and_then(parse_content_range) else {
            return refused(what, "a 206 with no readable Content-Range");
        };
        if first != offset || end != last {
            return refused(
                what,
                format!("Content-Range {first}-{end} for the asked {offset}-{last}"),
            );
        }
        if let Some(declared) = response.content_length()
            && declared != length
        {
            return refused(
                what,
                format!("Content-Length {declared} for {length} asked"),
            );
        }
        Ok(RangeBody {
            body: response.body,
            expected: length,
            total,
            headers: response.headers,
        })
    }
}

fn bounded(timeout: Duration, deadline: Option<Instant>) -> Duration {
    match deadline {
        Some(deadline) => timeout.min(deadline.saturating_duration_since(Instant::now())),
        None => timeout,
    }
}

fn is_redirect(status: StatusCode) -> bool {
    matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308)
}

/// The scheme, host and port of a URI: what "the same origin" compares.
#[derive(Clone, Debug, PartialEq, Eq)]
struct OriginOf {
    scheme: String,
    host: String,
    port: u16,
}

impl OriginOf {
    fn of(uri: &Uri) -> Result<OriginOf> {
        let (Some(scheme), Some(host)) = (uri.scheme_str(), uri.host()) else {
            return RequestSnafu {
                reason: format!("{uri} is not an absolute URI"),
            }
            .fail();
        };
        let scheme = scheme.to_ascii_lowercase();
        let port = match (uri.port_u16(), scheme.as_str()) {
            (Some(port), _) => port,
            (None, "https") => 443,
            (None, "http") => 80,
            (None, _) => {
                return RequestSnafu {
                    reason: format!("{uri} has neither an http nor an https scheme"),
                }
                .fail();
            }
        };
        Ok(OriginOf {
            scheme,
            host: host.to_ascii_lowercase(),
            port,
        })
    }
}

/// Resolves a `Location` against the URI it answered.
fn resolve(base: &Uri, location: &str) -> Option<Uri> {
    let target: Uri = location.parse().ok()?;
    if target.scheme().is_some() {
        let scheme = target.scheme_str()?;
        return (scheme == "http" || scheme == "https").then_some(target);
    }
    let path = target.path_and_query()?.as_str();
    if !path.starts_with('/') {
        return None;
    }
    Uri::builder()
        .scheme(base.scheme()?.clone())
        .authority(base.authority()?.clone())
        .path_and_query(path)
        .build()
        .ok()
}

/// Parses `bytes <first>-<last>/<total or *>`.
pub fn parse_content_range(value: &str) -> Option<(u64, u64, Option<u64>)> {
    let rest = value.trim().strip_prefix("bytes ")?;
    let (range, total) = rest.split_once('/')?;
    let (first, last) = range.split_once('-')?;
    let first: u64 = first.trim().parse().ok()?;
    let last: u64 = last.trim().parse().ok()?;
    let total = match total.trim() {
        "*" => None,
        t => Some(t.parse().ok()?),
    };
    (first <= last && total.is_none_or(|t| last < t)).then_some((first, last, total))
}

/// The head of a response; its body streams from [`OriginResponse::body`].
#[derive(Debug)]
pub struct OriginResponse {
    /// The status.
    pub status: StatusCode,
    /// The headers.
    pub headers: HeaderMap,
    /// The body.
    pub body: ResponseBody,
    what: &'static str,
}

impl OriginResponse {
    /// The declared `Content-Length`, if any.
    pub fn content_length(&self) -> Option<u64> {
        self.headers
            .get(CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok())
    }

    /// A header's text, if present and readable.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }

    /// Fails with this response's status, reading an XML error body's `<Code>` if a short one
    /// arrives within [`ERROR_BODY_WAIT`]: a guest's next attempt waits for it.
    pub async fn fail<T>(mut self, status: u16) -> Result<T> {
        self.body.limit = MAX_ERROR_BODY;
        let until = Instant::now() + ERROR_BODY_WAIT;
        self.body.deadline = Some(self.body.deadline.map_or(until, |by| by.min(until)));
        let code = match self.body.collect().await {
            Ok(bytes) => std::str::from_utf8(&bytes)
                .ok()
                .and_then(|text| xml::text(text, "Code").map(|c| c.into_owned())),
            Err(_) => None,
        };
        if Refusal::of(status, code.as_deref()) == Some(Refusal::Clock) {
            name_the_clocks(self.header(http::header::DATE.as_str()));
        }
        StatusSnafu {
            what: self.what,
            status,
            code,
            request: request_id(&self.headers),
        }
        .fail()
    }
}

/// The name that the store gave the request, which its operators find it by.
pub(crate) fn request_id(headers: &HeaderMap) -> Option<String> {
    let named = ["x-amz-request-id", "x-request-id"];
    let id = named.iter().find_map(|name| headers.get(*name))?;
    let id = id.to_str().ok()?.trim();
    (!id.is_empty()).then(|| id.chars().take(64).collect())
}

/// A response body, read frame by frame under the request's timeout and stall bound.
pub struct ResponseBody {
    incoming: Option<Incoming>,
    client: Arc<ClientInner>,
    timeout: Duration,
    deadline: Option<Instant>,
    stall: Option<Duration>,
    received: u64,
    limit: u64,
    what: &'static str,
}

impl fmt::Debug for ResponseBody {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResponseBody")
            .field("received", &self.received)
            .field("done", &self.incoming.is_none())
            .finish_non_exhaustive()
    }
}

impl ResponseBody {
    /// Refuses the body once it is longer than `most` bytes.
    pub(crate) fn limit_to(&mut self, most: u64) {
        self.limit = self.limit.min(most);
    }

    /// The bytes received so far.
    pub fn received(&self) -> u64 {
        self.received
    }

    /// The next data frame, or `None` at the body's end.
    pub async fn next_frame(&mut self) -> Result<Option<Bytes>> {
        loop {
            let Some(incoming) = self.incoming.as_mut() else {
                return Ok(None);
            };
            let silent_since = Instant::now();
            let frame_wait = bounded(self.timeout, self.deadline);
            let mut waited = Duration::ZERO;
            let frame = loop {
                // Wait for the stall bound first, then for the rest of the frame timeout.
                let step = match self.stall {
                    Some(stall) if waited < stall => stall.min(frame_wait).saturating_sub(waited),
                    _ => frame_wait.saturating_sub(waited),
                };
                match tokio::time::timeout(step, incoming.frame()).await {
                    Ok(frame) => break frame,
                    Err(_) => {
                        waited = silent_since.elapsed();
                        if waited >= frame_wait {
                            self.incoming = None;
                            return TimeoutSnafu {
                                what: "a body frame",
                                after: frame_wait,
                            }
                            .fail();
                        }
                        if let Some(stall) = self.stall
                            && waited >= stall
                        {
                            if !self.client.stall_tokens.spend() {
                                crate::metrics::METRICS.stalls_waited_total.inc();
                                continue;
                            }
                            // Dropping the body closes the connection: the origin stops sending.
                            self.incoming = None;
                            crate::metrics::METRICS.stalled_bodies_total.inc();
                            return StalledSnafu { after: waited }.fail();
                        }
                    }
                }
            };
            match frame {
                None => {
                    self.incoming = None;
                    self.client.stall_tokens.earn();
                    return Ok(None);
                }
                Some(Err(error)) => {
                    self.incoming = None;
                    return Err(error).context(BodySnafu);
                }
                Some(Ok(frame)) => {
                    let Ok(data) = frame.into_data() else {
                        // Trailers carry no bytes.
                        continue;
                    };
                    if data.is_empty() {
                        continue;
                    }
                    self.received += data.len() as u64;
                    if self.received > self.limit {
                        self.incoming = None;
                        return refused(
                            self.what,
                            format!("a body longer than {} bytes", self.limit),
                        );
                    }
                    return Ok(Some(data));
                }
            }
        }
    }

    /// The whole body.
    pub async fn collect(&mut self) -> Result<Bytes> {
        let mut out = BytesMut::new();
        while let Some(frame) = self.next_frame().await? {
            out.extend_from_slice(&frame);
        }
        Ok(out.freeze())
    }
}

/// The body of a ranged read: exactly the bytes asked, or an error.
#[derive(Debug)]
pub struct RangeBody {
    body: ResponseBody,
    expected: u64,
    total: Option<u64>,
    headers: HeaderMap,
}

impl RangeBody {
    /// The bytes asked.
    pub fn expected(&self) -> u64 {
        self.expected
    }

    /// The size of the object that the answer names, where it names one.
    pub fn total(&self) -> Option<u64> {
        self.total
    }

    /// The headers of the answer.
    pub fn headers(&self) -> &HeaderMap {
        &self.headers
    }

    /// The bytes received so far.
    pub fn received(&self) -> u64 {
        self.body.received
    }

    /// The next frame, or `None` once every asked byte arrived and the body ended cleanly.
    pub async fn next_frame(&mut self) -> Result<Option<Bytes>> {
        let what = self.body.what;
        match self.body.next_frame().await? {
            Some(frame) => {
                if self.body.received > self.expected {
                    self.body.incoming = None;
                    return refused(
                        what,
                        format!("a body longer than the {} bytes asked", self.expected),
                    );
                }
                Ok(Some(frame))
            }
            None if self.body.received == self.expected => Ok(None),
            None => refused(
                what,
                format!(
                    "a body of {} bytes for the {} asked",
                    self.body.received, self.expected
                ),
            ),
        }
    }

    /// The whole range.
    pub async fn collect(&mut self) -> Result<Bytes> {
        let mut out = BytesMut::with_capacity(usize::try_from(self.expected).unwrap_or(0));
        while let Some(frame) = self.next_frame().await? {
            out.extend_from_slice(&frame);
        }
        Ok(out.freeze())
    }
}

/// Whether `error` came from this client giving a stalled body up.
pub fn is_stall(error: &OriginError) -> bool {
    matches!(error, OriginError::Stalled { .. })
}

#[cfg(test)]
#[path = "client.test.rs"]
mod tests;
