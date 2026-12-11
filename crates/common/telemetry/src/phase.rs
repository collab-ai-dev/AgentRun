//! Phase timing: a timeline of one operation's phases.

use std::fmt::{self, Write as _};
use std::future::Future;
use std::time::{Duration, Instant};

use agentrun_metrics::{
    Collection, Descriptor, LabelSet, MetricFamily, ShardedCounter, ShardedHistogram,
};

/// The bucket edges of phases and operations: 100 µs to 10 s.
pub const PHASE_EDGES: [f64; 15] = [
    0.000_1, 0.000_25, 0.000_5, 0.001, 0.002_5, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 1.0, 2.5, 5.0,
    10.0,
];

/// The shards of the phase and operation series.
pub const PHASE_SHARDS: usize = 8;

/// The descriptor of `agentrun_phase_duration_seconds`.
pub const PHASE_DURATION_SECONDS: Descriptor = Descriptor::new(
    "agentrun_phase_duration_seconds",
    "The time each phase of an operation took",
);

/// The descriptor of `agentrun_operation_duration_seconds`.
pub const OPERATION_DURATION_SECONDS: Descriptor = Descriptor::new(
    "agentrun_operation_duration_seconds",
    "The time each operation took, failed ones included",
);

/// The descriptor of `agentrun_operation_unattributed_seconds`.
pub const OPERATION_UNATTRIBUTED_SECONDS: Descriptor = Descriptor::new(
    "agentrun_operation_unattributed_seconds",
    "The time of each operation that no recorded phase claimed",
);

/// The phase and operation families of a process: `phase_duration_seconds{phase}` over the
/// closed set `P` of `NP` phases, and `operation_duration_seconds{operation}` and
/// `operation_unattributed_seconds{operation}` over the closed set `O` of `NO` operations.
pub struct PhaseMetrics<P: LabelSet, const NP: usize, O: LabelSet, const NO: usize> {
    phases: ShardedHistogram<PHASE_SHARDS, 15, P, NP>,
    operations: ShardedHistogram<PHASE_SHARDS, 15, O, NO>,
    unattributed: ShardedCounter<PHASE_SHARDS, O, NO>,
}

impl<P: LabelSet, const NP: usize, O: LabelSet, const NO: usize> PhaseMetrics<P, NP, O, NO> {
    /// The families under their standard names. `NP` and `NO` must be the sets' cardinalities.
    pub const fn new() -> Self {
        Self::with_descriptors(
            PHASE_DURATION_SECONDS,
            OPERATION_DURATION_SECONDS,
            OPERATION_UNATTRIBUTED_SECONDS,
        )
    }

    /// The families under the names a process's area gives them.
    pub const fn with_descriptors(
        phases: Descriptor,
        operations: Descriptor,
        unattributed: Descriptor,
    ) -> Self {
        Self {
            phases: ShardedHistogram::new(phases, &PHASE_EDGES),
            operations: ShardedHistogram::new(operations, &PHASE_EDGES),
            unattributed: ShardedCounter::new(unattributed),
        }
    }

    /// Starts the timeline of one `operation`: one clock read.
    pub fn start(&self, operation: O) -> PhaseTimer<'_, P, NP, O, NO>
    where
        P: Copy,
        O: Copy,
    {
        let now = Instant::now();
        let perf = tracing::enabled!(target: "perf", tracing::Level::DEBUG);
        PhaseTimer {
            metrics: self,
            operation,
            started: now,
            mark: now,
            attributed: Duration::ZERO,
            parts: perf.then(Vec::new),
            finished: false,
        }
    }

    /// Records a phase timed outside any timeline (a route's stages): its histogram alone, with
    /// no operation and no perf part.
    pub fn observe(&self, phase: P, took: Duration) {
        self.phases.with(phase).observe_duration(took);
    }

    /// The phases of `phase` recorded so far.
    pub fn phase_count(&self, phase: P) -> u64 {
        self.phases.count_of(phase)
    }

