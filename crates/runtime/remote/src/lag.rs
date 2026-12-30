//! How long a task waits for a worker of the background runtime. Fills, publications and the
//! records of what is durable run there: where its workers are held up, checkpoints stop becoming
//! durable while every device is served as before, and nothing else shows it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use tokio::runtime::Handle;
use tokio_util::sync::CancellationToken;

use crate::metrics::METRICS;

/// How often the runtime is looked at.
const LOOK_EVERY: Duration = Duration::from_secs(1);

#[derive(Debug, Default)]
struct Asked {
    /// When the task under way was spawned.
    since: Option<Instant>,
    /// The wait of the task before it.
    last: Duration,
}

/// The wait of an empty task for a worker of a runtime, one task at a time.
#[derive(Clone, Debug, Default)]
pub struct Lag {
    asked: Arc<Mutex<Asked>>,
}

impl Lag {
    /// Looks at `runtime` once, from another one: spawns an empty task on it unless the one
    /// before still waits. Answers the longer of the last task's wait and of the wait under way,
    /// so a runtime that runs nothing shows while it does.
    pub fn look(&self, runtime: &Handle) -> Duration {
        let mut asked = self.asked.lock();
        if let Some(since) = asked.since {
            return since.elapsed().max(asked.last);
        }
        asked.since = Some(Instant::now());
        let last = asked.last;
        drop(asked);
        let answer = Arc::clone(&self.asked);
        runtime.spawn(async move {
            let mut asked = answer.lock();
            if let Some(since) = asked.since.take() {
                asked.last = since.elapsed();
            }
        });
        last
    }
}

/// States `background`'s lag each second until `stop`. It must run on another runtime.
pub async fn watch(background: Handle, stop: CancellationToken) {
    let lag = Lag::default();
    let mut every = tokio::time::interval(LOOK_EVERY);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = every.tick() => {}
            () = stop.cancelled() => return,
        }
        let waited = lag.look(&background).as_millis();
        METRICS
            .background_lag_milliseconds
            .set(i64::try_from(waited).unwrap_or(i64::MAX));
    }
}

#[cfg(test)]
#[path = "lag.test.rs"]
mod tests;
