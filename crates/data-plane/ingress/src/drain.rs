//! Stop and drain: a stop closes admission, lets relays finish for the drain time, then ends what
//! is left and waits up to 2 s for it. A client whose stream ends reconnects to another replica.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use tokio::sync::{Notify, watch};
use tokio_util::sync::CancellationToken;

/// How long a stop waits for what it ended.
pub const END_WAIT: Duration = Duration::from_secs(2);

/// The phase of a replica.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Accepting connections and requests.
    Open,
    /// Admission is closed; relays finish.
    Draining,
    /// What is left is ended.
    Stopped,
}

/// The drain of one replica: its phase and the work still running.
#[derive(Debug)]
pub struct Drain {
    phase: watch::Sender<Phase>,
    closing: CancellationToken,
    ending: CancellationToken,
    active: AtomicUsize,
    idle: Notify,
}

/// One unit of work a stop waits for: a connection or a bridged stream.
#[derive(Debug)]
pub struct DrainGuard {
    drain: Arc<Drain>,
}

impl Drop for DrainGuard {
    fn drop(&mut self) {
        if self.drain.active.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.drain.idle.notify_waiters();
        }
    }
}

/// What a stop found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stopped {
    /// Work still running when the drain time ran out.
    pub ended: usize,
    /// Work still running after the end wait.
    pub left: usize,
}

impl Drain {
    /// An open replica.
    pub fn new() -> Arc<Self> {
        Arc::new(Drain {
            phase: watch::channel(Phase::Open).0,
            closing: CancellationToken::new(),
            ending: CancellationToken::new(),
            active: AtomicUsize::new(0),
            idle: Notify::new(),
        })
    }

    /// Whether requests are admitted.
    pub fn is_open(&self) -> bool {
        *self.phase.borrow() == Phase::Open
    }

    /// The phase, to wait on.
    pub fn subscribe(&self) -> watch::Receiver<Phase> {
        self.phase.subscribe()
    }

    /// Cancelled when admission closes: a connection with nothing open goes. Each connection waits
    /// on a child of its own.
    pub fn idle(&self) -> &CancellationToken {
        &self.closing
    }

    /// Cancelled when the drain ends: every connection and tunnel goes. Each waits on a child of
    /// its own.
    pub fn streams(&self) -> &CancellationToken {
        &self.ending
    }

    /// Counts one unit of work until the guard drops.
    pub fn guard(self: &Arc<Self>) -> DrainGuard {
        self.active.fetch_add(1, Ordering::AcqRel);
        DrainGuard {
            drain: Arc::clone(self),
        }
    }

    /// The work running.
    pub fn active(&self) -> usize {
        self.active.load(Ordering::Acquire)
    }

    async fn wait_idle(&self, bound: Duration) -> bool {
        let wait = async {
            loop {
                let idle = self.idle.notified();
                if self.active() == 0 {
                    return;
                }
                idle.await;
            }
        };
        tokio::time::timeout(bound, wait).await.is_ok()
    }

    /// Stops: closes admission, waits up to `drain_for`, ends what is left, waits up to 2 s.
    pub async fn stop(&self, drain_for: Duration) -> Stopped {
        self.phase.send_replace(Phase::Draining);
        self.closing.cancel();
        if self.wait_idle(drain_for).await {
            self.phase.send_replace(Phase::Stopped);
            self.ending.cancel();
            return Stopped { ended: 0, left: 0 };
        }
        let ended = self.active();
        self.phase.send_replace(Phase::Stopped);
        self.ending.cancel();
        self.wait_idle(END_WAIT).await;
        Stopped {
            ended,
            left: self.active(),
        }
    }
}

#[cfg(test)]
#[path = "drain.test.rs"]
mod tests;
