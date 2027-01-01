//! When a write that waits for room is tried, although nothing says that there is any.
//!
//! A vsock connection whose peer left while a write had no room for its bytes reports that it is
//! readable and hung up, and never that it is writable. The write itself would say at once that
//! nobody is there. So a write that waits asks from time to time.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll, ready};
use std::time::Duration;

use tokio::time::{Instant, Sleep, sleep};

/// The first wait. Each that follows is twice as long, up to [`LONGEST`].
const FIRST: Duration = Duration::from_millis(500);
/// The longest wait between two tries.
const LONGEST: Duration = Duration::from_secs(8);

/// The tries of one stream's writes. A stream whose writes never wait has no timer.
#[derive(Debug)]
pub struct WriteTries {
    timer: Option<Pin<Box<Sleep>>>,
    wait: Duration,
}

impl Default for WriteTries {
    fn default() -> Self {
        WriteTries {
            timer: None,
            wait: FIRST,
        }
    }
}

impl WriteTries {
    /// Ready when the write that waits is to be tried. The next try is then further away.
    pub fn poll_due(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        let timer = (self.timer).get_or_insert_with(|| Box::pin(sleep(self.wait)));
        ready!(timer.as_mut().poll(cx));
        self.wait = (self.wait * 2).min(LONGEST);
        timer.as_mut().reset(Instant::now() + self.wait);
        Poll::Ready(())
    }

    /// A write went through, or ended the stream. The timer is left as it is, so a busy stream
    /// sets none for each write: the next one that waits is at most tried early.
    pub fn went(&mut self) {
        self.wait = FIRST;
    }
}

#[cfg(test)]
#[path = "room.test.rs"]
mod tests;
