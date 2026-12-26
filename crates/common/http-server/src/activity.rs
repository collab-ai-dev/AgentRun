//! What moves on a connection, and when its time is up.

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::task::{Context, Poll, ready};
use std::time::Duration;

use axum::body::{Body, Bytes, HttpBody};
use hyper::body::{Frame, SizeHint};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::Instant;

use crate::metrics::Cut;
use crate::server::ServeBounds;

/// What moved on a connection. Times are milliseconds since it opened, and one more; 0 is never.
#[derive(Debug)]
pub(crate) struct Activity {
    opened: Instant,
    /// The requests whose answers have not ended.
    open: AtomicUsize,
    /// The last byte, either way.
    moved: AtomicU64,
    /// Since when a head is under way.
    head: AtomicU64,
    /// Whether the client has yet to take bytes of an answer. The HTTP library drops a body when it
    /// holds the last of it, which is before the client has it.
    unsent: AtomicBool,
}

impl Activity {
    pub(crate) fn new() -> Arc<Self> {
        Arc::new(Activity {
            opened: Instant::now(),
            open: AtomicUsize::new(0),
            moved: AtomicU64::new(1),
            head: AtomicU64::new(0),
            unsent: AtomicBool::new(false),
        })
    }

    fn now(&self) -> u64 {
        u64::try_from(self.opened.elapsed().as_millis()).unwrap_or(u64::MAX - 1) + 1
    }

    fn at(&self, since: u64) -> Instant {
        self.opened + Duration::from_millis(since.saturating_sub(1))
    }

    fn read(&self) {
        let now = self.now();
        self.moved.store(now, Ordering::Relaxed);
        if self.is_idle() {
            self.head.store(now, Ordering::Relaxed);
        }
    }

    fn wrote(&self, written: Poll<io::Result<usize>>) -> Poll<io::Result<usize>> {
        self.unsent.store(written.is_pending(), Ordering::Relaxed);
        if matches!(written, Poll::Ready(Ok(_))) {
            self.moved.store(self.now(), Ordering::Relaxed);
        }
        written
    }

    fn is_answering(&self) -> bool {
        self.open.load(Ordering::Relaxed) > 0 || self.unsent.load(Ordering::Relaxed)
    }

    /// Whether no request, no answer and no part of a head is open.
    pub(crate) fn is_idle(&self) -> bool {
        !self.is_answering() && self.head.load(Ordering::Relaxed) == 0
    }

    /// A request's head is whole: it is open until the answer drops.
    pub(crate) fn open(self: &Arc<Self>) -> Open {
        self.open.fetch_add(1, Ordering::Relaxed);
        self.head.store(0, Ordering::Relaxed);
        Open(Arc::clone(self))
    }

    /// When the connection's time is up if nothing more happens, and why.
    pub(crate) fn due(&self, bounds: &ServeBounds) -> (Instant, Cut) {
        let moved = self.at(self.moved.load(Ordering::Relaxed));
        if self.is_answering() {
            return (moved + bounds.stuck, Cut::Stuck);
        }
        match self.head.load(Ordering::Relaxed) {
            0 => (moved + bounds.idle, Cut::Idle),
            since => (self.at(since) + bounds.head, Cut::Head),
        }
    }
}

/// A request that is open on its connection, until it drops.
#[derive(Debug)]
pub(crate) struct Open(Arc<Activity>);

impl Open {
    /// `body`, which keeps the request open until it ends.
    pub(crate) fn hold(self, body: Body) -> Body {
        Body::new(OpenBody { body, _open: self })
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::Relaxed);
    }
}

struct OpenBody {
    body: Body,
    _open: Open,
}

impl HttpBody for OpenBody {
    type Data = Bytes;
    type Error = axum::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, axum::Error>>> {
        Pin::new(&mut self.body).poll_frame(cx)
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

/// A socket that tells its connection what moves.
#[derive(Debug)]
pub(crate) struct Socket<S> {
    io: S,
    activity: Arc<Activity>,
}

impl<S> Socket<S> {
    pub(crate) fn new(io: S, activity: Arc<Activity>) -> Self {
        Socket { io, activity }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Socket<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buffer.filled().len();
        ready!(Pin::new(&mut self.io).poll_read(cx, buffer))?;
        if buffer.filled().len() > before {
            self.activity.read();
        }
        Poll::Ready(Ok(()))
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Socket<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        let written = Pin::new(&mut self.io).poll_write(cx, bytes);
        self.activity.wrote(written)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        parts: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        let written = Pin::new(&mut self.io).poll_write_vectored(cx, parts);
        self.activity.wrote(written)
    }

    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}
