//! Listeners that serve mutual TLS, cleartext, or both.

use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::str::FromStr;
use std::task::{Context, Poll};
use std::time::Duration;

use snafu::{ResultExt, ensure};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_rustls::server::TlsStream;

use crate::accept::accept_loop;
use crate::error::{BindSnafu, Error, InvalidModeSnafu, NoIdentitySnafu, NotLoopbackSnafu};
use crate::identity::{HopIdentity, PeerCertificates};
use crate::role::{HopPeer, Transport};

/// The transport a listener serves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ListenerMode {
    /// Cleartext on a loopback address; refused at start for any other address.
    #[default]
    LoopbackCleartext,
    /// Cleartext that something in front encrypts.
    TrustedProxy,
    /// Mutual TLS or cleartext, told apart by the first byte; needs the process's identity.
    Permissive,
    /// Mutual TLS only; needs the process's identity.
    Tls,
}

impl ListenerMode {
    /// The mode's name, as a configuration spells it.
    pub const fn as_str(self) -> &'static str {
        match self {
            ListenerMode::LoopbackCleartext => "loopback-cleartext",
            ListenerMode::TrustedProxy => "trusted-proxy",
            ListenerMode::Permissive => "permissive",
            ListenerMode::Tls => "tls",
        }
    }

    /// Whether the mode serves TLS.
    pub const fn serves_tls(self) -> bool {
        matches!(self, ListenerMode::Permissive | ListenerMode::Tls)
    }

    /// The start-time check: a loopback-cleartext listener on a loopback address, a TLS one with
    /// an identity.
    pub fn check(self, listen: SocketAddr, identity: Option<&HopIdentity>) -> Result<(), Error> {
        match self {
            ListenerMode::LoopbackCleartext => ensure!(
                listen.ip().is_loopback(),
                NotLoopbackSnafu {
                    mode: self.as_str(),
                    listen,
                }
            ),
            ListenerMode::TrustedProxy => {}
            ListenerMode::Permissive | ListenerMode::Tls => ensure!(
                identity.is_some(),
                NoIdentitySnafu {
                    mode: self.as_str(),
                }
            ),
        }
        Ok(())
    }
}

impl fmt::Display for ListenerMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ListenerMode {
    type Err = Error;

    fn from_str(text: &str) -> Result<Self, Error> {
        match text {
            "loopback-cleartext" => Ok(ListenerMode::LoopbackCleartext),
            "trusted-proxy" => Ok(ListenerMode::TrustedProxy),
            "permissive" => Ok(ListenerMode::Permissive),
            "tls" => Ok(ListenerMode::Tls),
            _ => InvalidModeSnafu { value: text }.fail(),
        }
    }
}

/// A listener's transport and its bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListenerSettings {
    /// The transport.
    pub mode: ListenerMode,
    /// Whether peers must present certificates.
    pub peer_certificates: PeerCertificates,
    /// Connections whose handshake has not begun; the listener accepts no more while they wait.
    pub waiting: usize,
    /// Connections of one address whose handshake has not ended; 0 for no bound, where the peers are
    /// proxies that each stand for many.
    pub waiting_per_address: usize,
    /// The longest a peer's first message, or a permissive listener's first byte, may take.
    pub hello_timeout: Duration,
    /// Handshakes running at once.
    pub handshakes: usize,
    /// The longest a handshake may take after the first message, and before it the wait for a place.
    pub handshake_timeout: Duration,
    /// Handshaken connections waiting to be taken.
    pub queue: usize,
    /// The pause after an accept error.
    pub accept_backoff: Duration,
}

impl ListenerSettings {
    /// The settings of `mode` with the standard bounds.
    pub const fn new(mode: ListenerMode, peer_certificates: PeerCertificates) -> Self {
        Self {
            mode,
            peer_certificates,
            waiting: 4_096,
            waiting_per_address: 64,
            hello_timeout: Duration::from_secs(5),
            handshakes: 256,
            handshake_timeout: Duration::from_secs(3),
            queue: 1_024,
            accept_backoff: Duration::from_millis(50),
        }
    }
}

impl Default for ListenerSettings {
    fn default() -> Self {
        Self::new(ListenerMode::default(), PeerCertificates::Required)
    }
}

/// A connection a listener accepted, handshaken where it is TLS.
pub struct HopConnection {
    /// The stream.
    pub stream: HopStream,
    /// What the transport knows of the peer.
    pub peer: HopPeer,
}

impl fmt::Debug for HopConnection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HopConnection")
            .field("peer", &self.peer)
            .finish_non_exhaustive()
    }
}

/// An accepted stream: cleartext or TLS.
pub enum HopStream {
    /// A cleartext stream.
    Cleartext(TcpStream),
    /// A TLS stream.
    Tls(Box<TlsStream<TcpStream>>),
}

impl fmt::Debug for HopStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HopStream::Cleartext(_) => f.write_str("HopStream::Cleartext"),
            HopStream::Tls(_) => f.write_str("HopStream::Tls"),
        }
    }
}