    /// The operations of `operation` recorded so far.
    pub fn operation_count(&self, operation: O) -> u64 {
        self.operations.count_of(operation)
    }

    /// The total time of `operation` recorded so far, in nanoseconds.
    pub fn operation_nanos(&self, operation: O) -> u64 {
        self.operations.sum_of(operation)
    }

    /// The time of `operation` no phase claimed so far, in nanoseconds.
    pub fn unattributed_nanos(&self, operation: O) -> u64 {
        self.unattributed.get(operation)
    }

    /// The total time of `phase` recorded so far, in nanoseconds.
    pub fn phase_nanos(&self, phase: P) -> u64 {
        self.phases.sum_of(phase)
    }
}

impl<P: LabelSet, const NP: usize, O: LabelSet, const NO: usize> Default
    for PhaseMetrics<P, NP, O, NO>
{
    fn default() -> Self {
        Self::new()
    }
}

impl<P: LabelSet, const NP: usize, O: LabelSet, const NO: usize> Collection
    for PhaseMetrics<P, NP, O, NO>
{
    fn visit<'a>(&'a self, visitor: &mut dyn FnMut(&'a dyn MetricFamily)) {
        visitor(&self.phases);
        visitor(&self.operations);
        visitor(&self.unattributed);
    }
}

impl<P: LabelSet, const NP: usize, O: LabelSet, const NO: usize> fmt::Debug
    for PhaseMetrics<P, NP, O, NO>
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PhaseMetrics")
            .field("phases", &NP)
            .field("operations", &NO)
            .finish()
    }
}

/// The start of a measured phase: one clock read. Ended with [`PhaseTimer::end`] (the phase
/// counts toward the operation's attributed time) or [`PhaseTimer::end_nested`] (it does not:
/// it lies within another phase).
#[derive(Clone, Copy, Debug)]
#[must_use = "a phase is recorded when it ends"]
pub struct PhaseStart<P> {
    phase: P,
    at: Instant,
}

/// The timeline of one operation.
///
/// - [`PhaseTimer::lap`] ends a phase that began at the last mark: one clock read.
/// - [`PhaseTimer::begin`] and [`PhaseTimer::end`] measure a phase: two clock reads.
/// - A nested phase ([`PhaseTimer::end_nested`], [`PhaseTimer::record_nested`]) is recorded
///   without adding to the attributed time.
///
/// When the timer drops (or [`PhaseTimer::finish`]es), it records the operation's duration and
/// the time no phase claimed, so a failed operation reports too. With `perf=debug` enabled when it
/// started, it also logs one line of its timed parts.
pub struct PhaseTimer<'m, P, const NP: usize, O, const NO: usize>
where
    P: LabelSet + Copy,
    O: LabelSet + Copy,
{
    metrics: &'m PhaseMetrics<P, NP, O, NO>,
    operation: O,
    started: Instant,
    /// The end of the last attributed phase, or the start.
    mark: Instant,
    attributed: Duration,
    /// The timed parts, kept only for the perf line.
    parts: Option<Vec<(P, Duration)>>,
    finished: bool,
}

