//! How the server reaches its peers (the control store and the nodes): one JSON/HTTP call at a
//! time behind a trait, so a process composes the network client and a test composes an in-process
//! router.
//!
//! [`HttpTransport`] speaks HTTP/1 to an `http://` peer (a loopback store, a trusted proxy) and
//! HTTP/2 over mutual TLS through the process's pooled connector to an `https://` one, so no call
//! waits for a handshake once a connection exists. [`RouterTransport`] calls an axum router in the
//! process. Every call has one deadline and reads at most its answer bound.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use agentrun_internal_api::path::InternalPath;
use agentrun_tls::{AddressRule, GuardedResolver, HopOrigin, PeerGuard};
use ahash::AHashMap;
use axum::Router;
use axum::body::{Body, Bytes};
use http::{HeaderMap, HeaderName, HeaderValue, Method, Request, StatusCode, header};
use http_body_util::{BodyExt, Full, Limited};
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::rt::TokioExecutor;
use std::sync::{PoisonError, RwLock};
use tower::Service;

/// A boxed future, so a transport is an object.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The largest answer a peer call reads, unless the call names another bound.
pub const ANSWER_MAX_BYTES: usize = 8 << 20;

/// One call to a peer.
#[derive(Clone, Debug)]
pub struct PeerRequest {
    /// The method.
    pub method: Method,
    path: InternalPath,
    /// The JSON body.
    pub body: Option<Vec<u8>>,
    /// Extra headers.
    pub headers: Vec<(HeaderName, HeaderValue)>,
    /// The bearer token presented.
    pub token: Option<Arc<str>>,
    /// The call's one deadline.
    pub deadline: Duration,
    /// The largest answer read.
    pub answer_max: usize,
}

impl PeerRequest {
    /// A call of `method` to `path` with the default bounds.
    pub fn new(method: Method, path: &InternalPath, deadline: Duration) -> Self {
        PeerRequest {
            method,
            path: path.clone(),
            body: None,
            headers: Vec::new(),
            token: None,
            deadline,
            answer_max: ANSWER_MAX_BYTES,
        }
    }

    /// The path and query the call goes to.
    pub fn path(&self) -> &InternalPath {
        &self.path
    }

    /// The call with a JSON body.
    pub fn json(mut self, body: Vec<u8>) -> Self {
        self.body = Some(body);
        self
    }

    /// The call presenting `token`.
    pub fn bearer(mut self, token: Arc<str>) -> Self {
        self.token = Some(token);
        self
    }

    /// The call with one more header.
    pub fn header(mut self, name: HeaderName, value: HeaderValue) -> Self {
        self.headers.push((name, value));
        self
    }

    /// The call reading answers of up to `bytes`.
    pub fn answer_max(mut self, bytes: usize) -> Self {
        self.answer_max = bytes;
        self
    }

    fn into_http(self, origin: &str) -> Result<Request<Bytes>, String> {
        // A peer reads the tenant of a call from its query: a path that could move it is not sent.
        if !self.path.is_whole() {
            return Err(format!("{} is not one path and one query", self.path));
        }
        let uri = self.path.at(origin);
        let mut builder = Request::builder().method(self.method).uri(uri.as_str());
        if let Some(token) = &self.token {
            let value = HeaderValue::from_str(&format!("Bearer {token}"))
                .map_err(|_| "the token is not a header value".to_owned())?;
            builder = builder.header(header::AUTHORIZATION, value);
        }
        if self.body.is_some() {
            builder = builder.header(header::CONTENT_TYPE, "application/json");
        }
        for (name, value) in self.headers {
            builder = builder.header(name, value);
        }
        let mut request = builder
            .body(Bytes::from(self.body.unwrap_or_default()))
            .map_err(|error| format!("the request does not build: {error}"))?;
        agentrun_telemetry::propagate_request_id(request.headers_mut());
        Ok(request)
    }
}

/// A peer's answer.
#[derive(Clone, Debug)]
pub struct PeerReply {
    /// The status.
    pub status: StatusCode,
    /// The headers.
    pub headers: HeaderMap,
    /// The body.
    pub body: Bytes,
}

