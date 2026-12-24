//! Pooled HTTP/2 and gRPC connectors over mutual TLS: no request waits for a handshake.

use std::error::Error as StdError;
use std::fmt;
use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use http::uri::{Authority, Scheme};
use http::{Request, Response, Uri};
use hyper::body::{Body, Incoming};
use hyper_util::client::legacy::connect::{Connected, Connection};
use hyper_util::client::legacy::{Client, ResponseFuture};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use rustls::pki_types::ServerName;
use snafu::{OptionExt, ResultExt, ensure};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tower::Service;

use crate::age::{Ages, Timer};
use crate::error::{
    ConnectSnafu, Error, HandshakeSnafu, InvalidOriginSnafu, NotHttpsSnafu, PeerNameSnafu,
    ServerNameSnafu, TimedOutSnafu,
};
use crate::identity::{CLIENT_ALPN, HopIdentity};
use crate::peer::{PeerGuard, admitted, carries_name};
use crate::shared::{CONNECTION_WINDOW, HOP_HEAD_BYTES, SEND_BUFFER, STREAM_WINDOW};

/// A boxed error, as the gRPC service contract takes.
pub type BoxError = Box<dyn StdError + Send + Sync>;

/// The bounds of a pooled connector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectorSettings {
    /// The longest a TCP connect waits.
    pub connect_timeout: Duration,
    /// The longest a dial takes in all: the TCP connect and the TLS handshake together. A process
    /// that hangs still completes the first from its listen backlog, so only this finds it.
    pub dial_timeout: Duration,
    /// Idle connections kept to one peer.
    pub idle_per_peer: usize,
    /// A connection unused this long is closed.
    pub idle_timeout: Duration,
    /// A connection this old, give or take a tenth, is given to no new request; what it carries
    /// goes on. A certificate and an authority that are no longer in use end with it.
    pub max_age: Duration,
    /// Every connection, idle ones too, is pinged this often.
    pub ping_interval: Duration,
    /// A ping unanswered this long closes its connection.
    pub ping_timeout: Duration,
    /// Whether the requests of many sandboxes share a connection, so that no stream may stop
    /// another: the windows and buffers are then those both ends of such a hop take
    /// ([`STREAM_WINDOW`], [`CONNECTION_WINDOW`], [`SEND_BUFFER`]), else the HTTP library's.
    pub shared: bool,
}

impl Default for ConnectorSettings {
    fn default() -> Self {
        Self {
            connect_timeout: Duration::from_secs(1),
            dial_timeout: Duration::from_secs(10),
            idle_per_peer: 32,
            idle_timeout: Duration::from_secs(600),
            max_age: Duration::from_secs(3_600),
            ping_interval: Duration::from_secs(20),
            ping_timeout: Duration::from_secs(10),
            shared: false,
        }
    }
}

/// The dialer under a pooled connector: TCP with `TCP_NODELAY`, then mutual TLS 1.3 with the
/// process's identity, asking for HTTP/2. The URI's host is the server name its certificate must
/// carry.
#[derive(Clone)]
pub struct HopConnector {
    identity: HopIdentity,
    settings: ConnectorSettings,
    guard: Option<Arc<dyn PeerGuard>>,
    ages: Option<Arc<Ages>>,
}

impl HopConnector {
    /// A dialer with `identity`.
    pub fn new(identity: HopIdentity, settings: ConnectorSettings) -> Self {
        Self {
            identity,
            settings,
            guard: None,
            ages: None,
        }
    }

    /// The dialer asking of each peer what `guard` says.
    pub fn guarded(mut self, guard: Option<Arc<dyn PeerGuard>>) -> Self {
        self.guard = guard;
        self
    }

