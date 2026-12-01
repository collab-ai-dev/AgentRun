//! A client's request body, lent to one owner at a time.
//!
//! A request goes to a next candidate only while none of its body went: the body is lent to each
//! attempt, and the first frame an attempt reads takes it for good. An attempt that ends before it
//! read anything gives the body back for the next one; a body still lent to an earlier attempt
//! then reads as ended there. Every frame read counts as progress, which restarts the wait for
//! the owner's answer.

use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll};

use bytes::Bytes;
use http_body_util::BodyExt;
use hyper::body::{Body, Frame, Incoming, SizeHint};
use parking_lot::Mutex;

/// The body type the ingress reads from a client.
pub type ClientBody = http_body_util::combinators::UnsyncBoxBody<Bytes, hyper::Error>;

/// Boxes a client's body.
pub fn client_body(body: Incoming) -> ClientBody {
    body.boxed_unsync()
}

#[derive(Debug)]
struct Slot {
    body: Option<ClientBody>,
    generation: u64,
    read: bool,
}

/// The body of one client request.
#[derive(Debug)]
pub struct BodySlot {
    slot: Mutex<Slot>,
    progress: AtomicU64,
}

impl BodySlot {
    /// The slot of `body`.
    pub fn new(body: ClientBody) -> Arc<Self> {
        Arc::new(BodySlot {
            slot: Mutex::new(Slot {
                body: Some(body),
                generation: 0,
                read: false,
            }),
            progress: AtomicU64::new(0),
        })
    }

    /// Lends the body to the next attempt.
    pub fn lend(self: &Arc<Self>) -> LentBody {
        let generation = self.slot.lock().generation;
        LentBody {
            slot: Arc::clone(self),
            generation,
            body: None,
        }
    }

    /// Takes the body back from the attempt it was lent to. Answers whether it is whole: no attempt
    /// read any of it.
    pub fn take_back(&self) -> bool {
        let mut slot = self.slot.lock();
        slot.generation += 1;
        !slot.read
    }

    /// Whether an attempt read any of the body.
    pub fn was_read(&self) -> bool {
        self.slot.lock().read
    }

    /// The frames read so far.
    pub fn progress(&self) -> u64 {
        self.progress.load(Ordering::Relaxed)
    }
}

/// The body as one attempt holds it.
#[derive(Debug)]
pub struct LentBody {
    slot: Arc<BodySlot>,
    generation: u64,
    body: Option<ClientBody>,
}

impl Body for LentBody {
    type Data = Bytes;
    type Error = hyper::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, hyper::Error>>> {
        let this = &mut *self;
        if this.body.is_none() {
            let mut slot = this.slot.slot.lock();
            if slot.generation != this.generation {
                return Poll::Ready(None);
            }
            match slot.body.take() {
                Some(body) => {
                    slot.read = true;
                    this.body = Some(body);
                }
                None => return Poll::Ready(None),
            }
        }
        let Some(body) = this.body.as_mut() else {
            return Poll::Ready(None);
        };
        let polled = Pin::new(body).poll_frame(cx);
        if let Poll::Ready(Some(Ok(_))) = &polled {
            this.slot.progress.fetch_add(1, Ordering::Relaxed);
        }
        polled
    }

    fn is_end_stream(&self) -> bool {
        if let Some(body) = &self.body {
            return body.is_end_stream();
        }
        let slot = self.slot.slot.lock();
        slot.generation != self.generation || slot.body.as_ref().is_none_or(Body::is_end_stream)
    }

    fn size_hint(&self) -> SizeHint {
        if let Some(body) = &self.body {
            return body.size_hint();
        }
        let slot = self.slot.slot.lock();
        match &slot.body {
            Some(body) if slot.generation == self.generation => body.size_hint(),
            _ => SizeHint::with_exact(0),
        }
    }
}

#[cfg(test)]
#[path = "body.test.rs"]
mod tests;
