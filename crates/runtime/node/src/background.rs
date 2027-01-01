//! Background work: the lifecycle sweep, the measurement of the disks, the agent probe, the VMM
//! exit watch's chore threads, the settling of guests still unanswered since a restart, the host
//! memory sampler, the maintenance loop of root-disk checkpoints and chain heads, the hydration of
//! pushed startup checkpoints, the owed memory encodes, the build of flat memory images, and the
//! node store's checkpointer.
//! Each loop has a fallback period; each stops at [`Background::stop`] or at the engine's halt, and
//! none ends by a turn that panics.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use agentrun_launch::MemoryReading;
use agentrun_node_store::CheckpointerHandle;
use agentrun_vmm_driver::Driver;
use parking_lot::{Condvar, Mutex};
use snafu::ResultExt;

use crate::engine::{Engine, Wake};
use crate::entry::probe::Pace;
use crate::entry::warm::WarmProbeReport;
use crate::error::{IoSnafu, Result, StoreSnafu};
use crate::metrics::{BackgroundLoop, METRICS};

/// The host memory sampler's period.
pub const MEMORY_SAMPLE_PERIOD: Duration = Duration::from_secs(1);

/// The tick of both probes and of the stock's refill.
pub const PROBE_TICK: Duration = Duration::from_secs(1);

/// How long a loop whose turn panicked waits before its next one.
const PANIC_PAUSE: Duration = Duration::from_secs(1);

/// How often an interrupted operation that waits for the mount ledger is looked at again.
const FINISH_POLL: Duration = Duration::from_millis(100);

/// How often the sandboxes gated since a restart are looked through for those that are due.
const SETTLE_POLL: Duration = Duration::from_secs(1);
/// The longest one pass over them waits for its guests: as long as one ask, and a little.
const SETTLE_PASS: Duration = Duration::from_secs(6);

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

/// The lifecycle sweep, the loop of the decodes and lay-outs, and that of the owed memory encodes:
/// each sleeps on its own wake-up.
struct Sweeps<D: Driver>(Engine<D>);

impl<D: Driver> std::fmt::Debug for Sweeps<D> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Sweeps")
    }
}

impl<D: Driver + 'static> Sleeping for Sweeps<D> {
    fn close(&self) {
        self.0.core.sweeps.close();
        self.0.core.flats.close();
        self.0.core.encodes_owed.close();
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

/// The host memory's stall signal: the share of the last 10 s in which some task waited for
/// memory. A node whose guests' images fill the page cache reclaims long before the memory that
/// counts as available runs out.
const MEMORY_STALL: &str = "/proc/pressure/memory";

/// The stall of a `/proc/pressure/memory` text, in hundredths of a percent: `avg10` of its `some`
/// line.
pub fn parse_memory_stall(text: &str) -> Option<u32> {
    let some = text.lines().find_map(|line| line.strip_prefix("some "))?;
    let share = some
        .split_whitespace()
        .find_map(|field| field.strip_prefix("avg10="))?;
    let (whole, hundredths) = share.split_once('.')?;
    let whole: u32 = whole.parse().ok()?;
    let hundredths: u32 = (hundredths.len() == 2).then(|| hundredths.parse().ok())??;
    whole.checked_mul(100)?.checked_add(hundredths)
}

/// Reads the host's memory with its stall. A kernel without the stall signal, and a read of it
/// that fails, keeps the stall of `last`.
pub fn read_host_memory(last: Option<&MemoryReading>) -> Option<MemoryReading> {
    let mut reading = parse_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?)?;
    reading.stall_centipercent = std::fs::read_to_string(MEMORY_STALL)
        .ok()
        .as_deref()
        .and_then(parse_memory_stall)
        .unwrap_or_else(|| last.map_or(0, |last| last.stall_centipercent));
    Some(reading)
}

