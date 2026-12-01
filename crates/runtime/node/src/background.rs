//! Background work: the lifecycle sweep, the agent probe, the VMM exit watch's chore threads,
//! the settling of guests still unanswered since a restart, the host memory sampler and the
//! node store's checkpointer. Each loop has a fallback period; each stops at [`Background::stop`]
//! or at the engine's halt.

use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_launch::MemoryReading;
use agentrun_node_store::CheckpointerHandle;
use agentrun_vmm_driver::Driver;
use parking_lot::{Condvar, Mutex};
use snafu::ResultExt;

use crate::engine::{Engine, GateState};
use crate::error::{IoSnafu, Result, StoreSnafu};

/// The chore threads that take the VMM exits.
pub const CHORE_THREADS: usize = 2;

/// The host memory sampler's period.
pub const MEMORY_SAMPLE_PERIOD: Duration = Duration::from_secs(1);

/// The tick of the stock probe and refill.
pub const WARM_TICK: Duration = Duration::from_secs(1);

/// The tick of the publication schedule: each tick turns the due jobs while turns are free.
pub const PUBLICATION_TICK: Duration = Duration::from_secs(1);

#[derive(Debug, Default)]
struct Stopper {
    stopped: Mutex<bool>,
    woken: Condvar,
}

impl Stopper {
    /// Waits up to `wait`; answers whether the loops stop.
    fn wait(&self, wait: Duration) -> bool {
        let until = Instant::now() + wait;
        let mut stopped = self.stopped.lock();
        while !*stopped {
            if self.woken.wait_until(&mut stopped, until).timed_out() {
                break;
            }
        }
        *stopped
    }

    fn stopped(&self) -> bool {
        *self.stopped.lock()
    }

    fn stop(&self) {
        *self.stopped.lock() = true;
        self.woken.notify_all();
    }
}

/// The engine's background threads. Dropping it stops them.
#[derive(Debug)]
pub struct Background {
    stopper: Arc<Stopper>,
    threads: Vec<JoinHandle<()>>,
    checkpointer: Option<CheckpointerHandle>,
}

impl Background {
    /// Stops every loop and waits for its thread.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stopper.stop();
        for thread in self.threads.drain(..) {
            if thread.join().is_err() {
                tracing::error!("a background thread panicked");
            }
        }
        self.checkpointer.take();
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// The reading of a `/proc/meminfo` text: `MemTotal` and `MemAvailable`.
pub fn parse_meminfo(text: &str) -> Option<MemoryReading> {
    let field = |name: &str| -> Option<u64> {
        text.lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|rest| rest.trim_start_matches(':').split_whitespace().next())
            .and_then(|kib| kib.parse::<u64>().ok())
            .map(|kib| kib.saturating_mul(1_024))
    };
    Some(MemoryReading {
        total_bytes: field("MemTotal")?,
        available_bytes: field("MemAvailable")?,
        stall_centipercent: 0,
    })
}

impl<D: Driver + 'static> Engine<D> {
    /// Starts the background loops.
    pub fn start_background(&self) -> Result<Background> {
        let stopper = Arc::new(Stopper::default());
        let mut threads = Vec::new();
        let settings = &self.core.settings;

        let sweep_period = settings.sweep_interval;
        threads.push(
            self.spawn("engine-sweep", &stopper, move |engine, stopper| {
                while !stopper.wait(sweep_period) {
                    let report = engine.sweep();
                    tracing::debug!(?report, "a sweep ended");
                }
            })?,
        );

        let probe_period = settings.agent_probe_period;
        threads.push(
            self.spawn("engine-probe", &stopper, move |engine, stopper| {
                while !stopper.wait(probe_period) {
                    engine.probe_agents();
                }
            })?,
        );

        // The stock probe paces itself: a 1 s tick asks ceil(population x tick / period)
        // guests of stock, so silent guests slow the rounds and never stack them; the refill of
        // the node's own profiles follows each tick.
        let warm_period = settings.warm_probe_period.max(WARM_TICK);
        threads.push(self.spawn("engine-warm", &stopper, move |engine, stopper| {
            while !stopper.wait(WARM_TICK) {
                let population = engine.core.stock.list().len();
                let most = (population as u128 * WARM_TICK.as_millis())
                    .div_ceil(warm_period.as_millis().max(1));
                let most = usize::try_from(most).unwrap_or(usize::MAX);
                if most > 0 {
                    let report = engine.probe_warm(most);
                    tracing::debug!(?report, "a stock probe round ended");
                }
                for built in engine.refill_warm() {
                    if let Err(error) = built {
                        tracing::debug!(%error, "a refill of stock stopped");
                    }
                }
            }
        })?);

        threads.push(self.spawn("engine-publish", &stopper, |engine, stopper| {
            while !stopper.wait(PUBLICATION_TICK) {
                let turned = engine.publish_due();
                if turned > 0 {
                    tracing::debug!(turned, "publication jobs turned");
                }
                let archives = engine.run_archives();
                if archives != crate::entry::ArchiveReport::default() {
                    tracing::debug!(?archives, "an archive pass ended");
                }
            }
        })?);

        for index in 0..CHORE_THREADS {
            threads.push(self.spawn(
                if index == 0 {
                    "engine-chore-0"
                } else {
                    "engine-chore-1"
                },
                &stopper,
                |engine, stopper| {
                    while !stopper.stopped() && engine.is_alive() {
                        if let Some(exit) = engine.core.chores.next(Duration::from_millis(500)) {
                            engine.handle_exit(exit);
                        }
                    }
                },
            )?);
        }

        threads.push(self.spawn("engine-settle", &stopper, |engine, stopper| {
            let mut wait = Duration::from_secs(1);
            while !stopper.wait(wait) {
                let unsettled = engine
                    .core
                    .gate
                    .gated()
                    .iter()
                    .any(|(_, state)| *state == GateState::Unsettled);
                if !unsettled {
                    wait = Duration::from_secs(1);
                    continue;
                }
                let report = engine.settle_pass(Instant::now() + Duration::from_secs(5));
                wait = if report.unanswered == 0 {
                    Duration::from_secs(1)
                } else {
                    (wait * 2).min(Duration::from_secs(300))
                };
            }
        })?);

        #[cfg(target_os = "linux")]
        threads.push(self.spawn("engine-meminfo", &stopper, |engine, stopper| {
            while !stopper.wait(MEMORY_SAMPLE_PERIOD) {
                if let Some(reading) = std::fs::read_to_string("/proc/meminfo")
                    .ok()
                    .as_deref()
                    .and_then(parse_meminfo)
                {
                    engine.record_memory(&reading);
                }
            }
        })?);

        let checkpointer = self.core.store.spawn_checkpointer().context(StoreSnafu)?;
        Ok(Background {
            stopper,
            threads,
            checkpointer: Some(checkpointer),
        })
    }

    fn spawn(
        &self,
        name: &'static str,
        stopper: &Arc<Stopper>,
        body: impl FnOnce(Engine<D>, Arc<Stopper>) + Send + 'static,
    ) -> Result<JoinHandle<()>> {
        let engine = self.clone();
        let stopper = Arc::clone(stopper);
        std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || body(engine, stopper))
            .context(IoSnafu {
                what: "start a background thread",
                path: std::path::PathBuf::from(name),
            })
    }
}

#[cfg(test)]
#[path = "background.test.rs"]
mod tests;
