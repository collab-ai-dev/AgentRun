//! The liveness record: one count that grows only while a serving unit answers its guest
//! (faults and pages for a fault loop, requests and pages for a memory device, requests for a
//! disk). It holds no metric. The path that moves the count wakes the unit's writer, which
//! writes at most once a second and once more when the unit ends. A unit whose guest asks
//! nothing writes nothing.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use tokio::sync::Notify;

use crate::records::backing::Progress;
use crate::records::{RecordVersion, store};

/// The writer writes at most once in this interval.
pub const LIVENESS_INTERVAL: Duration = Duration::from_secs(1);

/// A serving unit's liveness count.
#[derive(Debug, Default)]
pub struct Liveness {
    count: AtomicU64,
    /// The count its record holds already: none for a new unit, its predecessor's for a
    /// replacement.
    recorded: u64,
    moved: Notify,
    ended: AtomicBool,
    /// Wakes the writer out of its interval's wait once the unit ended.
    ending: Notify,
}

impl Liveness {
    /// A count at zero.
    pub fn new() -> Arc<Self> {
        Arc::new(Liveness::default())
    }

    /// A count that starts at `count` (a replacement's, from its predecessor's record).
    pub fn starting_at(count: u64) -> Arc<Self> {
        Arc::new(Liveness {
            count: AtomicU64::new(count),
            recorded: count,
            ..Liveness::default()
        })
    }

    /// The unit answered its guest `n` more times.
    pub fn add(&self, n: u64) {
        if n == 0 {
            return;
        }
        self.count.fetch_add(n, Ordering::Relaxed);
        self.moved.notify_one();
    }

    /// The count now.
    pub fn count(&self) -> u64 {
        self.count.load(Ordering::Relaxed)
    }

    /// The unit ended: its writer writes once more and stops.
    pub fn end(&self) {
        self.ended.store(true, Ordering::Release);
        self.moved.notify_one();
        self.ending.notify_one();
    }

    fn has_ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }

    /// Writes the count to `path` as it moves, at most once each `interval`, and once more at
    /// the end; a count that never moved is never written.
    pub async fn write_loop(self: Arc<Self>, path: PathBuf, interval: Duration) {
        let mut written = self.recorded;
        loop {
            if !self.has_ended() {
                self.moved.notified().await;
            }
            let count = self.count();
            if written != count {
                let target = path.clone();
                let stored = tokio::task::spawn_blocking(move || {
                    store(
                        &target,
                        &Progress {
                            version: RecordVersion::CURRENT,
                            count,
                        },
                    )
                })
                .await;
                match stored {
                    Ok(Ok(())) => written = count,
                    Ok(Err(error)) => {
                        tracing::debug!(path = %path.display(), %error, "a liveness record was not written");
                        if self.has_ended() {
                            return;
                        }
                    }
                    Err(_) => return,
                }
            }
            if self.has_ended() {
                if written == self.count() {
                    return;
                }
                continue;
            }
            tokio::select! {
                () = tokio::time::sleep(interval) => {}
                () = self.ending.notified() => {}
            }
        }
    }
}

#[cfg(test)]
#[path = "liveness.test.rs"]
mod tests;