    /// Dials `uri` (an `https` URI): one connection, handshaken.
    pub async fn dial(&self, uri: &Uri) -> Result<HopClientStream, Error> {
        ensure!(
            uri.scheme() == Some(&Scheme::HTTPS),
            NotHttpsSnafu {
                uri: uri.to_string()
            }
        );
        let host = uri
            .host()
            .context(NotHttpsSnafu {
                uri: uri.to_string(),
            })?
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_owned();
        let port = uri.port_u16().unwrap_or(443);
        let server_name = ServerName::try_from(host.clone())
            .ok()
            .context(ServerNameSnafu { host: host.clone() })?;
        let settings = self.settings;
        let started = tokio::time::Instant::now();
        let connect_timeout = settings.connect_timeout.min(settings.dial_timeout);
        let demand = self.guard.as_ref().and_then(|guard| guard.demand(uri));
        let connect = async {
            let connected = match &demand {
                None => TcpStream::connect((host.as_str(), port)).await,
                // The address that was asked about is the address that is dialled.
                Some(demand) => {
                    let addresses = admitted(&host, port, &demand.addresses).await?;
                    TcpStream::connect(addresses.as_slice()).await
                }
            };
            connected.context(ConnectSnafu {
                host: host.clone(),
                port,
            })
        };
        let tcp = tokio::time::timeout(connect_timeout, connect)
            .await
            .ok()
            .context(TimedOutSnafu {
                step: "connect",
                host: host.clone(),
                port,
                waited: connect_timeout,
            })??;
        if let Err(error) = tcp.set_nodelay(true) {
            tracing::warn!(host = %host, port, error = %error, "cannot set TCP_NODELAY; keeping the connection");
        }
        let connector = TlsConnector::from(self.identity.client_config());
        let tls = tokio::time::timeout_at(
            started + settings.dial_timeout,
            connector.connect(server_name, tcp),
        )
        .await
        .ok()
        .context(TimedOutSnafu {
            step: "TLS handshake",
            host: host.clone(),
            port,
            waited: settings.dial_timeout,
        })?
        .context(HandshakeSnafu {
            host: host.clone(),
            port,
        })?;
        if let Some(name) = demand.and_then(|demand| demand.name) {
            let shown = tls.get_ref().1.peer_certificates();
            let leaf = shown.and_then(<[_]>::first);
            ensure!(
                leaf.is_some_and(|leaf| carries_name(leaf, &name)),
                PeerNameSnafu { host, port, name }
            );
        }
        let timer = match (&self.ages, uri.authority()) {
            (Some(ages), Some(peer)) => Some(ages.time(peer.clone())),
            _ => None,
        };
        Ok(HopClientStream {
            inner: tls,
            _timer: timer,
        })
    }
}

impl fmt::Debug for HopConnector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HopConnector")
            .field("identity", &self.identity)
            .field("settings", &self.settings)
            .finish()
    }
}

impl Service<Uri> for HopConnector {
    type Response = TokioIo<HopClientStream>;
    type Error = Error;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, Error>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), Error>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, uri: Uri) -> Self::Future {
        let connector = self.clone();
        Box::pin(async move { connector.dial(&uri).await.map(TokioIo::new) })
    }
}

/// A dialed TLS stream.
pub struct HopClientStream {
    inner: TlsStream<TcpStream>,
    /// A pooled connection's; it stops when the connection ends.
    _timer: Option<Timer>,
}

impl HopClientStream {
    /// Whether ALPN chose HTTP/2.
    pub fn speaks_h2(&self) -> bool {
        self.inner.get_ref().1.alpn_protocol() == Some(CLIENT_ALPN)
    }
}

impl fmt::Debug for HopClientStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HopClientStream")
            .field("h2", &self.speaks_h2())
            .finish_non_exhaustive()
    }
}

impl Connection for HopClientStream {
    fn connected(&self) -> Connected {
        let connected = Connected::new();
        if self.speaks_h2() {
            connected.negotiated_h2()
        } else {
            connected
        }
    }
}

impl AsyncRead for HopClientStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_read(cx, buf)
    }
}

impl AsyncWrite for HopClientStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write(cx, buf)
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write_vectored(cx, bufs)
    }

    fn is_write_vectored(&self) -> bool {
        self.inner.is_write_vectored()
    }
}

/// A pooled HTTP/2 client of internal hops over mutual TLS: it keeps up to 32 idle connections
/// to a peer, pings every connection (idle ones too) every 20 s with a 10 s timeout, closes one
/// unused for 600 s, gives one older than an hour to no new request, and resumes sessions from
/// tickets. Requests to one peer share its connections, so no request waits for a handshake once a
/// connection exists.
///
/// Clones share the pool. `B` is the request body.
pub struct PooledConnector<B> {
    client: Client<HopConnector, B>,
    ages: Arc<Ages>,
    settings: ConnectorSettings,
}

