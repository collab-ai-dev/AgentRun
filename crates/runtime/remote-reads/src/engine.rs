//! What every broker of a process shares: the scheduler, the byte rooms, the hedge tokens, the
//! provider records, the discovery data, and the lanes of its blocking threads.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use agentrun_artifact_format::ObjectName;
use agentrun_singleflight::FlightGroup;
use parking_lot::Mutex;
use tokio::sync::Semaphore;

use crate::budget::ByteRoom;
use crate::contents::Contents;
use crate::discovery::Discovery;
use crate::fetch::LOSERS;
use crate::lane::{
    BACKGROUND_CACHE_WRITES, BlockingLane, CACHE_LOOKS, GUEST_CACHE_WRITES, WAITING_READ_THREADS,
};
use crate::metrics::WriteBehindClass;
use crate::provider::Providers;
use crate::recover::Recoveries;
use crate::scheduler::{RequestScheduler, SchedulerSettings};
use crate::settling::Settling;

/// The default window budget.
pub const WINDOW_BUDGET: u64 = 512 << 20;
/// The default write-behind room of guests' runs.
pub const GUEST_WRITE_BEHIND: u64 = 256 << 20;
/// The default write-behind room of background runs.
pub const BACKGROUND_WRITE_BEHIND: u64 = 128 << 20;
/// One hedge, in the units its shares are counted in: a share as small as one in ten thousand
/// counts.
const HEDGE: u32 = 1_000_000;
/// The hedges the engine holds at most.
const HEDGES_MAX: u32 = 8 * HEDGE;
/// The reads that ask two sources at once, at a time: in a burst of restores every read would
/// else be sent twice, just when the origin and the peers are the busiest. A design goal.
pub const RACES: usize = 32;

/// The engine's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EngineSettings {
    pub scheduler: SchedulerSettings,
    pub window_budget: u64,
    pub guest_write_behind: u64,
    pub background_write_behind: u64,
    /// The quantile of an origin's first-byte times a silent guest read hedges at.
    pub hedge_quantile: f64,
    /// The reads that ask two sources at once, at a time.
    pub races: usize,
    /// Reads the kernel would make wait that run at once (`remote.waiting_read_threads`).
    pub waiting_read_threads: usize,
    /// A warm's looks into sparse cache entries that run at once.
    pub cache_looks: usize,
    /// Cache writes of guests' runs, and of background runs, that run at once.
    pub guest_cache_writes: usize,
    pub background_cache_writes: usize,
}

impl Default for EngineSettings {
    fn default() -> Self {
        EngineSettings {
            scheduler: SchedulerSettings::default(),
            window_budget: WINDOW_BUDGET,
            guest_write_behind: GUEST_WRITE_BEHIND,
            background_write_behind: BACKGROUND_WRITE_BEHIND,
            hedge_quantile: 0.95,
            races: RACES,
            waiting_read_threads: WAITING_READ_THREADS,
            cache_looks: CACHE_LOOKS,
            guest_cache_writes: GUEST_CACHE_WRITES,
            background_cache_writes: BACKGROUND_CACHE_WRITES,
        }
    }
}

/// Hedges: each pass of a read that a guest waits for earns `1 − quantile` of one where it asks
/// the origin, so the hedges are that share of the requests they guard; at most eight are held.
#[derive(Debug)]
pub struct HedgeTokens {
    millionths: AtomicU32,
    earned: u32,
}

impl HedgeTokens {
    /// No hedge held; each read earns `1 − quantile`.
    pub fn new(quantile: f64) -> Self {
        let share = (1.0 - quantile.clamp(0.0, 1.0)) * f64::from(HEDGE);
        let earned = (share.round() as u32).max(1);
        HedgeTokens {
            millionths: AtomicU32::new(0),
            earned,
        }
    }

    /// A guest-blocking read earns its share.
    pub fn earn(&self) {
        let earned = self.earned;
        let _ = self
            .millionths
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |held| {
                (held < HEDGES_MAX).then(|| (held + earned).min(HEDGES_MAX))
            });
    }

    /// Spends one hedge if one is held.
    pub fn try_spend(&self) -> bool {
        self.millionths
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |held| {
                held.checked_sub(HEDGE)
            })
            .is_ok()
    }

    /// Hedges held, in millionths.
    pub fn held(&self) -> u32 {
        self.millionths.load(Ordering::Relaxed)
    }
}

