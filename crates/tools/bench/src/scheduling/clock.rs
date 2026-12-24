//! The one clock of a run: the scheduler, the nodes, the link and the load read it, so a run in
//! virtual time and one in wall time are the same code.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_scheduling::UnixMs;
use tokio::sync::watch;
use tokio::time::Instant;

/// The run's origin as Unix milliseconds: far from the host's own time, so a reading of another
/// clock shows as an absurd age.
const EPOCH_MS: u64 = 1_800_000_000_000;

/// The run's clock.
#[derive(Debug)]
pub(crate) struct CellClock {
    origin: Instant,
    /// When the load started.
    load: OnceLock<Instant>,
    started: watch::Sender<bool>,
    /// Bumped at each reading of a call's number, for keyed draws.
    calls: AtomicU64,
}

impl CellClock {
    /// A clock that starts now, on the ambient runtime's time.
    pub(crate) fn new() -> Self {
        CellClock {
            origin: Instant::now(),
            load: OnceLock::new(),
            started: watch::Sender::new(false),
            calls: AtomicU64::new(0),
        }
    }

    /// Milliseconds since the origin.
    pub(crate) fn ms(&self) -> u64 {
        u64::try_from(self.origin.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    pub(crate) fn unix(&self) -> u64 {
        EPOCH_MS + self.ms()
    }

    /// The instant `ms` milliseconds after the origin.
    pub(crate) fn at(&self, ms: u64) -> Instant {
        self.origin + Duration::from_millis(ms)
    }

    /// The load starts now.
    pub(crate) fn start_load(&self) {
        let _ = self.load.set(Instant::now());
        self.started.send_replace(true);
    }

    /// Milliseconds of load so far; none before it starts.
    pub(crate) fn load_ms(&self) -> Option<u64> {
        self.load
            .get()
            .map(|start| u64::try_from(start.elapsed().as_millis()).unwrap_or(u64::MAX))
    }

    /// Microseconds of load so far; 0 before it starts.
    pub(crate) fn load_us(&self) -> u64 {
        self.load.get().map_or(0, |start| {
            u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX)
        })
    }

    /// The instant `ms` milliseconds into the load, once it started.
    pub(crate) async fn load_at(&self, ms: u64) -> Instant {
        let mut started = self.started.subscribe();
        let _ = started.wait_for(|started| *started).await;
        self.load.get().copied().unwrap_or(self.origin) + Duration::from_millis(ms)
    }

    /// The next number, unique in the run.
    pub(crate) fn number(&self) -> u64 {
        self.calls.fetch_add(1, Ordering::Relaxed)
    }
}

impl agentrun_cp_placement::worker::Clock for CellClock {
    fn now(&self) -> UnixMs {
        UnixMs(self.unix())
    }
}

/// The instant now, for the node's actor: it follows virtual time.
pub(crate) fn now_std() -> std::time::Instant {
    Instant::now().into_std()
}
