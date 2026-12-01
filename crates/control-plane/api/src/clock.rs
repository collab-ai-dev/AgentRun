//! The clocks the server reads: a monotonic one for budgets and waits, the wall clock for the
//! times answers carry. Tests set both by hand.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

/// The clocks of a replica.
pub trait Clock: Send + Sync + std::fmt::Debug + 'static {
    /// Nanoseconds on a monotonic clock since an origin of the clock's choosing.
    fn monotonic_ns(&self) -> u64;

    /// The wall clock in Unix milliseconds.
    fn unix_ms(&self) -> u64;
}

/// The system's clocks.
#[derive(Clone, Copy, Debug)]
pub struct SystemClock {
    origin: Instant,
}

impl SystemClock {
    /// The system's clocks, the monotonic one counted from now.
    pub fn new() -> Self {
        SystemClock {
            origin: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn monotonic_ns(&self) -> u64 {
        u64::try_from(self.origin.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }

    fn unix_ms(&self) -> u64 {
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
    }
}

/// Clocks set by hand: both move together.
#[derive(Clone, Debug)]
pub struct ManualClock {
    monotonic_ns: Arc<AtomicU64>,
    unix_ms: Arc<AtomicU64>,
}

impl ManualClock {
    /// Clocks at `unix_ms`, the monotonic one at 0.
    pub fn new(unix_ms: u64) -> Self {
        ManualClock {
            monotonic_ns: Arc::new(AtomicU64::new(0)),
            unix_ms: Arc::new(AtomicU64::new(unix_ms)),
        }
    }

    /// Moves both clocks forward by `ms` milliseconds.
    pub fn advance_ms(&self, ms: u64) {
        self.monotonic_ns
            .fetch_add(ms.saturating_mul(1_000_000), Ordering::SeqCst);
        self.unix_ms.fetch_add(ms, Ordering::SeqCst);
    }

    /// Moves both clocks forward by `ns` nanoseconds (the wall clock by whole milliseconds).
    pub fn advance_ns(&self, ns: u64) {
        let before = self.monotonic_ns.fetch_add(ns, Ordering::SeqCst);
        let ms = (before + ns) / 1_000_000 - before / 1_000_000;
        self.unix_ms.fetch_add(ms, Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn monotonic_ns(&self) -> u64 {
        self.monotonic_ns.load(Ordering::SeqCst)
    }

    fn unix_ms(&self) -> u64 {
        self.unix_ms.load(Ordering::SeqCst)
    }
}
