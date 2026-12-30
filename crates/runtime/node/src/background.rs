//! Background work: the lifecycle sweep, the agent probe, the VMM exit watch's chore threads,
//! the settling of guests still unanswered since a restart, the host memory sampler, the
//! maintenance loop of root-disk checkpoints and chain heads, the hydration of pushed startup
//! checkpoints, the build of flat memory images, and the node store's checkpointer. Each loop has
//! a fallback period; each stops at [`Background::stop`] or at the engine's halt.

use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_launch::MemoryReading;
use agentrun_node_store::CheckpointerHandle;
use agentrun_vmm_driver::Driver;
use parking_lot::{Condvar, Mutex};
use snafu::ResultExt;

use crate::engine::{Engine, GateState, Wake};
use crate::error::{IoSnafu, Result, StoreSnafu};

/// The host memory sampler's period.
pub const MEMORY_SAMPLE_PERIOD: Duration = Duration::from_secs(1);

/// The tick of the stock probe and refill.
pub const WARM_TICK: Duration = Duration::from_secs(1);

/// How often an interrupted resume that waits for the mount ledger is looked at again.
const FINISH_POLL: Duration = Duration::from_millis(100);

/// The longest the hydration loop waits before it looks at the stop again.
const HYDRATION_SLICE: Duration = Duration::from_millis(250);

/// The asks of the diagnostics drain that wait for a thread.
pub const DRAIN_QUEUE: usize = 512;

/// The tick of the publication schedule, which turns the due jobs while turns are free; a job
/// just recorded does not wait for it.
pub const PUBLICATION_TICK: Duration = Duration::from_secs(1);

/// A wake-up a loop sleeps on instead of the stopper.
trait Sleeping: std::fmt::Debug + Send + Sync {
    fn close(&self);
}

impl<K: Eq + std::hash::Hash + std::fmt::Debug + Send> Sleeping for Wake<K> {
    fn close(&self) {
        Wake::close(self);
    }
}

/// The threads of the uploads of disk versions, which sleep on the lanes, and a turn that runs is
/// told to stop; and the one that tells the cell of the versions.
struct UploadLanes<D: Driver>(Engine<D>);

impl<D: Driver> std::fmt::Debug for UploadLanes<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UploadLanes")
    }
}

impl<D: Driver + 'static> Sleeping for UploadLanes<D> {
    fn close(&self) {
        let core = &self.0.core;
        core.uploads.close(core.version_origin.as_ref());
        core.reports.close();
    }
}

#[derive(Debug, Default)]
struct Stopper {
    stopped: Mutex<bool>,
    woken: Condvar,
    sleeping: Vec<Arc<dyn Sleeping>>,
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
        for wake in &self.sleeping {
            wake.close();
        }
    }
}

/// The engine's background threads. Dropping it stops them.
#[derive(Debug)]
pub struct Background {
    stopper: Arc<Stopper>,
    threads: Vec<JoinHandle<()>>,
    checkpointer: Option<CheckpointerHandle>,
    envd: Arc<crate::envd::EnvdWatches>,
}

