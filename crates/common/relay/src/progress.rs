//! The wait for an answer's head, which the request's body restarts.
//!
//! A server may answer only after it read the whole body, so the wait for its head has no meaning
//! while the body still moves: until the body ends the bound is the time between two of its
//! frames, and from then on the time to the head. The body writes down when it last moved, and the
//! waiting side looks at that only when its deadline comes, so a body of many frames costs one
//! store each and no wake.

use std::future::Future;
use std::pin::{Pin, pin};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::task::{Context, Poll};
use std::time::Duration;

use hyper::body::{Body, Frame, SizeHint};
use tokio::sync::Notify;
use tokio::time::Instant;

/// How far the body of one request came.
#[derive(Debug)]
pub struct BodyProgress {
    epoch: Instant,
    moved_micros: AtomicU64,
    complete: AtomicBool,
    completed: Notify,
}

impl BodyProgress {
    /// The progress of a body; one that has nothing to send is `complete` at once.
    pub fn new(complete: bool) -> Self {
        BodyProgress {
            epoch: Instant::now(),
            moved_micros: AtomicU64::new(0),
            complete: AtomicBool::new(complete),
            completed: Notify::new(),
        }
    }

    /// Another attempt sends the body from its start.
    pub fn restart(&self, complete: bool) {
        self.moved();
        self.complete.store(complete, Ordering::Release);
    }

    /// A frame of the body went.
    pub fn moved(&self) {
        let micros = u64::try_from(self.epoch.elapsed().as_micros()).unwrap_or(u64::MAX);
        self.moved_micros.store(micros, Ordering::Relaxed);
    }

    /// Nothing more of the body goes: it ended, it failed, or the client that sends it let it go.
    pub fn end(&self) {
        if self.complete.load(Ordering::Acquire) {
            return;
        }
        self.moved();
        self.complete.store(true, Ordering::Release);
        self.completed.notify_one();
    }

    /// Whether nothing more of the body goes.
    pub fn is_complete(&self) -> bool {
        self.complete.load(Ordering::Acquire)
    }

    fn last(&self) -> Instant {
        self.epoch + Duration::from_micros(self.moved_micros.load(Ordering::Relaxed))
    }
}

/// The two bounds of the wait for a head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HeadBounds {
    /// The longest time between two frames of a request's body that has not ended.
    pub body_idle: Duration,
    /// The longest time from the end of the request's body to the answer's head.
    pub head: Duration,
}

/// Which bound passed without a head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unanswered {
    /// The request's body stood still.
    BodyIdle,
    /// The body had ended and no head came.
    Head,
}

/// Waits for `sent`, the head of an answer, while the body of its request moves as `progress`
/// says. There is one deadline: the last movement of the body plus the bound of its phase.
pub async fn await_head<F: Future>(
    sent: F,
    progress: &BodyProgress,
    bounds: HeadBounds,
) -> Result<F::Output, Unanswered> {
    let mut sent = pin!(sent);
    let mut complete = progress.is_complete();
    loop {
        let (bound, unanswered) = if complete {
            (bounds.head, Unanswered::Head)
        } else {
            (bounds.body_idle, Unanswered::BodyIdle)
        };
        let deadline = progress.last() + bound;
        tokio::select! {
            biased;
            sent = &mut sent => return Ok(sent),
            // Disarmed once the body ended, or a permit left behind would wake this again.
            () = progress.completed.notified(), if !complete => {
                complete = progress.is_complete();
            }
            () = tokio::time::sleep_until(deadline) => {
                // The body may have moved while this slept: then the deadline moved with it.
                if progress.last() + bound <= Instant::now() && progress.is_complete() == complete {
                    return Err(unanswered);
                }
                complete = progress.is_complete();
            }
        }
    }
}

/// A body that tells a [`BodyProgress`] what it does.
#[derive(Debug)]
pub struct WatchedBody<B, P: AsRef<BodyProgress>> {
    body: B,
    progress: P,
}

impl<B: Body, P: AsRef<BodyProgress>> WatchedBody<B, P> {
    /// Watches `body`.
    pub fn new(body: B, progress: P) -> Self {
        progress.as_ref().restart(body.is_end_stream());
        WatchedBody { body, progress }
    }
}

impl<B, P> Body for WatchedBody<B, P>
where
    B: Body + Unpin,
    P: AsRef<BodyProgress> + Unpin,
{
    type Data = B::Data;
    type Error = B::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<B::Data>, B::Error>>> {
        let polled = Pin::new(&mut self.body).poll_frame(cx);
        let progress = self.progress.as_ref();
        match &polled {
            Poll::Ready(Some(Ok(_))) if self.body.is_end_stream() => progress.end(),
            Poll::Ready(Some(Ok(_))) => progress.moved(),
            Poll::Ready(Some(Err(_)) | None) => progress.end(),
            Poll::Pending => {}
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

impl<B, P: AsRef<BodyProgress>> Drop for WatchedBody<B, P> {
    fn drop(&mut self) {
        // The client that sent it reads no more of it, whatever is left.
        self.progress.as_ref().end();
    }
}

#[cfg(test)]
#[path = "progress.test.rs"]
mod tests;
