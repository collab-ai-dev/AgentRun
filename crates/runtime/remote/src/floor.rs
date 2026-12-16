//! The startup floor following the origin: every 200 ms the floor of the startup class moves
//! after the origin's times to a first byte, by the node file's window, hold and percentages
//! (`remote.floor_*`), where `remote.startup_floor_follows` is set and an origin keeps the times.
//! Every move is logged.

use std::sync::Arc;
use std::time::Duration;

use agentrun_remote_reads::{FloorChange, RemoteSource, RequestScheduler};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

/// One move of the startup floor, as it is logged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FloorMove {
    /// The floor before.
    pub from: usize,
    /// The floor after.
    pub to: usize,
    /// Whether it rose (else it was cut).
    pub raised: bool,
    /// The origin's p10 and p50 first-byte times the move read.
    pub p10: Option<Duration>,
    pub p50: Option<Duration>,
}

impl FloorMove {
    /// The move `change` made, after `p10` and `p50`.
    pub fn of(change: FloorChange, p10: Option<Duration>, p50: Option<Duration>) -> Self {
        let (from, to, raised) = match change {
            FloorChange::Raise { from, to } => (from, to, true),
            FloorChange::Cut { from, to } => (from, to, false),
        };
        FloorMove {
            from,
            to,
            raised,
            p10,
            p50,
        }
    }
}

/// Logs a move of the startup floor.
pub fn log_move(floor: FloorMove) {
    let millis = |time: Option<Duration>| time.map(|time| time.as_secs_f64() * 1000.0);
    tracing::info!(
        from = floor.from,
        to = floor.to,
        raised = floor.raised,
        p10_ms = ?millis(floor.p10),
        p50_ms = ?millis(floor.p50),
        "the startup floor followed the origin"
    );
}

/// The process's startup floor following its origin.
pub struct FloorFollow {
    origin: Arc<dyn RemoteSource>,
    scheduler: RequestScheduler,
}

impl std::fmt::Debug for FloorFollow {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FloorFollow")
            .field("scheduler", &self.scheduler)
            .finish_non_exhaustive()
    }
}

impl FloorFollow {
    /// The follow of `scheduler`'s startup floor after `origin`'s first-byte times.
    pub fn of(origin: Arc<dyn RemoteSource>, scheduler: RequestScheduler) -> Self {
        FloorFollow { origin, scheduler }
    }

    /// The origin it follows.
    pub fn origin(&self) -> &Arc<dyn RemoteSource> {
        &self.origin
    }

    /// The scheduler whose floor it moves.
    pub fn scheduler(&self) -> &RequestScheduler {
        &self.scheduler
    }

    /// Follows until `stop`, logging every move; an origin that keeps no times moves nothing.
    pub fn spawn(self, stop: CancellationToken) -> JoinHandle<()> {
        tokio::spawn(async move {
            let Some(times) = self.origin.first_byte_times() else {
                return;
            };
            tokio::select! {
                () = stop.cancelled() => {}
                () = self.scheduler.follow_origin(times, |change, p10, p50| {
                    log_move(FloorMove::of(change, p10, p50));
                }) => {}
            }
        })
    }
}

#[cfg(test)]
#[path = "floor.test.rs"]
mod tests;
