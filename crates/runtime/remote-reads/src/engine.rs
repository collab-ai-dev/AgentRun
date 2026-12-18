//! What every broker of a process shares: the scheduler, the byte rooms, the hedge tokens, the
//! provider records and the discovery data.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

use parking_lot::Mutex;

use crate::budget::ByteRoom;
use crate::discovery::Discovery;
use crate::metrics::WriteBehindClass;
use crate::provider::Providers;
use crate::scheduler::{RequestScheduler, SchedulerSettings};
use crate::settling::Settling;

/// The default window budget.
pub const WINDOW_BUDGET: u64 = 512 << 20;
/// The default write-behind room of guests' runs.
pub const GUEST_WRITE_BEHIND: u64 = 256 << 20;
/// The default write-behind room of background runs.
pub const BACKGROUND_WRITE_BEHIND: u64 = 128 << 20;
/// Hedges the engine holds at most, in hundredths.
const HEDGES_MAX: u32 = 800;

/// The engine's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EngineSettings {
    pub scheduler: SchedulerSettings,
    pub window_budget: u64,
    pub guest_write_behind: u64,
    pub background_write_behind: u64,
    /// The quantile of an origin's first-byte times a silent guest read hedges at.
    pub hedge_quantile: f64,
}

impl Default for EngineSettings {
    fn default() -> Self {
        EngineSettings {
            scheduler: SchedulerSettings::default(),
            window_budget: WINDOW_BUDGET,
            guest_write_behind: GUEST_WRITE_BEHIND,
            background_write_behind: BACKGROUND_WRITE_BEHIND,
            hedge_quantile: 0.95,
        }
    }
}

/// Hedges: each guest-blocking read with one source earns `1 − quantile` of one; at most eight
/// are held.
#[derive(Debug)]
pub struct HedgeTokens {
    hundredths: AtomicU32,
    earned: u32,
}

impl HedgeTokens {
    /// No hedge held; each read earns `1 − quantile`.
    pub fn new(quantile: f64) -> Self {
        let earned = ((1.0 - quantile.clamp(0.0, 1.0)) * 100.0).round() as u32;
        HedgeTokens {
            hundredths: AtomicU32::new(0),
            earned,
        }
    }

    /// A guest-blocking read earns its share.
    pub fn earn(&self) {
        let earned = self.earned;
        let _ = self
            .hundredths
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |held| {
                (held < HEDGES_MAX).then(|| (held + earned).min(HEDGES_MAX))
            });
    }

    /// Spends one hedge if one is held.
    pub fn try_spend(&self) -> bool {
        self.hundredths
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |held| {
                held.checked_sub(100)
            })
            .is_ok()
    }

    /// Hedges held, in hundredths.
    pub fn held(&self) -> u32 {
        self.hundredths.load(Ordering::Relaxed)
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
    pub(crate) providers: Providers,
    pub(crate) discovery: Mutex<Discovery>,
    pub(crate) next_flight: AtomicU64,
    pub(crate) settling: Arc<Settling>,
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
            providers: Providers::new(),
            discovery: Mutex::new(Discovery::new()),
            next_flight: AtomicU64::new(1),
            settling: Settling::new(),
        })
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
