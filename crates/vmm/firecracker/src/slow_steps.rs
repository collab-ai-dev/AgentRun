//! Slow restore steps: the lending of a layered memory and the snapshot load are watched. Each
//! step registers a watch and drops it when it answers or fails; one thread, started with the
//! first step, sleeps until the earliest deadline, 500 ms after a step began. A step still present
//! then is read once, where the last 60 s held fewer than 16 reads: the VMM's threads' states and
//! stacks, the leaf's `cpu.stat` and `memory.events`, the host's pressure and the end of the VMM's
//! log, in one warning that names the VM and the step; past 16 reads in the window a late step is
//! only counted. A step that answers in time costs one registration and one removal under one lock.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use agentrun_metrics::{Collection, Counter, LabelSet};
use agentrun_vmm_driver::spawn::SpawnDiagnostics;
use parking_lot::{Condvar, Mutex};

/// How long a step runs before it is late.
pub const LATE_AFTER: Duration = Duration::from_millis(500);
/// The window of reads.
pub const READ_WINDOW: Duration = Duration::from_secs(60);
/// The most late steps read in the window.
pub const READS_PER_WINDOW: usize = 16;
/// How long the thread sleeps with nothing watched before it checks its owner still lives.
const IDLE_WAIT: Duration = Duration::from_secs(1);

/// A watched step of a restore.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub enum Step {
    /// The open of a layered memory's run table and layers and the request that lends them.
    MemoryLayers,
    /// The snapshot load.
    SnapshotLoad,
}

/// Whether a late step was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "result")]
pub enum StepRead {
    Read,
    Unread,
}

/// The labels of a late step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
pub struct SlowStepLabels {
    pub step: Step,
    pub result: StepRead,
}

/// The Firecracker driver's families; the node registers [`METRICS`] in its registry.
#[derive(Collection)]
#[metrics(prefix = "agentrun_vmm_")]
pub struct FirecrackerMetrics {
    /// Restore steps still running 500 ms after they began, by step and whether they were read.
    pub slow_restore_steps_total: Counter<SlowStepLabels, { SlowStepLabels::CARDINALITY }>,
}

impl std::fmt::Debug for FirecrackerMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FirecrackerMetrics").finish_non_exhaustive()
    }
}

/// The driver's metrics.
pub static METRICS: FirecrackerMetrics = FirecrackerMetrics::new();

/// What a late step's read names.
#[derive(Clone, Debug)]
pub struct StepSubject {
    pub backend_id: String,
    pub pid: u32,
    pub leaf: PathBuf,
    pub log: PathBuf,
}

#[derive(Debug)]
struct Watched {
    step: Step,
    started: Instant,
    subject: StepSubject,
}

#[derive(Debug, Default)]
struct Steps {
    next: u64,
    active: BTreeMap<u64, Watched>,
    reads: VecDeque<Instant>,
    thread: bool,
}

#[derive(Debug, Default)]
struct Inner {
    steps: Mutex<Steps>,
    changed: Condvar,
}

/// The watches of a driver's restore steps.
#[derive(Debug, Default)]
pub struct SlowSteps {
    inner: Arc<Inner>,
}

/// A step's watch: dropping it ends the watch.
#[derive(Debug)]
pub struct StepWatch<'a> {
    owner: &'a SlowSteps,
    id: u64,
}

impl Drop for StepWatch<'_> {
    fn drop(&mut self) {
        self.owner.inner.steps.lock().active.remove(&self.id);
    }
}

/// What a pass found late: the reads to make and the steps only counted.
type Late = (Vec<(Step, StepSubject)>, Vec<Step>);

impl SlowSteps {
    /// No step watched.
    pub fn new() -> Self {
        SlowSteps::default()
    }

    /// Watches a step until the watch drops.
    pub fn watch(&self, step: Step, subject: StepSubject) -> StepWatch<'_> {
        let mut steps = self.inner.steps.lock();
        let id = steps.next;
        steps.next += 1;
        steps.active.insert(
            id,
            Watched {
                step,
                started: Instant::now(),
                subject,
            },
        );
        if !steps.thread {
            let weak = Arc::downgrade(&self.inner);
            steps.thread = std::thread::Builder::new()
                .name("fc-slow-steps".into())
                .spawn(move || run(&weak))
                .is_ok();
        }
        drop(steps);
        self.inner.changed.notify_one();
        StepWatch { owner: self, id }
    }

    /// The steps watched now.
    pub fn watched(&self) -> usize {
        self.inner.steps.lock().active.len()
    }

    /// One pass at `now`: removes from the watch each step late by then and decides which to
    /// read. The thread runs it; a test calls it with its own clock.
    pub fn pass(&self, now: Instant) -> (Vec<Step>, Vec<Step>) {
        let (read, counted) = take_late(&self.inner, now);
        let read_steps = read.iter().map(|(step, _)| *step).collect();
        for (step, subject) in read {
            report(step, &subject);
        }
        (read_steps, counted)
    }
}

fn take_late(inner: &Inner, now: Instant) -> Late {
    let mut steps = inner.steps.lock();
    while steps
        .reads
        .front()
        .is_some_and(|at| now.saturating_duration_since(*at) >= READ_WINDOW)
    {
        steps.reads.pop_front();
    }
    let late: Vec<u64> = steps
        .active
        .iter()
        .filter(|(_, watched)| now.saturating_duration_since(watched.started) >= LATE_AFTER)
        .map(|(id, _)| *id)
        .collect();
    let mut read = Vec::new();
    let mut counted = Vec::new();
    for id in late {
        let Some(watched) = steps.active.remove(&id) else {
            continue;
        };
        if steps.reads.len() < READS_PER_WINDOW {
            steps.reads.push_back(now);
            METRICS
                .slow_restore_steps_total
                .with(SlowStepLabels {
                    step: watched.step,
                    result: StepRead::Read,
                })
                .inc();
            read.push((watched.step, watched.subject));
        } else {
            METRICS
                .slow_restore_steps_total
                .with(SlowStepLabels {
                    step: watched.step,
                    result: StepRead::Unread,
                })
                .inc();
            counted.push(watched.step);
        }
    }
    (read, counted)
}

fn report(step: Step, subject: &StepSubject) {
    let diagnostics =
        SpawnDiagnostics::collect(subject.pid, Some(&subject.leaf), Some(&subject.log));
    tracing::warn!(
        backend_id = %subject.backend_id,
        step = ?step,
        diagnostics = %diagnostics.render(),
        "a restore step runs past 500 ms"
    );
}

fn run(weak: &Weak<Inner>) {
    loop {
        let Some(inner) = weak.upgrade() else {
            return;
        };
        let now = Instant::now();
        let (read, _) = take_late(&inner, now);
        for (step, subject) in read {
            report(step, &subject);
        }
        let mut steps = inner.steps.lock();
        let next = steps
            .active
            .values()
            .map(|watched| watched.started + LATE_AFTER)
            .min();
        match next {
            Some(deadline) => {
                inner.changed.wait_until(&mut steps, deadline);
            }
            None => {
                inner.changed.wait_for(&mut steps, IDLE_WAIT);
            }
        }
    }
}

#[cfg(test)]
#[path = "slow_steps.test.rs"]
mod tests;
