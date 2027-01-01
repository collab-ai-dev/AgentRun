//! The ring threads of a process, and what an error of entering a ring means.
//!
//! One ring thread serves queues of many devices, so what becomes of an error there decides
//! about many guests. An error that goes away is waited out ([`Patience`]). Any other one ends the
//! thread: its devices are told that they failed, and the next queue goes to a thread that takes
//! its place ([`RingThreads`]).

use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use rustix::io::Errno;

use crate::error::{Result, SettingsSnafu};
use crate::metrics::EnterRetry;
use crate::worker::{Arming, Failures, Place, QueueHandle, QueueSpec, QueueThread};

/// The wait after the first error that goes away; each next one is twice as long.
const FIRST_PAUSE: Duration = Duration::from_millis(1);
/// The longest wait between two tries.
const LONGEST_PAUSE: Duration = Duration::from_millis(50);
/// How long a ring is tried again before it counts as broken: long enough for the kernel to find
/// memory, and far below what a guest waits for a read.
pub(crate) const ENTER_GIVE_UP: Duration = Duration::from_secs(5);

/// The error of entering a ring that goes away by itself: the kernel had no memory for a request
/// or no room for a completion, and took nothing. None for every other error, also for the one
/// that says that a completion was lost: it may have been a guest's request, which nobody would
/// ever answer, and a device with such a request cannot be stopped while the ring stands.
pub(crate) fn goes_away(error: &io::Error) -> Option<EnterRetry> {
    match Errno::from_io_error(error)? {
        Errno::AGAIN => Some(EnterRetry::Again),
        Errno::BUSY => Some(EnterRetry::Busy),
        Errno::NOMEM => Some(EnterRetry::NoMemory),
        _ => None,
    }
}

/// How often and how long one entry of a ring is tried again.
#[derive(Debug)]
pub(crate) struct Patience {
    since: Option<Instant>,
    pause: Duration,
}

impl Patience {
    pub(crate) fn new() -> Self {
        Patience {
            since: None,
            pause: FIRST_PAUSE,
        }
    }

    /// The wait before the next try, asked at `now`; none once it was tried for
    /// [`ENTER_GIVE_UP`].
    pub(crate) fn next(&mut self, now: Instant) -> Option<Duration> {
        let since = *self.since.get_or_insert(now);
        if now.saturating_duration_since(since) >= ENTER_GIVE_UP {
            return None;
        }
        let pause = self.pause;
        self.pause = (pause * 2).min(LONGEST_PAUSE);
        Some(pause)
    }
}

type Start = Box<dyn Fn(usize) -> Result<QueueThread> + Send + Sync>;

/// The ring threads of a process. A queue goes to the one that holds the fewest queues.
pub struct RingThreads {
    threads: Mutex<Vec<Arc<QueueThread>>>,
    start: Start,
    failures: Failures,
}

impl std::fmt::Debug for RingThreads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RingThreads")
            .field("queues", &self.queues())
            .finish_non_exhaustive()
    }
}

impl RingThreads {
    /// Starts `count` ring threads (at least one), the `n`-th by `start(n)`, which also starts
    /// what takes the place of one that ended.
    pub fn start(
        count: usize,
        start: impl Fn(usize) -> Result<QueueThread> + Send + Sync + 'static,
    ) -> Result<Self> {
        let threads = (0..count.max(1)).map(|n| start(n).map(Arc::new));
        Ok(RingThreads {
            threads: Mutex::new(threads.collect::<Result<_>>()?),
            start: Box::new(start),
            failures: Failures::default(),
        })
    }

    /// Where the failure of each device that these threads serve is told.
    pub fn failures(&self) -> &Failures {
        &self.failures
    }

    /// The queues that each thread holds.
    pub fn queues(&self) -> Vec<usize> {
        self.threads.lock().iter().map(|t| t.queues()).collect()
    }

    /// Hands `spec` to the living thread that holds the fewest queues. It arms every tag of the
    /// queue before this answers.
    pub fn serve(&self, spec: QueueSpec) -> Result<QueueHandle> {
        self.begin(spec)?.wait()
    }

    /// [`RingThreads::serve`] that does not wait for the thread: the queues of a device are armed
    /// at once, each on its thread.
    pub fn begin(&self, spec: QueueSpec) -> Result<Arming> {
        let (thread, place) = self.fewest()?;
        thread.begin(spec, place)
    }

    /// The living thread that holds the fewest queues, once each that ended has another one in
    /// its place, and a place on it: whoever asks next, before the thread has seen this queue,
    /// counts it. A thread that cannot be started leaves its place to the next call.
    fn fewest(&self) -> Result<(Arc<QueueThread>, Place)> {
        let mut ended = Vec::new();
        let fewest = {
            let mut threads = self.threads.lock();
            for (n, thread) in threads.iter_mut().enumerate() {
                if thread.is_alive() {
                    continue;
                }
                if let Ok(next) = (self.start)(n) {
                    ended.push(std::mem::replace(thread, Arc::new(next)));
                }
            }
            let living = threads.iter().filter(|thread| thread.is_alive());
            let fewest = living.min_by_key(|thread| thread.queues());
            fewest.map(|thread| (Arc::clone(thread), thread.place()))
        };
        // The last hold of an ended thread waits for it, which holds up no other start here.
        drop(ended);
        fewest.ok_or_else(|| {
            SettingsSnafu {
                reason: "no ring thread",
            }
            .build()
        })
    }
}

#[cfg(test)]
#[path = "rings.test.rs"]
mod tests;
