//! Phase timing: a timeline of one operation's phases.

use std::fmt::{self, Write as _};
use std::future::Future;
use std::time::{Duration, Instant};

use agentrun_metrics::{
    Collection, Descriptor, LabelSet, MetricFamily, ShardedCounter, ShardedHistogram,
};

/// The buckets of a phase or an operation.
const EDGES: usize = 21;

/// The bucket edges of phases and operations: 100 µs to 30 s, close together from 10 ms to 1 s,
/// where the starts of a burst end.
pub const PHASE_EDGES: [f64; EDGES] = [
    0.000_1, 0.000_25, 0.000_5, 0.001, 0.002_5, 0.005, 0.01, 0.02, 0.035, 0.05, 0.075, 0.1, 0.15,
    0.25, 0.4, 0.6, 1.0, 2.5, 5.0, 10.0, 30.0,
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
    "The time each operation that succeeded took",
);

/// The descriptor of `agentrun_operation_failed_seconds`.
pub const OPERATION_FAILED_SECONDS: Descriptor = Descriptor::new(
    "agentrun_operation_failed_seconds",
    "The time each operation that failed took until it failed",
);

/// The descriptor of `agentrun_operation_unattributed_seconds`.
pub const OPERATION_UNATTRIBUTED_SECONDS: Descriptor = Descriptor::new(
    "agentrun_operation_unattributed_seconds",
    "The time of the operations that succeeded that no recorded phase claimed",
);

/// The phase and operation families of a process: `phase_duration_seconds{phase}` over the
/// closed set `P` of `NP` phases, and `operation_duration_seconds{operation}`,
/// `operation_failed_seconds{operation}` and `operation_unattributed_seconds{operation}` over
/// the closed set `O` of `NO` operations. An operation that failed is in a family of its own: one
/// that waited for a silent guest until its deadline says nothing about those that ended well.
pub struct PhaseMetrics<P: LabelSet, const NP: usize, O: LabelSet, const NO: usize> {
    phases: ShardedHistogram<PHASE_SHARDS, EDGES, P, NP>,
    operations: ShardedHistogram<PHASE_SHARDS, EDGES, O, NO>,
    failed: ShardedHistogram<PHASE_SHARDS, EDGES, O, NO>,
    unattributed: ShardedCounter<PHASE_SHARDS, O, NO>,
}

impl<P: LabelSet, const NP: usize, O: LabelSet, const NO: usize> PhaseMetrics<P, NP, O, NO> {
    /// The families under their standard names. `NP` and `NO` must be the sets' cardinalities.
    pub const fn new() -> Self {
        Self::with_descriptors(
            PHASE_DURATION_SECONDS,
            OPERATION_DURATION_SECONDS,
            OPERATION_FAILED_SECONDS,
            OPERATION_UNATTRIBUTED_SECONDS,
        )
    }

    /// The families under the names a process's area gives them.
    pub const fn with_descriptors(
        phases: Descriptor,
        operations: Descriptor,
        failed: Descriptor,
        unattributed: Descriptor,
    ) -> Self {
        Self {
            phases: ShardedHistogram::new(phases, &PHASE_EDGES),
            operations: ShardedHistogram::new(operations, &PHASE_EDGES),
            failed: ShardedHistogram::new(failed, &PHASE_EDGES),
            unattributed: ShardedCounter::new(unattributed),
        }
    }

    /// Starts the timeline of one `operation`: one clock read.
    pub fn start(&self, operation: O) -> PhaseTimer<'_, P, NP, O, NO>
    where
        P: Copy,
        O: Copy,
    {
        self.start_at(operation, Instant::now())
    }