impl<B> PooledConnector<B>
where
    B: Body + Send + Unpin + 'static,
    B::Data: Send,
    B::Error: Into<BoxError>,
{
    /// A pool dialing with `identity`. It spawns its connections' tasks on the current runtime.
    pub fn new(identity: HopIdentity, settings: ConnectorSettings) -> Self {
        Self::guarded(identity, settings, None)
    }

    /// The same, asking of each peer what `guard` says before a request is sent to it.
    pub fn guarded(
        identity: HopIdentity,
        settings: ConnectorSettings,
        guard: Option<Arc<dyn PeerGuard>>,
    ) -> Self {
        let mut client = Client::builder(TokioExecutor::new());
        if settings.shared {
            // Never the adaptive window: it sets both sizes again, and to the same one.
            client
                .http2_initial_stream_window_size(STREAM_WINDOW)
                .http2_initial_connection_window_size(CONNECTION_WINDOW)
                .http2_max_header_list_size(HOP_HEAD_BYTES)
                .http2_max_send_buf_size(SEND_BUFFER);
        }
        let ages = Ages::new(settings.max_age);
        let mut connector = HopConnector::new(identity, settings).guarded(guard);
        connector.ages = Some(Arc::clone(&ages));
        let client = client
            .timer(TokioTimer::new())
            .pool_timer(TokioTimer::new())
            .http2_only(true)
            .pool_idle_timeout(settings.idle_timeout)
            .pool_max_idle_per_host(settings.idle_per_peer)
            .http2_keep_alive_interval(settings.ping_interval)
            .http2_keep_alive_timeout(settings.ping_timeout)
            .http2_keep_alive_while_idle(true)
            .build(connector);
        Self {
            client,
            ages,
            settings,
        }
    }

    /// Sends `request`, whose URI is `https://<peer>/<path>`.
    pub fn request(&self, mut request: Request<B>) -> ResponseFuture {
        self.ages.watch(&mut request);
        self.client.request(request)
    }

    /// A gRPC channel to the service at `origin` (`https://<peer>`), over this pool.
    pub fn grpc(&self, origin: &Uri) -> Result<GrpcChannel<B>, Error> {
        GrpcChannel::new(self.clone(), origin)
    }

    /// The pool's bounds.
    pub fn settings(&self) -> ConnectorSettings {
        self.settings
    }
}

impl<B> Clone for PooledConnector<B> {
    fn clone(&self) -> Self {
        Self {
            client: self.client.clone(),
            ages: Arc::clone(&self.ages),
            settings: self.settings,
        }
    }
}

impl<B> fmt::Debug for PooledConnector<B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PooledConnector")
            .field("settings", &self.settings)
            .finish_non_exhaustive()
    }
}

/// A gRPC channel over a pooled connector: a generated client's requests (`/<service>/<method>`)
/// go to its origin. It is the `GrpcService` a generated client takes.
pub struct GrpcChannel<B> {
    pool: PooledConnector<B>,
    scheme: Scheme,
    authority: Authority,
}

impl<B> GrpcChannel<B>
where
    B: Body + Send + Unpin + 'static,
    B::Data: Send,
    B::Error: Into<BoxError>,
{
    fn new(pool: PooledConnector<B>, origin: &Uri) -> Result<Self, Error> {
        let invalid = || InvalidOriginSnafu {
            uri: origin.to_string(),
        };
        ensure!(origin.scheme() == Some(&Scheme::HTTPS), invalid());
        ensure!(
            origin
                .path_and_query()
                .is_none_or(|path| path.as_str() == "/" || path.as_str().is_empty()),
            invalid()
        );
        let authority = origin.authority().cloned().with_context(invalid)?;
        Ok(Self {
            pool,
            scheme: Scheme::HTTPS,
            authority,
        })
    }

    /// The origin requests go to.
    pub fn origin(&self) -> String {
        format!("{}://{}", self.scheme, self.authority)
    }
}

impl<B> Clone for GrpcChannel<B> {
    fn clone(&self) -> Self {
        Self {
            pool: self.pool.clone(),
            scheme: self.scheme.clone(),
            authority: self.authority.clone(),
        }
    }
}

impl<B> fmt::Debug for GrpcChannel<B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GrpcChannel")
            .field("authority", &self.authority)
            .finish_non_exhaustive()
    }
}

impl<B> Service<Request<B>> for GrpcChannel<B>
where
    B: Body + Send + Unpin + 'static,
    B::Data: Send,
    B::Error: Into<BoxError>,
{
    type Response = Response<Incoming>;
    type Error = BoxError;
    type Future = Pin<Box<dyn Future<Output = Result<Self::Response, BoxError>> + Send>>;

    fn poll_ready(&mut self, _cx: &mut Context<'_>) -> Poll<Result<(), BoxError>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, request: Request<B>) -> Self::Future {
        let (mut parts, body) = request.into_parts();
        let mut uri = http::uri::Parts::default();
        uri.scheme = Some(self.scheme.clone());
        uri.authority = Some(self.authority.clone());
        uri.path_and_query = parts.uri.path_and_query().cloned();
        match Uri::from_parts(uri) {
            Ok(uri) => {
                parts.uri = uri;
                let answer = self.pool.request(Request::from_parts(parts, body));
                Box::pin(async move { answer.await.map_err(BoxError::from) })
            }
            Err(error) => Box::pin(async move { Err(BoxError::from(error)) }),
        }
    }
}

#[cfg(test)]
#[path = "connector.test.rs"]
mod tests;
