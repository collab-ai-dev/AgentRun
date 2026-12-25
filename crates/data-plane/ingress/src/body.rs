//! A client's request body, lent to one owner at a time.
//!
//! A request goes to a next candidate only while none of its body went. The body stays in its slot
//! and each attempt polls it there through a handle of its own: the first frame an attempt gets
//! takes the body for good, and a poll that finds no frame yet sends nothing. The HTTP client
//! polls the body in the step that writes the head, long before a client on a slow line, or one
//! that waits for `100 Continue`, gave a byte. A handle left over from an earlier attempt reads an
//! ended body. Every frame counts as progress, which restarts the wait for the owner's answer.

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use agentrun_http_server::UnreadBody;
use agentrun_relay::BodyProgress;
use bytes::Bytes;
use http_body_util::BodyExt;
use hyper::body::{Body, Frame, Incoming, SizeHint};
use parking_lot::Mutex;

/// The body type the ingress reads from a client.
pub type ClientBody = http_body_util::combinators::UnsyncBoxBody<Bytes, hyper::Error>;

/// Boxes a client's body.
pub fn client_body(body: UnreadBody<Incoming>) -> ClientBody {
    body.boxed_unsync()
}

#[derive(Debug)]
struct Slot {
    body: ClientBody,
    /// The attempt that may poll the body.
    generation: u64,
    /// Whether an attempt got a frame, or the error the body ended with.
    sent: bool,
    /// Whether the body ended with an error: the client left, or sent what is no body.
    broken: bool,
}

/// The body of one client request. Its lock has no contention: one attempt polls at a time, and
/// the body is taken back only after an attempt ended.
#[derive(Debug)]
pub struct BodySlot {
    slot: Mutex<Slot>,
    progress: BodyProgress,
}

impl BodySlot {
    /// The slot of `body`.
    pub fn new(body: ClientBody) -> Arc<Self> {
        Arc::new(BodySlot {
            progress: BodyProgress::new(body.is_end_stream()),
            slot: Mutex::new(Slot {
                body,
                generation: 0,
                sent: false,
                broken: false,
            }),
        })
    }

    /// Lends the body to the next attempt.
    pub fn lend(self: &Arc<Self>) -> LentBody {
        let slot = self.slot.lock();
        self.progress.restart(slot.body.is_end_stream());
        LentBody {
            slot: Arc::clone(self),
            generation: slot.generation,
        }
    }

    /// Takes the body back from the attempt it was lent to. Answers whether it is whole: no attempt
    /// got any of it.
    pub fn take_back(&self) -> bool {
        let mut slot = self.slot.lock();
        slot.generation += 1;
        !slot.sent
    }

    /// Whether an attempt got any of the body.
    pub fn was_sent(&self) -> bool {
        self.slot.lock().sent
    }

    /// Whether the body broke on the client's side: an attempt that failed with it says nothing
    /// about its owner.
    pub fn is_broken(&self) -> bool {
        self.slot.lock().broken
    }

    /// How far the present attempt's body came.
    pub fn progress(&self) -> &BodyProgress {
        &self.progress
    }
}

/// The body as one attempt holds it.
#[derive(Debug)]
pub struct LentBody {
    slot: Arc<BodySlot>,
    generation: u64,
}

impl Body for LentBody {
    type Data = Bytes;
    type Error = hyper::Error;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, hyper::Error>>> {
        let mut slot = self.slot.slot.lock();
        if slot.generation != self.generation {
            return Poll::Ready(None);
        }
        let polled = Pin::new(&mut slot.body).poll_frame(cx);
        let progress = &self.slot.progress;
        match &polled {
            Poll::Ready(Some(Ok(_))) => {
                slot.sent = true;
                if slot.body.is_end_stream() {
                    progress.end();
                } else {
                    progress.moved();
                }
            }
            // The owner saw a broken body: the request cannot be sent again as it was meant.
            Poll::Ready(Some(Err(_))) => {
                slot.sent = true;
                slot.broken = true;
                progress.end();
            }
            Poll::Ready(None) => progress.end(),
            Poll::Pending => {}
        }
        polled
    }

    fn is_end_stream(&self) -> bool {
        let slot = self.slot.slot.lock();
        slot.generation != self.generation || slot.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        let slot = self.slot.slot.lock();
        if slot.generation == self.generation {
            slot.body.size_hint()
        } else {
            SizeHint::with_exact(0)
        }
    }
}

impl Drop for LentBody {
    fn drop(&mut self) {
        // The HTTP client sends no more of it, whatever is left. A handle of an earlier attempt
        // says nothing about the present one.
        let slot = self.slot.slot.lock();
        if slot.generation == self.generation {
            self.slot.progress.end();
        }
    }
}

#[cfg(test)]
#[path = "body.test.rs"]
mod tests;
