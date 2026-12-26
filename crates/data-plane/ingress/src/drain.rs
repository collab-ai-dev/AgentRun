//! The stop of a replica. A balancer learns only from its next health checks that a replica goes,
//! so a stop first says so and still serves; then admission closes and relays finish; then what is
//! left ends. A client whose stream ends reconnects to another replica.
//!
//! | Phase | Listener | Requests | Ends |
//! |---|---|---|---|
//! | Open | Accepts | Served | With the first stop signal |
//! | Lame duck | Accepts | Served, and the connection closes after the answer | After [`StopBounds::lame_duck`] |
//! | Draining | Closed; connections with nothing open go | Refused | When no work is left, or after [`StopBounds::drain`] |
//! | Stopped | Closed | Every stream ends | When no work is left, or after [`END_WAIT`] |
//!
//! A second signal leads to the last phase at once.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicUsize, Ordering};
use std::time::Duration;

use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

/// How long a stop waits for what it ended.
pub const END_WAIT: Duration = Duration::from_secs(2);

/// The phase of a replica.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum Phase {
    /// Serving.
    Open,
    /// Serving, and not ready: the balancer sends new connections elsewhere.
    LameDuck,
    /// Admission is closed; relays finish.
    Draining,
    /// What is left is ended.
    Stopped,
}

/// How long the phases of a stop last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StopBounds {
    /// Serving on while the balancer learns that the replica goes.
    pub lame_duck: Duration,
    /// Letting relays finish.
    pub drain: Duration,
}

/// The drain of one replica: its phase and the work still running.
#[derive(Debug)]
pub struct Drain {
    /// A [`Phase`], read by every request.
    phase: AtomicU8,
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
            phase: AtomicU8::new(Phase::Open as u8),
            closing: CancellationToken::new(),
            ending: CancellationToken::new(),
            active: AtomicUsize::new(0),
            idle: Notify::new(),
        })
    }

    /// The phase.
    pub fn phase(&self) -> Phase {
        match self.phase.load(Ordering::Acquire) {
            0 => Phase::Open,
            1 => Phase::LameDuck,
            2 => Phase::Draining,
            _ => Phase::Stopped,
        }
    }

    /// Whether requests are admitted.
    pub fn is_open(&self) -> bool {
        self.phase() < Phase::Draining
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

    /// Stops, phase after phase; when `again` ends, with the last phase at once.
    pub async fn stop(&self, bounds: StopBounds, again: impl Future<Output = ()>) -> Stopped {
        let phases = async {
            self.phase.store(Phase::LameDuck as u8, Ordering::Release);
            tokio::time::sleep(bounds.lame_duck).await;
            self.close();
            self.wait_idle(bounds.drain).await
        };
        let finished = tokio::select! {
            finished = phases => finished,
            () = again => false,
        };
        let ended = if finished { 0 } else { self.active() };
        self.close();
        self.phase.store(Phase::Stopped as u8, Ordering::Release);
        self.ending.cancel();
        if ended > 0 {
            self.wait_idle(END_WAIT).await;
        }
        Stopped {
            ended,
            left: self.active(),
        }
    }

    fn close(&self) {
        self.phase.store(Phase::Draining as u8, Ordering::Release);
        self.closing.cancel();
    }
}

#[cfg(test)]
#[path = "drain.test.rs"]
mod tests;
