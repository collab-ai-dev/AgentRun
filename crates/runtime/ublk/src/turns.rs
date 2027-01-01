//! Turns: a device's start takes host-wide kernel locks that stops, deletions and refills also
//! take, so they make way for starts.

use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::{Condvar, Mutex};

/// At most this many devices stop at once.
pub const MAX_STOPS: u32 = 16;
/// A stop waits at most this long for its turn, then goes ahead: a device whose requests
/// nothing answers would hold its turn without end.
pub const TURN_WAIT: Duration = Duration::from_secs(5);

#[derive(Debug, Default)]
struct Turns {
    starts: u32,
    stops: u32,
    last_start: Option<Instant>,
}

/// The process's starts and stops in progress.
#[derive(Debug, Default)]
pub struct DeviceTurns {
    state: Mutex<Turns>,
    changed: Condvar,
}

impl DeviceTurns {
    /// No start and no stop.
    pub fn new() -> Arc<Self> {
        Arc::new(DeviceTurns::default())
    }

    /// A start begins; it ends when the guard drops.
    pub fn begin_start(self: &Arc<Self>) -> StartGuard {
        self.state.lock().starts += 1;
        StartGuard {
            turns: Arc::clone(self),
        }
    }

    /// Takes a stop's turn: at most [`MAX_STOPS`] at once, one at a time while a device starts,
    /// waiting at most `wait` before going ahead, which is counted and logged.
    pub fn stop_turn(self: &Arc<Self>, wait: Duration) -> StopTurn {
        let deadline = Instant::now() + wait;
        let mut state = self.state.lock();
        while !(state.stops < MAX_STOPS && (state.starts == 0 || state.stops == 0)) {
            if self.changed.wait_until(&mut state, deadline).timed_out() {
                crate::metrics::METRICS.late_stop();
                tracing::warn!(
                    stops = state.stops,
                    starts = state.starts,
                    ?wait,
                    "a stop had no turn in time and goes ahead"
                );
                break;
            }
        }
        state.stops += 1;
        StopTurn {
            turns: Arc::clone(self),
        }
    }

    /// Waits while a device starts, at most `wait`; answers whether no start runs now. A
    /// deletion and a refill's add wait so.
    pub fn wait_no_start(&self, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        let mut state = self.state.lock();
        while state.starts > 0 {
            if self.changed.wait_until(&mut state, deadline).timed_out() {
                break;
            }
        }
        state.starts == 0
    }

    /// Whether a device starts now.
    pub fn starting(&self) -> bool {
        self.state.lock().starts > 0
    }

    /// When the last start ended.
    pub fn last_start(&self) -> Option<Instant> {
        self.state.lock().last_start
    }

    /// The stops holding a turn.
    pub fn stops(&self) -> u32 {
        self.state.lock().stops
    }
}

/// A start in progress.
#[derive(Debug)]
pub struct StartGuard {
    turns: Arc<DeviceTurns>,
}

impl Drop for StartGuard {
    fn drop(&mut self) {
        let mut state = self.turns.state.lock();
        state.starts = state.starts.saturating_sub(1);
        state.last_start = Some(Instant::now());
        drop(state);
        self.turns.changed.notify_all();
    }
}

/// A stop's turn.
#[derive(Debug)]
pub struct StopTurn {
    turns: Arc<DeviceTurns>,
}

impl Drop for StopTurn {
    fn drop(&mut self) {
        let mut state = self.turns.state.lock();
        state.stops = state.stops.saturating_sub(1);
        drop(state);
        self.turns.changed.notify_all();
    }
}

#[cfg(test)]
#[path = "turns.test.rs"]
mod tests;