    /// The timeline of one `operation` that began at `started`, before its first line ran: what
    /// it waited for until then is a phase of it.
    pub fn start_at(&self, operation: O, started: Instant) -> PhaseTimer<'_, P, NP, O, NO>
    where
        P: Copy,
        O: Copy,
    {
        PhaseTimer {
            metrics: self,
            operation,
            started,
            mark: started,
            attributed: Duration::ZERO,
            parts: Vec::with_capacity(PARTS),
            facts: Vec::new(),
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

    /// The operations of `operation` that failed so far.
    pub fn failed_count(&self, operation: O) -> u64 {
        self.failed.count_of(operation)
    }

    /// The operations of `operation` that succeeded so far.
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
        visitor(&self.failed);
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
/// [`PhaseTimer::finish`] records an operation that succeeded: its duration, and the time no phase
/// claimed. A timer that [`PhaseTimer::fail`]s, or drops, records one that failed. Either answers
/// the parts it timed, and with `perf=debug` enabled logs them in one line.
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
    parts: Vec<(P, Duration)>,
    facts: Vec<(&'static str, &'static str)>,
    finished: bool,
}

/// The parts a timeline has room for before it allocates again: a start has about thirty.
const PARTS: usize = 40;

/// An operation that ended, with the parts its timeline timed.
#[derive(Clone, Debug)]
pub struct Timed<P> {
    /// From its start to its end.
    pub total: Duration,
    /// What no phase claimed of it.
    pub unattributed: Duration,
    /// Each phase in the order it ended, the nested ones before the phase that holds them.
    pub parts: Vec<(P, Duration)>,
    /// What the operation said of itself.
    pub facts: Vec<(&'static str, &'static str)>,
}

impl<P: LabelSet> Timed<P> {
    /// The parts as a line's text: `phase=<µs>us` separated by spaces.
    pub fn parts_text(&self) -> impl fmt::Display + '_ {
        PerfParts(&self.parts)
    }

    /// What the operation said of itself as a line's text: `name=value` separated by spaces.
    pub fn facts_text(&self) -> impl fmt::Display + '_ {
        Facts(&self.facts)
    }
}

impl<P, const NP: usize, O, const NO: usize> PhaseTimer<'_, P, NP, O, NO>
where
    P: LabelSet + Copy,
    O: LabelSet + Copy,
{
    /// Ends `phase`, which began at the last mark, and marks now. One clock read.
    pub fn lap(&mut self, phase: P) -> Duration {
        self.lap_until(phase, Instant::now())
    }

    /// Ends `phase`, which began at the last mark, at `until`, and marks there: one that ended
    /// before this timeline's thread ran.
    pub fn lap_until(&mut self, phase: P, until: Instant) -> Duration {
        let took = until.saturating_duration_since(self.mark);
        self.mark = self.mark.max(until);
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

    /// Whether the operation came to the end of `phase`.
    pub fn reached(&self, phase: P) -> bool
    where
        P: PartialEq,
    {
        self.parts.iter().any(|(part, _)| *part == phase)
    }

    /// The operation.
    pub fn operation(&self) -> O {
        self.operation
    }

    /// Names what decides how long the operation takes, for the line of a slow one: `value` is
    /// one of few.
    pub fn say(&mut self, name: &'static str, value: &'static str) {
        self.facts.push((name, value));
    }

    /// Records the operation as one that succeeded.
    pub fn finish(mut self) -> Timed<P> {
        self.settle(true)
    }

    /// Records the operation as one that failed.
    pub fn fail(mut self) -> Timed<P> {
        self.settle(false)
    }

    /// Ends a timeline that timed no operation: a replay, a refusal before anything was done. Its
    /// phases stay recorded.
    pub fn discard(mut self) -> Timed<P> {
        self.finished = true;
        self.take_timed()
    }

    fn take_timed(&mut self) -> Timed<P> {
        let total = self.started.elapsed();
        Timed {
            total,
            unattributed: total.saturating_sub(self.attributed),
            parts: std::mem::take(&mut self.parts),
            facts: std::mem::take(&mut self.facts),
        }
    }

    fn note(&mut self, phase: P, took: Duration) {
        self.metrics.phases.with(phase).observe_duration(took);
        self.parts.push((phase, took));
    }

    fn settle(&mut self, succeeded: bool) -> Timed<P> {
        self.finished = true;
        let timed = self.take_timed();
        let (total, unattributed) = (timed.total, timed.unattributed);
        if succeeded {
            let operations = &self.metrics.operations;
            operations.with(self.operation).observe_duration(total);
            self.metrics
                .unattributed
                .with(self.operation)
                .add_duration(unattributed);
        } else {
            let failed = &self.metrics.failed;
            failed.with(self.operation).observe_duration(total);
        }
        tracing::debug!(
            target: "perf",
            operation = O::value(self.operation.index(), 0),
            total_us = micros(total),
            unattributed_us = micros(unattributed),
            failed = !succeeded,
            parts = %PerfParts(&timed.parts),
            "timed parts"
        );
        timed
    }
}

impl<P, const NP: usize, O, const NO: usize> Drop for PhaseTimer<'_, P, NP, O, NO>
where
    P: LabelSet + Copy,
    O: LabelSet + Copy,
{
    fn drop(&mut self) {
        if !self.finished {
            self.settle(false);
        }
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

/// What an operation said of itself: `name=value` separated by spaces.
struct Facts<'a>(&'a [(&'static str, &'static str)]);

impl fmt::Display for Facts<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, (name, value)) in self.0.iter().enumerate() {
            if index > 0 {
                f.write_char(' ')?;
            }
            write!(f, "{name}={value}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "phase.test.rs"]
mod tests;