/// Why a call has no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoAnswer {
    /// No connection stood for the call: the peer received nothing of it.
    NeverSent(String),
    /// The call may have reached the peer, which may have done what it asks.
    Lost(String),
}

impl NoAnswer {
    /// Whether the peer may have received the call.
    pub fn sent(&self) -> bool {
        matches!(self, NoAnswer::Lost(_))
    }

    /// Why the client's call failed: a connect that failed carried nothing.
    fn of(error: &hyper_util::client::legacy::Error) -> Self {
        let reason = format!("the call failed: {error}");
        if error.is_connect() {
            NoAnswer::NeverSent(reason)
        } else {
            NoAnswer::Lost(reason)
        }
    }
}

impl std::fmt::Display for NoAnswer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (NoAnswer::NeverSent(reason) | NoAnswer::Lost(reason)) = self;
        f.write_str(reason)
    }
}

/// Sends one call to the peer at `origin` (`http://host:port` or `https://host:port`).
pub trait PeerTransport: Send + Sync + std::fmt::Debug + 'static {
    /// Sends `request` and reads the whole answer, within its deadline.
    fn send<'a>(
        &'a self,
        origin: &'a str,
        request: PeerRequest,
    ) -> BoxFuture<'a, Result<PeerReply, NoAnswer>>;
}

async fn read_answer<B>(response: http::Response<B>, max: usize) -> Result<PeerReply, NoAnswer>
where
    B: axum::body::HttpBody<Data = Bytes>,
    B::Error: Into<Box<dyn std::error::Error + Send + Sync>>,
{
    let (parts, body) = response.into_parts();
    let body = Limited::new(body, max)
        .collect()
        .await
        .map_err(|error| NoAnswer::Lost(format!("the answer does not read: {error}")))?
        .to_bytes();
    Ok(PeerReply {
        status: parts.status,
        headers: parts.headers,
        body,
    })
}

/// How long a connection to a peer is kept unused. Pings keep it alive, a node has one from each
/// replica, and a quiet node's next kill or pause then finds it open.
pub const KEPT_UNUSED: Duration = Duration::from_secs(3_600);

/// The network transport.
#[derive(Clone)]
pub struct HttpTransport {
    cleartext: Client<HttpConnector, Full<Bytes>>,
    /// The peers that said themselves where they are, in cleartext.
    stated: Option<Stated>,
    tls: Option<agentrun_tls::PooledConnector<Full<Bytes>>>,
}

#[derive(Clone)]
struct Stated {
    guard: Arc<dyn PeerGuard>,
    rule: Arc<AddressRule>,
    client: Client<HttpConnector<GuardedResolver>, Full<Bytes>>,
}

impl std::fmt::Debug for HttpTransport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HttpTransport")
            .field("tls", &self.tls.is_some())
            .finish_non_exhaustive()
    }
}

fn cleartext<R>(
    mut connector: HttpConnector<R>,
    connect: Duration,
) -> Client<HttpConnector<R>, Full<Bytes>>
where
    HttpConnector<R>: hyper_util::client::legacy::connect::Connect + Clone,
{
    connector.set_nodelay(true);
    connector.set_connect_timeout(Some(connect));
    Client::builder(TokioExecutor::new())
        .pool_idle_timeout(KEPT_UNUSED)
        .build(connector)
}

impl HttpTransport {
    /// A transport that reaches `https://` peers through `tls` and `http://` peers in cleartext.
    /// It spawns its connections' tasks on the current runtime.
    pub fn new(tls: Option<agentrun_tls::PooledConnector<Full<Bytes>>>, connect: Duration) -> Self {
        HttpTransport {
            cleartext: cleartext(HttpConnector::new(), connect),
            stated: None,
            tls,
        }
    }

    /// The same, dialling in cleartext the peers of `guard` only where `rule` admits them. The
    /// guard of `tls` is its own.
    pub fn guarded(
        mut self,
        guard: Arc<dyn PeerGuard>,
        rule: Arc<AddressRule>,
        connect: Duration,
    ) -> Self {
        let resolver = GuardedResolver::new(Arc::clone(&rule));
        self.stated = Some(Stated {
            guard,
            rule,
            client: cleartext(HttpConnector::new_with_resolver(resolver), connect),
        });
        self
    }

