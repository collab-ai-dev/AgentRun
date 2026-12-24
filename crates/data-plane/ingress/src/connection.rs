//! One client connection: what moves on its socket, what is open on it, and the three bounds that
//! follow from that.
//!
//! | The connection | Bound |
//! |---|---|
//! | has begun a request's head and not ended it | [`ConnectionBounds::head`] since its first byte |
//! | has nothing open | [`ConnectionBounds::idle`] since the last byte; a client that keeps its connections must close first |
//! | has an exchange open | [`ConnectionBounds::silence`] since the last byte either way: the client stopped reading, or the owner sends nothing |
//!
//! The socket writes down what moved ([`ClientSocket`]), and the one timer of the connection's task
//! looks at that when it fires. After an upgrade the socket belongs to the tunnel, which bounds
//! its own silence.

use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::task::{Context, Poll, ready};
use std::time::Duration;

use agentrun_relay::Heard;
use hyper::body::{Body, Frame, SizeHint};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::crowd::{Crowd, Place, Slot};
use crate::drain::DrainGuard;

/// The bounds of a client connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConnectionBounds {
    /// From the first byte of a request's head to its last.
    pub head: Duration,
    /// Between two requests.
    pub idle: Duration,
    /// Without a byte either way while a request, its answer or a tunnel is open; none waits for
    /// ever.
    pub silence: Option<Duration>,
}

/// Why a connection's time is up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Due {
    /// A request's head takes too long.
    Head,
    /// Nothing is open.
    Idle,
    /// Something is, and nothing moves.
    Silence,
}

/// What others may ask of a connection: whether it has something open, and that it ends.
#[derive(Debug)]
pub(crate) struct Presence {
    /// Ends this connection at once. Only this connection's task and tunnel wait on it.
    stop: CancellationToken,
    /// The requests in hand and the bodies, either way, that have not ended.
    open: AtomicUsize,
    /// Whether the client has yet to take bytes of an answer. The HTTP library drops a body when it
    /// holds the last of it, which is before the client has it.
    unsent: AtomicBool,
}

impl Presence {
    pub(crate) fn new(stop: CancellationToken) -> Self {
        Presence {
            stop,
            open: AtomicUsize::new(0),
            unsent: AtomicBool::new(false),
        }
    }

    pub(crate) fn stop(&self) -> &CancellationToken {
        &self.stop
    }

    /// Whether no request is in hand and no answer on its way; a part of a head is none.
    pub(crate) fn has_no_request(&self) -> bool {
        self.open.load(Ordering::Relaxed) == 0 && !self.unsent.load(Ordering::Relaxed)
    }

    pub(crate) fn opened(&self) {
        self.open.fetch_add(1, Ordering::Relaxed);
    }

    fn closed(&self) {
        self.open.fetch_sub(1, Ordering::Relaxed);
    }
}

/// A connection of a client. It lives as long as the socket does, in a tunnel too.
#[derive(Debug)]
pub struct ClientConnection {
    peer: SocketAddr,
    presence: Arc<Presence>,
    /// Whether no request of it had a ticket that passed, so that the crowd of its client's address
    /// still counts it.
    unproven: AtomicBool,
    place: Option<Place>,
    crowd: Arc<Crowd>,
    _slot: Slot,
    heard: Heard,
    /// When the present head began, in milliseconds since the connection opened and one more; 0
    /// outside of a head.
    head: AtomicU64,
    opened: Instant,
    _guard: DrainGuard,
}

impl ClientConnection {
    /// A connection from `peer` that `stop` ends, counted by the drain and in its `slot` while it
    /// lives, and in the crowd of its address until it is [proven](Self::prove). A peer that is no
    /// client itself is in no crowd.
    pub(crate) fn new(
        peer: SocketAddr,
        stop: CancellationToken,
        guard: DrainGuard,
        slot: Slot,
        crowd: Arc<Crowd>,
        is_client: bool,
    ) -> Arc<Self> {
        let presence = Arc::new(Presence::new(stop));
        let place = is_client
            .then(|| crowd.enter(peer.ip(), &presence))
            .flatten();
        Arc::new(ClientConnection {
            peer,
            presence,
            unproven: AtomicBool::new(place.is_some()),
            place,
            crowd,
            _slot: slot,
            heard: Heard::default(),
            head: AtomicU64::new(0),
            opened: Instant::now(),
            _guard: guard,
        })
    }