/// The process's fetch engine. Cheap to share.
pub struct Engine {
    pub(crate) settings: EngineSettings,
    pub(crate) scheduler: RequestScheduler,
    pub(crate) window_budget: ByteRoom,
    pub(crate) guest_room: ByteRoom,
    pub(crate) background_room: ByteRoom,
    pub(crate) hedges: HedgeTokens,
    /// The places for reads that ask two sources at once.
    pub(crate) races: Arc<Semaphore>,
    /// The fetches that read a losing answer to its end, at once.
    pub(crate) losers: Arc<Semaphore>,
    pub(crate) providers: Providers,
    pub(crate) discovery: Mutex<Discovery>,
    pub(crate) next_flight: AtomicU64,
    pub(crate) next_broker: AtomicU64,
    /// The entry of every object that a broker reads: its flights are every broker's.
    pub(crate) contents: Contents,
    /// The spans read again after their bytes failed a check.
    pub(crate) recoveries: Recoveries,
    pub(crate) settling: Arc<Settling>,
    /// Reads the kernel would make wait, on the brokers' runtime's blocking threads.
    pub(crate) waiting_reads: BlockingLane,
    /// A warm's looks into sparse cache entries: a look queues behind no cache write, and no
    /// guest's read queues behind a look.
    pub(crate) looks: BlockingLane,
    /// The look in flight for each object, which every warm of it waits for.
    pub(crate) looking: FlightGroup<ObjectName, ()>,
    /// Cache writes after a fetch, guests' apart from background ones: a guest's read never
    /// queues behind a write.
    pub(crate) guest_writes: BlockingLane,
    pub(crate) background_writes: BlockingLane,
}

impl fmt::Debug for Engine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Engine")
            .field("scheduler", &self.scheduler)
            .field("window_budget", &self.window_budget)
            .field("hedges", &self.hedges)
            .finish_non_exhaustive()
    }
}

impl Engine {
    /// An engine with `settings`.
    pub fn new(settings: EngineSettings) -> Arc<Self> {
        let metrics = &crate::metrics::METRICS;
        metrics.window_budget(settings.window_budget);
        let write_behind = |class| metrics.scheduler_write_behind_held_bytes.with(class);
        Arc::new(Engine {
            settings,
            scheduler: RequestScheduler::new(settings.scheduler),
            window_budget: ByteRoom::counted(
                settings.window_budget,
                metrics.scheduler_window_held_bytes.with(()),
            ),
            guest_room: ByteRoom::counted(
                settings.guest_write_behind,
                write_behind(WriteBehindClass::Guest),
            ),
            background_room: ByteRoom::counted(
                settings.background_write_behind,
                write_behind(WriteBehindClass::Background),
            ),
            hedges: HedgeTokens::new(settings.hedge_quantile),
            races: Arc::new(Semaphore::new(settings.races)),
            losers: Arc::new(Semaphore::new(LOSERS)),
            providers: Providers::new(),
            discovery: Mutex::new(Discovery::new()),
            next_flight: AtomicU64::new(1),
            next_broker: AtomicU64::new(1),
            contents: Contents::default(),
            recoveries: Recoveries::default(),
            settling: Settling::new(),
            waiting_reads: BlockingLane::new(settings.waiting_read_threads),
            looks: BlockingLane::new(settings.cache_looks),
            looking: FlightGroup::new(),
            guest_writes: BlockingLane::new(settings.guest_cache_writes),
            background_writes: BlockingLane::new(settings.background_cache_writes),
        })
    }

    /// The lane of reads the kernel would make wait (the sparse cache, complete objects, a local
    /// base): a read past its permits queues as a task and holds no thread.
    pub fn waiting_reads(&self) -> &BlockingLane {
        &self.waiting_reads
    }

    /// The lane of a warm's looks into sparse cache entries the process does not hold open.
    pub fn looks(&self) -> &BlockingLane {
        &self.looks
    }

    /// The lanes of cache writes after a fetch: guests' runs, and background runs.
    pub fn cache_writes(&self) -> (&BlockingLane, &BlockingLane) {
        (&self.guest_writes, &self.background_writes)
    }

    /// The objects restores still settle, which fills wait for.
    pub fn settling(&self) -> &Arc<Settling> {
        &self.settling
    }

    /// The scheduler every broker draws from.
    pub fn scheduler(&self) -> &RequestScheduler {
        &self.scheduler
    }

    /// The discovery data every broker reads hints from.
    pub fn discovery(&self) -> &Mutex<Discovery> {
        &self.discovery
    }

    /// The provider records every pool shares.
    pub fn providers(&self) -> &Providers {
        &self.providers
    }

    /// The hedges held.
    pub fn hedges(&self) -> &HedgeTokens {
        &self.hedges
    }

    /// The window budget.
    pub fn window_budget(&self) -> &ByteRoom {
        &self.window_budget
    }

    /// The write-behind room of guests' runs.
    pub fn guest_room(&self) -> &ByteRoom {
        &self.guest_room
    }

    /// The write-behind room of background runs.
    pub fn background_room(&self) -> &ByteRoom {
        &self.background_room
    }
}

#[cfg(test)]
#[path = "engine.test.rs"]
mod tests;