    /// The peer of `uri` as one that said itself where it is, where it is one and this process
    /// may dial it.
    fn stated(&self, uri: &http::Uri) -> Result<Option<&Stated>, NoAnswer> {
        let asked = |stated: &&Stated| stated.guard.demand(uri).is_some();
        let Some(stated) = self.stated.as_ref().filter(asked) else {
            return Ok(None);
        };
        // The client asks its resolver nothing of a host that is an address.
        let authority = uri.authority().map(http::uri::Authority::as_str);
        let origin = HopOrigin::parse(&format!("http://{}", authority.unwrap_or_default()));
        origin
            .and_then(|origin| stated.rule.check(&origin))
            .map_err(|error| NoAnswer::NeverSent(error.to_string()))?;
        Ok(Some(stated))
    }

    async fn call(&self, origin: &str, request: PeerRequest) -> Result<PeerReply, NoAnswer> {
        let max = request.answer_max;
        let request = request
            .into_http(origin)
            .map_err(NoAnswer::NeverSent)?
            .map(Full::new);
        if origin.starts_with("https://") {
            let Some(tls) = &self.tls else {
                return Err(NoAnswer::NeverSent(format!(
                    "{origin} needs TLS and the replica has no identity"
                )));
            };
            let response = tls
                .request(request)
                .await
                .map_err(|error| NoAnswer::of(&error))?;
            read_answer(response, max).await
        } else {
            let sent = match self.stated(request.uri())? {
                Some(stated) => stated.client.request(request),
                None => self.cleartext.request(request),
            };
            read_answer(sent.await.map_err(|error| NoAnswer::of(&error))?, max).await
        }
    }
}

impl PeerTransport for HttpTransport {
    fn send<'a>(
        &'a self,
        origin: &'a str,
        request: PeerRequest,
    ) -> BoxFuture<'a, Result<PeerReply, NoAnswer>> {
        Box::pin(async move {
            let deadline = request.deadline;
            match tokio::time::timeout(deadline, self.call(origin, request)).await {
                Ok(answer) => answer,
                Err(_) => Err(NoAnswer::Lost(format!(
                    "no answer from {origin} within {} ms",
                    deadline.as_millis()
                ))),
            }
        })
    }
}

/// Calls axum routers in the process, by origin: an in-process peer, for composition and tests.
#[derive(Clone, Debug, Default)]
pub struct RouterTransport {
    routers: Arc<RwLock<AHashMap<String, Router>>>,
}

impl RouterTransport {
    /// A transport with no peer.
    pub fn new() -> Self {
        Self::default()
    }

    /// Serves `origin` with `router`, replacing what served it.
    pub fn serve(&self, origin: impl Into<String>, router: Router) {
        self.routers
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(origin.into(), router);
    }

    /// Stops serving `origin`: its calls get no answer.
    pub fn remove(&self, origin: &str) {
        self.routers
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(origin);
    }
}

impl PeerTransport for RouterTransport {
    fn send<'a>(
        &'a self,
        origin: &'a str,
        request: PeerRequest,
    ) -> BoxFuture<'a, Result<PeerReply, NoAnswer>> {
        Box::pin(async move {
            let Some(mut router) = self
                .routers
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .get(origin)
                .cloned()
            else {
                return Err(NoAnswer::NeverSent(format!("nothing serves {origin}")));
            };
            let max = request.answer_max;
            let deadline = request.deadline;
            let http = request
                .into_http("")
                .map_err(NoAnswer::NeverSent)?
                .map(Body::from);
            let call = async {
                let response = router
                    .call(http)
                    .await
                    .map_err(|error| NoAnswer::Lost(format!("the router failed: {error}")))?;
                read_answer(response, max).await
            };
            match tokio::time::timeout(deadline, call).await {
                Ok(answer) => answer,
                Err(_) => Err(NoAnswer::Lost(format!("no answer from {origin}"))),
            }
        })
    }
}
