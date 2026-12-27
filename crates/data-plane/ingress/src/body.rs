//! A client's request body, lent to one owner at a time.
//!
//! A request goes to a next candidate only while its body is whole: an owner that does not hold
//! the sandbox gave it to nobody. The body stays in its slot and each attempt polls it there
//! through a handle of its own. The slot keeps what went, up to [`KEPT_BYTES`], for the next
//! attempt; one frame more takes the body for good. A poll that finds no frame yet sends nothing:
//! the HTTP client polls the body in the step that writes the head, long before a client on a slow
//! line, or one that waits for `100 Continue`, gave a byte. A handle left over from an earlier
//! attempt reads an ended body. Every frame counts as progress, which restarts the wait for the
//! owner's answer.

use std::collections::VecDeque;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

use agentrun_http_server::UnreadBody;
use agentrun_relay::BodyProgress;
use bytes::Bytes;
use http_body_util::BodyExt;
use hyper::body::{Body, Frame, Incoming, SizeHint};
use parking_lot::Mutex;

/// The most of a body that is kept for a next owner. A command of an SDK and a form are smaller; an
/// upload is not, and its client sends it again.
pub const KEPT_BYTES: usize = 16 * 1024;

/// The most frames of a body that are kept, whatever their size: each costs more than a small one
/// holds.
const KEPT_FRAMES: usize = 64;

/// The body type the ingress reads from a client.
pub type ClientBody = http_body_util::combinators::UnsyncBoxBody<Bytes, hyper::Error>;

/// Boxes a client's body.
pub fn client_body(body: UnreadBody<Incoming>) -> ClientBody {
    body.boxed_unsync()
}

#[derive(Debug)]
struct Slot {
    /// What is still to come from the client.
    body: ClientBody,
    /// The attempt that may poll the body.
    generation: u64,
    /// The frames that came from the client and are held: all of them while the body is whole, else
    /// those the present attempt has not got yet.
    kept: VecDeque<Bytes>,
    /// The bytes of `kept` while the body is whole.
    held: usize,
    /// How many of `kept` the present attempt got.
    given: usize,
    /// Whether a next attempt could send the whole body.
    whole: bool,
    /// Whether the body ended with an error: the client left, or sent what is no body.
    broken: bool,
}

impl Slot {
    /// A held frame that the present attempt has not got.
    fn next_kept(&mut self) -> Option<Bytes> {
        if !self.whole {
            return self.kept.pop_front();
        }
        let frame = self.kept.get(self.given).cloned()?;
        self.given += 1;
        Some(frame)
    }

    /// Holds a frame that goes to the present attempt now, while what is held stays small.
    fn keep(&mut self, frame: &Frame<Bytes>) {
        if !self.whole {
            return;
        }
        match frame.data_ref() {
            Some(data) if self.held + data.len() <= KEPT_BYTES && self.kept.len() < KEPT_FRAMES => {
                self.held += data.len();
                self.kept.push_back(data.clone());
                self.given += 1;
            }
            _ => self.let_go(),
        }
    }

    /// No attempt follows the present one: only what it has not got is held.
    fn let_go(&mut self) {
        self.kept.drain(..self.given);
        self.given = 0;
        self.whole = false;
    }

    fn is_end_stream(&self) -> bool {
        self.given == self.kept.len() && self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        let held: usize = self.kept.iter().skip(self.given).map(Bytes::len).sum();
        let held = u64::try_from(held).unwrap_or(u64::MAX);
        let body = self.body.size_hint();
        let mut hint = SizeHint::new();
        hint.set_lower(body.lower().saturating_add(held));
        if let Some(upper) = body.upper().and_then(|upper| upper.checked_add(held)) {
            hint.set_upper(upper);
        }
        hint
    }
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
                kept: VecDeque::new(),
                held: 0,
                given: 0,
                whole: true,
                broken: false,
            }),
        })
    }

    /// Lends the body to the next attempt.
    pub fn lend(self: &Arc<Self>) -> LentBody {
        let slot = self.slot.lock();
        self.progress.restart(slot.is_end_stream());
        LentBody {
            slot: Arc::clone(self),
            generation: slot.generation,
        }
    }

    /// Takes the body back from the attempt it was lent to. Answers whether it is whole, so that
    /// the next attempt sends all of it.
    pub fn take_back(&self) -> bool {
        let mut slot = self.slot.lock();
        slot.generation += 1;
        if slot.whole {
            slot.given = 0;
        }
        slot.whole
    }

    /// Whether a next attempt could send the whole body.
    pub fn is_whole(&self) -> bool {
        self.slot.lock().whole
    }

    /// The owner of the present attempt has the request: nothing is kept for another.
    pub fn settle(&self) {
        let mut slot = self.slot.lock();
        if slot.whole {
            slot.let_go();
        }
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
        let polled = match slot.next_kept() {
            Some(frame) => Poll::Ready(Some(Ok(Frame::data(frame)))),
            None => {
                let polled = Pin::new(&mut slot.body).poll_frame(cx);
                if let Poll::Ready(Some(Ok(frame))) = &polled {
                    slot.keep(frame);
                }
                polled
            }
        };
        let progress = &self.slot.progress;
        match &polled {
            Poll::Ready(Some(Ok(_))) => {
                if slot.is_end_stream() {
                    progress.end();
                } else {
                    progress.moved();
                }
            }
            // The owner saw a broken body: the request cannot be sent again as it was meant.
            Poll::Ready(Some(Err(_))) => {
                slot.let_go();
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
        slot.generation != self.generation || slot.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        let slot = self.slot.slot.lock();
        if slot.generation == self.generation {
            slot.size_hint()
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
