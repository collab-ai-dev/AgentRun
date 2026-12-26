//! A body that tells the table when its reader takes nothing more of it.

use std::pin::Pin;
use std::task::{Context, Poll};

use hyper::body::{Body, Frame, SizeHint};

use crate::stall::StallWatch;

/// A body whose reader is watched. The HTTP library asks a body for its next frame only once it
/// has room for one, so a reader that stands still is one that got a frame and does not ask again.
#[derive(Debug)]
pub struct StallBody<B> {
    body: B,
    watch: Option<StallWatch>,
}

impl<B> StallBody<B> {
    /// Watches the reader of `body`, or nothing without a `watch`.
    pub fn new(body: B, watch: Option<StallWatch>) -> Self {
        StallBody { body, watch }
    }
}

impl<B: Body + Unpin> Body for StallBody<B> {
    type Data = B::Data;
    type Error = B::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<B::Data>, B::Error>>> {
        let this = &mut *self;
        let polled = Pin::new(&mut this.body).poll_frame(cx);
        if let Some(watch) = &mut this.watch {
            if matches!(polled, Poll::Ready(Some(Ok(_)))) && !this.body.is_end_stream() {
                watch.blocked();
            } else {
                watch.free();
            }
        }
        polled
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

#[cfg(test)]
#[path = "stall_body.test.rs"]
mod tests;