impl<D: Driver + 'static> Engine<D> {
    /// Starts the background loops.
    pub fn start_background(&self) -> Result<Background> {
        let (jobs, archives) = (&self.core.jobs.wake, &self.core.archive_tasks.wake);
        let (replicas, sweeps) = (&self.core.replica_tasks.tasks.wake, &self.core.sweeps);
        sweeps.open();
        self.core.flats.open();
        self.core.encodes_owed.open();
        jobs.open();
        archives.open();
        replicas.open();
        let stopper = Arc::new(Stopper {
            sleeping: vec![
                Arc::clone(jobs) as _,
                Arc::clone(archives) as _,
                Arc::clone(replicas) as _,
                Arc::new(UploadLanes(self.clone())) as _,
                Arc::new(Sweeps(self.clone())) as _,
            ],
            ..Stopper::default()
        });
        let mut threads = Vec::new();
        let settings = &self.core.settings;

        let sweep_period = settings.sweep_interval;
        threads.push(self.spawn(
            BackgroundLoop::Sweep,
            "engine-sweep",
            &stopper,
            move |engine, _| {
                while engine.core.sweeps.wait(sweep_period).is_some() {
                    let report = engine.sweep_pass(false);
                    tracing::debug!(?report, "a sweep ended");
                }
                engine.core.own_tasks.stop();
            },
        )?);

        // On a thread of its own: a sweep that ends many sandboxes takes long, and the disk may
        // fill meanwhile.
        let measure_period = settings.disk_measure_period;
        threads.push(self.spawn(
            BackgroundLoop::Disk,
            "engine-disk",
            &stopper,
            move |engine, stopper| {
                loop {
                    engine.measure_disk();
                    if stopper.wait(measure_period) {
                        break;
                    }
                }
            },
        )?);

        let probe_period = settings.agent_probe_period.max(PROBE_TICK);
        threads.push(self.spawn(
            BackgroundLoop::Probe,
            "engine-probe",
            &stopper,
            move |engine, stopper| {
                let mut pace = Pace::default();
                while !stopper.wait(PROBE_TICK) {
                    let due = pace.due(engine.probed_guests(), PROBE_TICK, probe_period);
                    if due > 0 {
                        pace.asked(engine.probe_agents(due), probe_period);
                    }
                }
            },
        )?);

        // Silent stock slows its own rounds and never stacks them, and stops no refill: what a
        // round had no time for is owed to the next.
        let warm_period = settings.warm_probe_period.max(PROBE_TICK);
        threads.push(self.spawn(
            BackgroundLoop::Warm,
            "engine-warm",
            &stopper,
            move |engine, stopper| {
                let mut pace = Pace::default();
                while !stopper.wait(PROBE_TICK) {
                    let due = pace.due(engine.core.stock.idle(), PROBE_TICK, warm_period);
                    let until = Instant::now() + PROBE_TICK;
                    let report = engine.probe_warm(due, until);
                    if report != WarmProbeReport::default() {
                        pace.asked(report.asked, warm_period);
                        tracing::debug!(?report, "a stock probe round ended");
                    }
                    engine.note_state();
                }
            },
        )?);

        // The node's own profiles, whose builds each take as long as a create.
        threads.push(self.spawn(
            BackgroundLoop::Refill,
            "engine-refill",
            &stopper,
            |engine, stopper| {
                while !stopper.wait(PROBE_TICK) {
                    for built in engine.refill_warm() {
                        if let Err(error) = built {
                            tracing::debug!(%error, "a refill of stock stopped");
                        }
                    }
                }
            },
        )?);

        // A job is turned as it is recorded; the tick is for the jobs that wait out a failure.
        threads.push(self.spawn(
            BackgroundLoop::Publish,
            "engine-publish",
            &stopper,
            |engine, _| {
                let mut wait = Duration::ZERO;
                while engine.core.jobs.wake.wait(wait).is_some() {
                    let turned = engine.publish_due();
                    if turned > 0 {
                        tracing::debug!(turned, "publication jobs turned");
                    }
                    wait = PUBLICATION_TICK;
                }
            },
        )?);
        threads.push(self.spawn(
            BackgroundLoop::Archives,
            "engine-archives",
            &stopper,
            |engine, _| {
                engine.serve_archives();
            },
        )?);

        threads.push(self.spawn(
            BackgroundLoop::Diagnostics,
            "engine-diagnostics",
            &stopper,
            |engine, stopper| {
                engine.run_diagnostics_drain(&stopper);
            },
        )?);

        threads.push(self.spawn(
            BackgroundLoop::Replicas,
            "engine-replicas",
            &stopper,
            |engine, _| {
                engine.serve_replicas();
            },
        )?);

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
                threads.push(self.spawn(
                    BackgroundLoop::VersionUpload,
                    name,
                    &stopper,
                    |engine, _| {
                        engine.serve_version_uploads();
                    },
                )?);
            }
        }

        if self.core.version_index.available() {
            self.core.reports.open();
            threads.push(self.spawn(
                BackgroundLoop::VersionIndex,
                "version-index",
                &stopper,
                |engine, _| {
                    engine.serve_version_index();
                },
            )?);
        }

        // The maintenance loop: the export of due root-disk checkpoints, compaction, the
        // publication of chain heads through the remote process where it runs.
        let maintenance_period = settings.rootfs.maintenance_interval;
        let remote_socket = settings.run_dir.join("remote.sock");
        threads.push(self.spawn(
            BackgroundLoop::Maintenance,
            "engine-maintenance",
            &stopper,
            move |engine, stopper| {
                let remote = crate::subsystems::RemoteChannel::new(remote_socket.clone());
                while !stopper.wait(maintenance_period) {
                    let heads: Option<&dyn crate::entry::HeadStore> =
                        remote_socket.exists().then_some(&remote);
                    let report = engine.maintain(heads);
                    if report != crate::entry::MaintenanceReport::default() {
                        tracing::debug!(?report, "a maintenance pass ended");
                    }
                }
            },
        )?);

        // The hydration of the pushed startup checkpoints laid out here: a pass at each wake, or
        // at the tick, and the store's sweep to its budget each minute; the wait is cut in
        // slices so a stop ends it.
        threads.push(self.spawn(
            BackgroundLoop::Hydration,
            "engine-hydration",
            &stopper,
            |engine, stopper| {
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
            },
        )?);

        threads.push(self.spawn(
            BackgroundLoop::Networks,
            "engine-networks",
            &stopper,
            |engine, stopper| {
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
            },
        )?);

        // The encodes of memory that nobody came for. The first pass is the start's.
        threads.push(self.spawn(
            BackgroundLoop::Encodes,
            "engine-encodes",
            &stopper,
            |engine, stopper| {
                let mut wait = Duration::ZERO;
                while engine.core.encodes_owed.wait(wait).is_some() {
                    let pass = engine.settle_owed_encodes(&|| stopper.stopped());
                    if pass.settled > 0 || pass.failed > 0 {
                        tracing::info!(?pass, "a pass over the owed memory encodes ended");
                    }
                    let tick = crate::entry::owed_encodes::OWED_ENCODES_TICK;
                    wait = pass.next.map_or(tick, |next| next.min(tick));
                }
            },
        )?);

        // The build of flat memory images, one decode at a time, the most wanted first; then the
        // settling of served disks, one lay-out at a time. A pass that made something is followed
        // by the next at once, and the end of a fill wakes the loop: the tick is for what waits for
        // room, for a retry's time or for a use.
        threads.push(self.spawn(
            BackgroundLoop::Flat,
            "engine-flat",
            &stopper,
            |engine, stopper| {
                let mut wait = crate::entry::FLAT_BUILD_TICK;
                while engine.core.flats.wait(wait).is_some() {
                    let report = engine.build_flat(&|| stopper.stopped());
                    if report != crate::entry::FlatBuildReport::default() {
                        tracing::debug!(?report, "a flat memory build pass ended");
                    }
                    let settled = engine.settle_disks(&|| stopper.stopped());
                    if settled.laid > 0 || settled.failed > 0 {
                        tracing::debug!(?settled, "a served disk settle pass ended");
                    }
                    wait = if report.built > 0 || settled.laid > 0 {
                        Duration::ZERO
                    } else {
                        crate::entry::FLAT_BUILD_TICK
                    };
                }
            },
        )?);

        // The VMM exits are taken by `launch_release_workers` threads: each release takes down
        // what a start laid out, and a burst's kills all exit at once.
        for index in 0..self.core.settings.launch_release_workers.max(1) {
            threads.push(self.spawn(
                BackgroundLoop::Chore,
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

        // Whether an exit was a death is asked under its sandbox's lock, which an operation may
        // hold for seconds: threads of their own wait for it.
        for name in ["engine-death-0", "engine-death"] {
            threads.push(self.spawn(
                BackgroundLoop::Death,
                name,
                &stopper,
                |engine, stopper| {
                    while !stopper.stopped() && engine.is_alive() {
                        engine.record_deaths(Instant::now());
                        engine.judge_next(Duration::from_millis(500));
                    }
                },
            )?);
        }

        // The SDK daemons: a few workers attach their watches and replace the ones that ended,
        // so a guest that does not answer holds one of them.
        self.core.envd.start();
        for index in 0..crate::envd::WORKERS {
            threads.push(self.spawn(
                BackgroundLoop::Envd,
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

        // The sandboxes that a restart could not judge, and the guests that have not answered
        // since: each when it is due on its own clock.
        threads.push(self.spawn(
            BackgroundLoop::Settle,
            "engine-settle",
            &stopper,
            |engine, stopper| {
                while !stopper.wait(SETTLE_POLL) {
                    engine.recover_unheld();
                    engine.settle_pass(Instant::now() + SETTLE_PASS);
                    engine.note_gated();
                }
            },
        )?);

        // The operations a restart interrupted, until none is left. No stop waits for it: a provider
        // or a worker may take its whole bound to answer, and what is not finished the next
        // start finds again.
        drop(self.spawn(
            BackgroundLoop::Finish,
            "engine-finish",
            &stopper,
            |engine, stopper| {
                while engine.is_alive() && !engine.resumes_finished() {
                    engine.finish_resumes();
                    if stopper.wait(FINISH_POLL) {
                        return;
                    }
                }
            },
        )?);

        #[cfg(target_os = "linux")]
        threads.push(self.spawn(BackgroundLoop::Meminfo, "engine-meminfo", &stopper, |engine, stopper| {
            if !std::path::Path::new(MEMORY_STALL).exists() {
                tracing::warn!(
                    "the kernel tells no memory stall ({MEMORY_STALL}): only the used share tells this host's memory pressure"
                );
            }
            let mut last = None;
            let mut cpus = crate::host_cpu::CpuAverage::default();
            while !stopper.wait(MEMORY_SAMPLE_PERIOD) {
                if let Some(reading) = crate::host_cpu::read_host_cpu(&mut cpus) {
                    engine.record_cpu(reading);
                }
                if let Some(reading) = read_host_memory(last.as_ref()) {
                    engine.record_memory(&reading);
                    last = Some(reading);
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
                        let drained =
                            guarded(BackgroundLoop::Diagnostics, || engine.drain_one(&target));
                        if let Some(Err(error)) = drained {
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

    /// Starts the thread of a loop. A turn that panics ends no loop: it is logged and counted, and
    /// after a pause the loop begins again with its next turn.
    fn spawn(
        &self,
        which: BackgroundLoop,
        name: &'static str,
        stopper: &Arc<Stopper>,
        body: impl Fn(Engine<D>, Arc<Stopper>) + Send + 'static,
    ) -> Result<JoinHandle<()>> {
        let engine = self.clone();
        let stopper = Arc::clone(stopper);
        std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                while guarded(which, || body(engine.clone(), Arc::clone(&stopper))).is_none() {
                    if stopper.wait(PANIC_PAUSE) {
                        return;
                    }
                }
            })
            .context(IoSnafu {
                what: "start a background thread",
                path: std::path::PathBuf::from(name),
            })
    }
}

/// Runs one piece of a loop; none where it panicked, which is logged and counted.
pub(crate) fn guarded<T>(which: BackgroundLoop, turn: impl FnOnce() -> T) -> Option<T> {
    match catch_unwind(AssertUnwindSafe(turn)) {
        Ok(done) => Some(done),
        Err(panic) => {
            METRICS.background_panics_total.with(which).inc();
            tracing::error!(
                turn = ?which,
                panic = agentrun_vmm_driver::stock::text_of(panic.as_ref()),
                "a background turn panicked; its loop goes on"
            );
            None
        }
    }
}

#[cfg(test)]
#[path = "background.test.rs"]
mod tests;