impl Background {
    /// Stops every loop and waits for its thread.
    pub fn stop(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        self.stopper.stop();
        self.envd.stop();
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
        let (jobs, archives) = (&self.core.jobs.wake, &self.core.archive_tasks.wake);
        let replicas = &self.core.replica_tasks.tasks.wake;
        jobs.open();
        archives.open();
        replicas.open();
        let stopper = Arc::new(Stopper {
            sleeping: vec![
                Arc::clone(jobs) as _,
                Arc::clone(archives) as _,
                Arc::clone(replicas) as _,
                Arc::new(UploadLanes(self.clone())) as _,
            ],
            ..Stopper::default()
        });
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
                engine.note_state();
            }
        })?);

        // A job is turned as it is recorded; the tick is for the jobs that wait out a failure.
        threads.push(self.spawn("engine-publish", &stopper, |engine, _| {
            let mut wait = Duration::ZERO;
            while engine.core.jobs.wake.wait(wait).is_some() {
                let turned = engine.publish_due();
                if turned > 0 {
                    tracing::debug!(turned, "publication jobs turned");
                }
                wait = PUBLICATION_TICK;
            }
        })?);
        threads.push(self.spawn("engine-archives", &stopper, |engine, _| {
            engine.serve_archives();
        })?);

        threads.push(
            self.spawn("engine-diagnostics", &stopper, |engine, stopper| {
                engine.run_diagnostics_drain(&stopper);
            })?,
        );

        threads.push(self.spawn("engine-replicas", &stopper, |engine, _| {
            engine.serve_replicas();
        })?);

        // The uploads of disk versions, on a node that has an origin for them: threads of their
        // own, since the first one of a full disk would hold up every other job of a loop.
        if self.core.version_cell.available() {
            self.core.uploads.open();
            let left = self.queue_left_uploads();
            if left > 0 {
                tracing::info!(
                    left,
                    "disk versions wait for the origin since before this start"
                );
            }
            const NAMES: [&str; crate::versions::LANES] = [
                "version-upload-0",
                "version-upload-1",
                "version-upload-2",
                "version-upload-3",
            ];
            for name in NAMES {
                threads.push(self.spawn(name, &stopper, |engine, _| {
                    engine.serve_version_uploads();
                })?);
            }
        }

        if self.core.version_index.available() {
            self.core.reports.open();
            threads.push(self.spawn("version-index", &stopper, |engine, _| {
                engine.serve_version_index();
            })?);
        }

        // The maintenance loop: the export of due root-disk checkpoints, compaction, the
        // publication of chain heads through the remote process where it runs.
        let maintenance_period = settings.rootfs.maintenance_interval;
        let remote_socket = settings.run_dir.join("remote.sock");
        threads.push(
            self.spawn("engine-maintenance", &stopper, move |engine, stopper| {
                let remote = crate::subsystems::RemoteChannel::new(remote_socket.clone());
                while !stopper.wait(maintenance_period) {
                    let heads: Option<&dyn crate::entry::HeadStore> =
                        remote_socket.exists().then_some(&remote);
                    let report = engine.maintain(heads);
                    if report != crate::entry::MaintenanceReport::default() {
                        tracing::debug!(?report, "a maintenance pass ended");
                    }
                }
            })?,
        );

        // The hydration of the pushed startup checkpoints laid out here: a pass at each wake, or
        // at the tick, and the store's sweep to its budget each minute; the wait is cut in
        // slices so a stop ends it.
        threads.push(self.spawn("engine-hydration", &stopper, |engine, stopper| {
            let mut swept = Instant::now();
            while !stopper.stopped() {
                let began = Instant::now();
                let report = engine.hydrate();
                if report.started > 0 || report.cancelled > 0 {
                    tracing::debug!(?report, "a hydration pass ended");
                }
                if swept.elapsed() >= crate::hydrated::SWEEP_EVERY {
                    swept = Instant::now();
                    let _ = engine.sweep_hydration();
                }
                let until = Instant::now() + crate::entry::HYDRATION_TICK;
                while Instant::now() < until
                    && !stopper.stopped()
                    && !engine.wait_hydration(HYDRATION_SLICE)
                {}
                // While starts are hot, the sandboxes that start meanwhile gather for one pass.
                let spacing = engine.hydration_spacing(began, Instant::now());
                if !spacing.is_zero() && stopper.wait(spacing) {
                    break;
                }
            }
        })?);

        threads.push(self.spawn("engine-networks", &stopper, |engine, stopper| {
            while !stopper.wait(crate::entry::network_mend::EVERY) {
                engine.close_revoked_networks();
                let dropped = engine.sweep_policies();
                if dropped > 0 {
                    tracing::info!(dropped, "the policy objects nothing names are gone");
                }
                let mended = engine.mend_networks();
                if mended > 0 {
                    tracing::info!(
                        mended,
                        "the networks of running sandboxes are as they should be again"
                    );
                }
            }
        })?);

        // The build of flat memory images, one decode at a time, the most wanted first; then the
        // settling of served disks, one lay-out at a time.
        threads.push(self.spawn("engine-flat", &stopper, |engine, stopper| {
            while !stopper.wait(crate::entry::FLAT_BUILD_TICK) {
                let report = engine.build_flat(&|| stopper.stopped());
                if report != crate::entry::FlatBuildReport::default() {
                    tracing::debug!(?report, "a flat memory build pass ended");
                }
                let settled = engine.settle_disks(&|| stopper.stopped());
                if settled.laid > 0 || settled.failed > 0 {
                    tracing::debug!(?settled, "a served disk settle pass ended");
                }
            }
        })?);

        // The VMM exits are taken by `launch_release_workers` threads: a burst's exits each wait
        // for the lock of a sandbox whose kill still commits, so two were too few.
        for index in 0..self.core.settings.launch_release_workers.max(1) {
            threads.push(self.spawn(
                if index == 0 {
                    "engine-chore-0"
                } else {
                    "engine-chore"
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

        // The SDK daemons: a few workers attach their watches and replace the ones that ended,
        // so a guest that does not answer holds one of them.
        self.core.envd.start();
        for index in 0..crate::envd::WORKERS {
            threads.push(self.spawn(
                if index == 0 {
                    "engine-envd-0"
                } else {
                    "engine-envd"
                },
                &stopper,
                |engine, stopper| {
                    while !stopper.stopped() && engine.is_alive() {
                        engine.serve_envd(Duration::from_millis(500));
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

        // The resumes a restart interrupted, until none is left. No stop waits for it: a provider
        // or a worker may take its whole bound to answer, and what is not finished the next
        // start finds again.
        drop(self.spawn("engine-finish", &stopper, |engine, stopper| {
            while engine.is_alive() && !engine.resumes_finished() {
                engine.finish_resumes();
                if stopper.wait(FINISH_POLL) {
                    return;
                }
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
            envd: Arc::clone(&self.core.envd),
        })
    }

    /// The drain of the guests that asked for diagnostics: every drain period it lists them
    /// and spreads their asks over the period from a random offset, each ask a task of a pool of
    /// `drain_threads`, at most [`DRAIN_QUEUE`] waiting; an ask that finds the queue full is
    /// skipped until the next period.
    fn run_diagnostics_drain(&self, stopper: &Stopper) {
        let settings = &self.core.settings.diagnostics;
        let period = settings.drain_period.max(Duration::from_millis(100));
        let (queue, received) =
            std::sync::mpsc::sync_channel::<crate::entry::diagnostics::DrainTarget>(DRAIN_QUEUE);
        let received = Arc::new(Mutex::new(received));
        let mut workers = Vec::new();
        for _ in 0..settings.drain_threads.max(1) {
            let engine = self.clone();
            let received = Arc::clone(&received);
            let worker = std::thread::Builder::new()
                .name("engine-drain".to_owned())
                .spawn(move || {
                    loop {
                        let next = received.lock().recv();
                        let Ok(target) = next else {
                            return;
                        };
                        if let Err(error) = engine.drain_one(&target) {
                            tracing::debug!(%error, "a drain of a guest's diagnostics failed");
                        }
                    }
                });
            match worker {
                Ok(worker) => workers.push(worker),
                Err(error) => tracing::warn!(%error, "a diagnostics drain thread did not start"),
            }
        }
        'periods: loop {
            let targets = self.diagnostics_targets();
            if targets.is_empty() {
                if stopper.wait(period) {
                    break;
                }
                continue;
            }
            let count = u32::try_from(targets.len()).unwrap_or(u32::MAX);
            let slot = (period / count).max(Duration::from_millis(1));
            let random = crate::engine::random_bytes::<8>().map_or(0, u64::from_le_bytes);
            let offset = Duration::from_nanos(
                random % u64::try_from(slot.as_nanos()).unwrap_or(u64::MAX).max(1),
            );
            if stopper.wait(offset) {
                break;
            }
            for (index, target) in targets.into_iter().enumerate() {
                if index > 0 && stopper.wait(slot) {
                    break 'periods;
                }
                if queue.try_send(target).is_err() {
                    tracing::debug!("the diagnostics drain's queue is full: an ask waits a period");
                }
            }
            if stopper.wait(slot.saturating_sub(offset)) {
                break;
            }
        }
        drop(queue);
        for worker in workers {
            let _ = worker.join();
        }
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