impl<P, const NP: usize, O, const NO: usize> PhaseTimer<'_, P, NP, O, NO>
where
    P: LabelSet + Copy,
    O: LabelSet + Copy,
{
    /// Ends `phase`, which began at the last mark, and marks now. One clock read.
    pub fn lap(&mut self, phase: P) -> Duration {
        let now = Instant::now();
        let took = now.saturating_duration_since(self.mark);
        self.mark = now;
        self.attributed = self.attributed.saturating_add(took);
        self.note(phase, took);
        took
    }

    /// Starts measuring `phase`. One clock read.
    pub fn begin(&self, phase: P) -> PhaseStart<P> {
        PhaseStart {
            phase,
            at: Instant::now(),
        }
    }

    /// Ends a measured phase: it counts toward the attributed time, and the mark moves to its
    /// end. One clock read.
    pub fn end(&mut self, start: PhaseStart<P>) -> Duration {
        let now = Instant::now();
        let took = now.saturating_duration_since(start.at);
        self.mark = self.mark.max(now);
        self.attributed = self.attributed.saturating_add(took);
        self.note(start.phase, took);
        took
    }

    /// Ends a phase nested in another: recorded, not attributed; the mark stays. One clock read.
    pub fn end_nested(&mut self, start: PhaseStart<P>) -> Duration {
        let took = Instant::now().saturating_duration_since(start.at);
        self.note(start.phase, took);
        took
    }

    /// Measures `phase` around `work`.
    pub fn measure<T>(&mut self, phase: P, work: impl FnOnce() -> T) -> T {
        let start = self.begin(phase);
        let value = work();
        self.end(start);
        value
    }

    /// Measures `phase` around `work`, a future.
    pub async fn measure_async<F: Future>(&mut self, phase: P, work: F) -> F::Output {
        let start = self.begin(phase);
        let value = work.await;
        self.end(start);
        value
    }

    /// Records a phase timed elsewhere (an agent's mark, a child's report) as attributed time.
    pub fn record(&mut self, phase: P, took: Duration) {
        self.attributed = self.attributed.saturating_add(took);
        self.note(phase, took);
    }

    /// Records a phase timed elsewhere that lies within another phase: not attributed.
    pub fn record_nested(&mut self, phase: P, took: Duration) {
        self.note(phase, took);
    }

    /// The time since the operation started.
    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// The time recorded phases claimed so far.
    pub fn attributed(&self) -> Duration {
        self.attributed
    }

    /// Records the operation now and returns its duration.
    pub fn finish(mut self) -> Duration {
        self.settle()
    }

    fn note(&mut self, phase: P, took: Duration) {
        self.metrics.phases.with(phase).observe_duration(took);
        if let Some(parts) = &mut self.parts {
            parts.push((phase, took));
        }
    }

    fn settle(&mut self) -> Duration {
        let total = self.started.elapsed();
        if self.finished {
            return total;
        }
        self.finished = true;
        let operations = &self.metrics.operations;
        operations.with(self.operation).observe_duration(total);
        let unattributed = total.saturating_sub(self.attributed);
        self.metrics
            .unattributed
            .with(self.operation)
            .add_duration(unattributed);
        if let Some(parts) = self.parts.take() {
            let operation = O::value(self.operation.index(), 0);
            tracing::debug!(
                target: "perf",
                operation,
                total_us = micros(total),
                unattributed_us = micros(unattributed),
                parts = %PerfParts(&parts),
                "timed parts"
            );
        }
        total
    }
}

impl<P, const NP: usize, O, const NO: usize> Drop for PhaseTimer<'_, P, NP, O, NO>
where
    P: LabelSet + Copy,
    O: LabelSet + Copy,
{
    fn drop(&mut self) {
        self.settle();
    }
}

impl<P, const NP: usize, O, const NO: usize> fmt::Debug for PhaseTimer<'_, P, NP, O, NO>
where
    P: LabelSet + Copy,
    O: LabelSet + Copy,
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PhaseTimer")
            .field("operation", &O::value(self.operation.index(), 0))
            .field("elapsed", &self.started.elapsed())
            .field("attributed", &self.attributed)
            .finish()
    }
}

fn micros(duration: Duration) -> u64 {
    u64::try_from(duration.as_micros()).unwrap_or(u64::MAX)
}

/// The parts of a perf line: `phase=<µs>` separated by spaces.
struct PerfParts<'a, P>(&'a [(P, Duration)]);

impl<P: LabelSet> fmt::Display for PerfParts<'_, P> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, (phase, took)) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_char(' ')?;
            }
            write!(f, "{}={}us", P::value(phase.index(), 0), micros(*took))?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "phase.test.rs"]
mod tests;
