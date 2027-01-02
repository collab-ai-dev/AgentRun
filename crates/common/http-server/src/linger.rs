//! The end of an HTTP/1.1 connection whose last request's body was not read to its end.
//!
//! A server may answer before it read a request's body: the sandbox is not here, the tenant is
//! over its rate. A socket that is closed with bytes unread, or that gets more of them after its
//! close, resets the connection, and the peer that still writes may lose the answer that was on
//! its way. It cannot tell that from a request that ran. So the server closes its own side first,
//! and takes and drops what still comes until the peer closes too.
//!
//! The answer says that the connection ends with it. The peer's whole body may lie in the sockets
//! between: to the peer the connection is then idle, and its next request would be lost on it.

use std::io;
use std::mem::MaybeUninit;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::task::{Context, Poll, ready};
use std::time::Duration;

use http::HeaderValue;
use http::header::CONNECTION;
use hyper::body::{Body, Frame, SizeHint};
use hyper::{Request, Response, StatusCode, Version};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::{Instant, Sleep};

/// The longest that a closed connection takes what its peer still sends.
pub const LINGER: Duration = Duration::from_secs(10);

/// The longest silence of the peer within it.
pub const LINGER_QUIET: Duration = Duration::from_secs(2);

/// What is taken in one read, and dropped.
const PIECE: usize = 8 * 1024;

/// The longest body that counts as one that came with its head: the HTTP library takes such a body
/// from a connection whose service left it, and the connection serves on.
const WITH_ITS_HEAD: u64 = 4 * 1024;

/// The body was read to its end, or there is none.
const ENDED: u8 = 0;
/// Not ended, and no longer than [`WITH_ITS_HEAD`].
const SHORT: u8 = 1;
/// Not ended, and longer or of an unknown length.
const LONG: u8 = 2;

/// Whether the body of a connection's last request is still on its way.
#[derive(Clone, Debug, Default)]
pub struct Unread(Arc<AtomicU8>);

impl Unread {
    /// `request`, whose body tells this connection when it ended. A stream of HTTP/2 ends without
    /// its connection, so it is not watched.
    pub fn watch<B: Body>(&self, request: Request<B>) -> Request<UnreadBody<B>> {
        let watched = request.version() != Version::HTTP_2;
        request.map(|body| {
            if watched {
                let length = body.size_hint().exact();
                let state = match length {
                    _ if body.is_end_stream() => ENDED,
                    Some(length) if length <= WITH_ITS_HEAD => SHORT,
                    _ => LONG,
                };
                self.0.store(state, Ordering::Relaxed);
            }
            UnreadBody {
                body,
                unread: watched.then(|| self.clone()),
            }
        })
    }

    /// `response` as this connection gives it: before its request's body ended, it says that the
    /// connection closes after it.
    pub fn answer<B>(&self, mut response: Response<B>) -> Response<B> {
        if self.0.load(Ordering::Relaxed) == LONG
            && response.status() != StatusCode::SWITCHING_PROTOCOLS
        {
            let headers = response.headers_mut();
            headers.insert(CONNECTION, HeaderValue::from_static("close"));
        }
        response
    }

    fn is_unread(&self) -> bool {
        self.0.load(Ordering::Relaxed) != ENDED
    }
}

/// A request's body that says when it ended.
#[derive(Debug)]
pub struct UnreadBody<B> {
    body: B,
    unread: Option<Unread>,
}

impl<B: Body + Unpin> Body for UnreadBody<B> {
    type Data = B::Data;
    type Error = B::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<B::Data>, B::Error>>> {
        let polled = ready!(Pin::new(&mut self.body).poll_frame(cx));
        // An error is the peer's end too: it left, or sent what is no body.
        if (!matches!(polled, Some(Ok(_))) || self.body.is_end_stream())
            && let Some(unread) = self.unread.take()
        {
            unread.0.store(ENDED, Ordering::Relaxed);
        }
        Poll::Ready(polled)
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

/// A connection's socket, whose shutdown waits for the peer's while a body is [`Unread`]: at most
/// [`LINGER`], and [`LINGER_QUIET`] without a byte.
#[derive(Debug)]
pub struct LingerIo<S> {
    stream: S,
    unread: Unread,
    /// The bound on silence and the end of the wait, once this side is closed.
    closed: Option<(Pin<Box<Sleep>>, Instant)>,
}

impl<S> LingerIo<S> {
    /// The socket of the connection whose requests `unread` watches.
    pub fn new(stream: S, unread: Unread) -> Self {
        LingerIo {
            stream,
            unread,
            closed: None,
        }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for LingerIo<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_read(cx, buffer)
    }
}

impl<S: AsyncRead + AsyncWrite + Unpin> AsyncWrite for LingerIo<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        bytes: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write(cx, bytes)
    }

    fn poll_write_vectored(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        parts: &[io::IoSlice<'_>],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.stream).poll_write_vectored(cx, parts)
    }

    fn is_write_vectored(&self) -> bool {
        self.stream.is_write_vectored()
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        let this = &mut *self;
        let (quiet, end) = match &mut this.closed {
            Some(closed) => closed,
            None => {
                ready!(Pin::new(&mut this.stream).poll_shutdown(cx))?;
                if !this.unread.is_unread() {
                    return Poll::Ready(Ok(()));
                }
                let now = Instant::now();
                let quiet = Box::pin(tokio::time::sleep_until(now + LINGER_QUIET));
                this.closed.insert((quiet, now + LINGER))
            }
        };
        let mut piece = [MaybeUninit::uninit(); PIECE];
        loop {
            let mut piece = ReadBuf::uninit(&mut piece);
            match Pin::new(&mut this.stream).poll_read(cx, &mut piece) {
                Poll::Ready(Ok(())) if !piece.filled().is_empty() => {
                    let now = Instant::now();
                    if now >= *end {
                        return Poll::Ready(Ok(()));
                    }
                    quiet.as_mut().reset((now + LINGER_QUIET).min(*end));
                }
                // The peer closed too, or is gone.
                Poll::Ready(_) => return Poll::Ready(Ok(())),
                Poll::Pending => return quiet.as_mut().poll(cx).map(Ok),
            }
        }
    }
}

#[cfg(test)]
#[path = "linger.test.rs"]
mod tests;
