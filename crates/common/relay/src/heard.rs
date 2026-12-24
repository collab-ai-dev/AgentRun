//! The silence of a connection, seen at its socket.
//!
//! The HTTP library does not ask a body for more while the reader's socket is full, so a timer in
//! a body never fires for the reader that stopped. The socket knows: each read and each write that
//! moved a byte writes down when, and the task that drives the connection looks at that only when
//! its timer fires.

use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll, ready};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::time::Instant;

/// When a byte last moved.
#[derive(Debug)]
pub struct Heard {
    epoch: Instant,
    millis: AtomicU64,
}

impl Default for Heard {
    fn default() -> Self {
        Heard {
            epoch: Instant::now(),
            millis: AtomicU64::new(0),
        }
    }
}

impl Heard {
    /// A byte moved.
    pub fn mark(&self) {
        let millis = u64::try_from(self.epoch.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.millis.store(millis, Ordering::Relaxed);
    }

    /// When one last did, or when this began.
    pub fn last(&self) -> Instant {
        self.epoch + Duration::from_millis(self.millis.load(Ordering::Relaxed))
    }

    /// Waits until no byte moved for `bound`. It wakes once in a bound, not for each byte.
    pub async fn silence(&self, bound: Duration) {
        loop {
            let at = self.last() + bound;
            if at <= Instant::now() {
                return;
            }
            tokio::time::sleep_until(at).await;
        }
    }
}

/// A stream that marks what it moves.
#[derive(Debug)]
pub struct HeardIo<S> {
    io: S,
    heard: Arc<Heard>,
}

impl<S> HeardIo<S> {
    /// Marks the bytes of `io` in `heard`.
    pub fn new(io: S, heard: Arc<Heard>) -> Self {
        HeardIo { io, heard }
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for HeardIo<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let before = buf.filled().len();
        ready!(Pin::new(&mut self.io).poll_read(cx, buf))?;
        if buf.filled().len() > before {
            self.heard.mark();
        }
        Poll::Ready(Ok(()))
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for HeardIo<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let written = ready!(Pin::new(&mut self.io).poll_write(cx, buf))?;
        self.heard.mark();
        Poll::Ready(Ok(written))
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
        let written = ready!(Pin::new(&mut self.io).poll_write_vectored(cx, bufs))?;
        self.heard.mark();
        Poll::Ready(Ok(written))
    }

    fn is_write_vectored(&self) -> bool {
        self.io.is_write_vectored()
    }
}

#[cfg(test)]
#[path = "heard.test.rs"]
mod tests;