impl AsyncRead for HopStream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            HopStream::Cleartext(stream) => Pin::new(stream).poll_read(cx, buf),
            HopStream::Tls(stream) => Pin::new(stream.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for HopStream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            HopStream::Cleartext(stream) => Pin::new(stream).poll_write(cx, buf),
            HopStream::Tls(stream) => Pin::new(stream.as_mut()).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            HopStream::Cleartext(stream) => Pin::new(stream).poll_flush(cx),
            HopStream::Tls(stream) => Pin::new(stream.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        match self.get_mut() {
            HopStream::Cleartext(stream) => Pin::new(stream).poll_shutdown(cx),
            HopStream::Tls(stream) => Pin::new(stream.as_mut()).poll_shutdown(cx),
        }
    }

    fn poll_write_vectored(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            HopStream::Cleartext(stream) => Pin::new(stream).poll_write_vectored(cx, bufs),
            HopStream::Tls(stream) => Pin::new(stream.as_mut()).poll_write_vectored(cx, bufs),
        }
    }

    fn is_write_vectored(&self) -> bool {
        match self {
            HopStream::Cleartext(stream) => stream.is_write_vectored(),
            HopStream::Tls(stream) => stream.is_write_vectored(),
        }
    }
}

/// A listener of one transport. Each TLS handshake (and the wait for the peer's first message)
/// runs in a task of its own, bounded in number and in time; handshaken connections wait in a
/// bounded queue for [`HopListener::accept`]. Every accepted connection sets `TCP_NODELAY`; a
/// failure to set it is logged and the connection kept.
///
/// Dropping the listener stops accepting.
pub struct HopListener {
    connections: mpsc::Receiver<HopConnection>,
    local: SocketAddr,
    mode: ListenerMode,
    accept_loop: JoinHandle<()>,
}

impl HopListener {
    /// Checks `settings` against `listen` and `identity`, binds `listen` and starts accepting on
    /// the current runtime.
    pub async fn bind(
        listen: SocketAddr,
        settings: ListenerSettings,
        identity: Option<HopIdentity>,
    ) -> Result<Self, Error> {
        settings.mode.check(listen, identity.as_ref())?;
        let listener = TcpListener::bind(listen)
            .await
            .context(BindSnafu { listen })?;
        Self::serve(listener, settings, identity)
    }

    /// Takes a listener already bound, one a predecessor kept in the service manager's
    /// descriptor store for instance, checks `settings` against its address and `identity`, and
    /// starts accepting on the current runtime. The listener is made nonblocking; nothing is
    /// bound, so a dial waiting in its backlog is served.
    pub fn from_std(
        listener: std::net::TcpListener,
        settings: ListenerSettings,
        identity: Option<HopIdentity>,
    ) -> Result<Self, Error> {
        let unknown = SocketAddr::from(([0, 0, 0, 0], 0));
        let listen = listener
            .local_addr()
            .context(BindSnafu { listen: unknown })?;
        settings.mode.check(listen, identity.as_ref())?;
        listener
            .set_nonblocking(true)
            .context(BindSnafu { listen })?;
        let listener = TcpListener::from_std(listener).context(BindSnafu { listen })?;
        Self::serve(listener, settings, identity)
    }

    fn serve(
        listener: TcpListener,
        settings: ListenerSettings,
        identity: Option<HopIdentity>,
    ) -> Result<Self, Error> {
        let unknown = SocketAddr::from(([0, 0, 0, 0], 0));
        let local = listener
            .local_addr()
            .context(BindSnafu { listen: unknown })?;
        let handshake = match (settings.mode.serves_tls(), identity) {
            (true, Some(identity)) => Some(identity),
            (true, None) => {
                return NoIdentitySnafu {
                    mode: settings.mode.as_str(),
                }
                .fail();
            }
            (false, _) => None,
        };
        let (sender, connections) = mpsc::channel(settings.queue.max(1));
        let accept_loop = tokio::spawn(accept_loop(listener, settings, handshake, sender));
        Ok(Self {
            connections,
            local,
            mode: settings.mode,
            accept_loop,
        })
    }

    /// The address bound.
    pub fn local_addr(&self) -> SocketAddr {
        self.local
    }

    /// The transport served.
    pub fn mode(&self) -> ListenerMode {
        self.mode
    }

    /// Accepts no more. [`accept`](Self::accept) still answers the connections in hand, each
    /// once its handshake ended, and then `None`.
    pub fn close(&mut self) {
        self.accept_loop.abort();
    }

    /// The next accepted connection; `None` once the listener stopped.
    pub async fn accept(&mut self) -> Option<HopConnection> {
        self.connections.recv().await
    }
}

impl Drop for HopListener {
    fn drop(&mut self) {
        self.accept_loop.abort();
    }
}

impl fmt::Debug for HopListener {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HopListener")
            .field("local", &self.local)
            .field("mode", &self.mode)
            .finish_non_exhaustive()
    }
}

/// Serving a router over a hop listener: each request's `ConnectInfo<HopPeer>` says what the
/// transport knows of its caller.
impl axum::serve::Listener for HopListener {
    type Io = HopStream;
    type Addr = HopPeer;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        match self.connections.recv().await {
            Some(connection) => (connection.stream, connection.peer),
            // The accept loop ended: nothing more arrives.
            None => std::future::pending().await,
        }
    }

    /// The listener's own address, as a peer of its transport with no certificate.
    fn local_addr(&self) -> io::Result<Self::Addr> {
        let transport = if self.mode == ListenerMode::Tls {
            Transport::Tls
        } else {
            Transport::Cleartext
        };
        Ok(HopPeer {
            address: self.local,
            transport,
            certificate: None,
            alpn: None,
        })
    }
}

/// A router served with `into_make_service_with_connect_info::<HopPeer>()` sees each request's
/// peer.
impl axum::extract::connect_info::Connected<axum::serve::IncomingStream<'_, HopListener>>
    for HopPeer
{
    fn connect_info(stream: axum::serve::IncomingStream<'_, HopListener>) -> Self {
        stream.remote_addr().clone()
    }
}

#[cfg(test)]
#[path = "listener.test.rs"]
mod tests;