    /// The other end of the socket.
    pub fn peer(&self) -> SocketAddr {
        self.peer
    }

    /// What ends the connection at once.
    pub(crate) fn stop(&self) -> &CancellationToken {
        self.presence.stop()
    }

    /// A request of this connection had a ticket that passed.
    pub(crate) fn prove(&self) {
        if self.unproven.load(Ordering::Relaxed)
            && self.unproven.swap(false, Ordering::Relaxed)
            && let Some(place) = self.place
        {
            self.crowd.leave(place);
        }
    }

    /// A request's head is whole: something is open until the answer drops.
    pub(crate) fn open(self: &Arc<Self>) -> Open {
        self.presence.opened();
        self.head.store(0, Ordering::Relaxed);
        Open(Arc::clone(self))
    }

    /// Whether no request, no body and no part of a head is open.
    pub(crate) fn is_idle(&self) -> bool {
        self.presence.has_no_request() && self.head.load(Ordering::Relaxed) == 0
    }

    fn wrote(&self, written: Poll<io::Result<usize>>) -> Poll<io::Result<usize>> {
        self.presence
            .unsent
            .store(written.is_pending(), Ordering::Relaxed);
        if matches!(written, Poll::Ready(Ok(_))) {
            self.heard.mark();
        }
        written
    }

    fn read(&self) {
        self.heard.mark();
        if self.is_idle() {
            let since = self.opened.elapsed().as_millis();
            let since = u64::try_from(since).unwrap_or(u64::MAX - 1) + 1;
            self.head.store(since, Ordering::Relaxed);
        }
    }

    /// When the connection's time is up if nothing more happens, and why.
    pub(crate) fn due(&self, bounds: &ConnectionBounds) -> Option<(Instant, Due)> {
        if !self.presence.has_no_request() {
            return Some((self.heard.last() + bounds.silence?, Due::Silence));
        }
        Some(match self.head.load(Ordering::Relaxed) {
            0 => (self.heard.last() + bounds.idle, Due::Idle),
            since => (
                self.opened + Duration::from_millis(since - 1) + bounds.head,
                Due::Head,
            ),
        })
    }
}

impl Drop for ClientConnection {
    fn drop(&mut self) {
        self.prove();
    }
}

/// Something open on a connection, until it drops.
#[derive(Debug)]
pub(crate) struct Open(Arc<ClientConnection>);

impl Open {
    pub(crate) fn connection(&self) -> &ClientConnection {
        &self.0
    }
}

impl Clone for Open {
    fn clone(&self) -> Self {
        self.0.presence.opened();
        Open(Arc::clone(&self.0))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.0.presence.closed();
    }
}

/// A body that keeps its connection open until it ends.
#[derive(Debug)]
pub(crate) struct OpenBody<B> {
    body: B,
    _open: Open,
}

impl<B> OpenBody<B> {
    pub(crate) fn new(body: B, open: Open) -> Self {
        OpenBody { body, _open: open }
    }
}

impl<B: Body + Unpin> Body for OpenBody<B> {
    type Data = B::Data;
    type Error = B::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<B::Data>, B::Error>>> {
        Pin::new(&mut self.body).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

/// A client's socket, which tells its connection what moves.
#[derive(Debug)]
pub(crate) struct ClientSocket<S> {
    io: S,
    connection: Arc<ClientConnection>,
}

impl<S> ClientSocket<S> {
    pub(crate) fn new(io: S, connection: Arc<ClientConnection>) -> Self {
        ClientSocket { io, connection }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for ClientSocket<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        ready!(Pin::new(&mut self.io).poll_read(cx, buf))?;
        if buf.filled().len() > before {
            self.connection.read();
        }
        Poll::Ready(Ok(()))
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for ClientSocket<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let written = Pin::new(&mut self.io).poll_write(cx, buf);
        self.connection.wrote(written)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bufs: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let written = Pin::new(&mut self.io).poll_write_vectored(cx, bufs);
        self.connection.wrote(written)
    }

    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }
}

#[cfg(test)]
#[path = "connection.test.rs"]
mod tests;
