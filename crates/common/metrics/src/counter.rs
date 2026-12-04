//! Counters: values that only grow while their process runs.

use std::fmt;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crossbeam_utils::CachePadded;

use crate::descriptor::Descriptor;
use crate::family::{MetricFamily, MetricKind, Sample};
use crate::label::{LabelSet, check_label_names};
use crate::shard::{check_shards, thread_slot};

/// A counter family: one series per member of the label set `L`, of which there are `N`.
///
/// An update is one relaxed atomic add on the series' cell. The cells sit next to each other,
/// unpadded; a series that every worker thread updates is a [`ShardedCounter`].
///
/// ```
/// use agentrun_metrics::{Counter, Descriptor, LabelSet};
///
/// #[derive(Clone, Copy, LabelSet)]
/// enum Outcome {
///     Hit,
///     Miss,
/// }
///
/// static CLAIMS: Counter<Outcome, { Outcome::CARDINALITY }> =
///     Counter::new(Descriptor::new("agentrun_demo_claims_total", "Claims by outcome."));
/// static READS: Counter =
///     Counter::new(Descriptor::new("agentrun_demo_reads_total", "Reads."));
///
/// CLAIMS.with(Outcome::Miss).inc();
/// READS.add(3);
/// assert_eq!(CLAIMS.get(Outcome::Miss), 1);
/// assert_eq!(READS.value(), 3);
/// ```
///
/// The series count must be the cardinality of the label set, or the build fails:
///
/// ```compile_fail
/// use agentrun_metrics::{Counter, Descriptor, LabelSet};
///
/// #[derive(Clone, Copy, LabelSet)]
/// enum Outcome {
///     Hit,
///     Miss,
/// }
///
/// static CLAIMS: Counter<Outcome, 3> =
///     Counter::new(Descriptor::new("agentrun_demo_claims_total", "Claims by outcome."));
/// # fn main() { CLAIMS.with(Outcome::Hit).inc(); }
/// ```
pub struct Counter<L: LabelSet = (), const N: usize = 1> {
    descriptor: Descriptor,
    cells: [AtomicU64; N],
    labels: PhantomData<fn() -> L>,
}

impl<L: LabelSet, const N: usize> Counter<L, N> {
    /// A family at zero. `N` must equal `L::CARDINALITY`; the build fails otherwise.
    pub const fn new(descriptor: Descriptor) -> Self {
        const {
            assert!(
                N == L::CARDINALITY,
                "a family has one series per member of its label set"
            );
            check_label_names(L::NAMES, false);
        }
        Self {
            descriptor,
            cells: [const { AtomicU64::new(0) }; N],
            labels: PhantomData,
        }
    }

    /// The series of `labels`.
    #[inline]
    pub fn with(&self, labels: L) -> CounterSeries<'_> {
        CounterSeries {
            cell: self.cells.get(labels.index()),
            descriptor: &self.descriptor,
        }
    }

    /// The value of the series of `labels`, in raw units.
    pub fn get(&self, labels: L) -> u64 {
        self.cells
            .get(labels.index())
            .map_or(0, |cell| cell.load(Ordering::Relaxed))
    }

    /// The family's descriptor.
    pub const fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }
}

impl Counter<(), 1> {
    /// Adds one.
    #[inline]
    pub fn inc(&self) {
        self.add(1);
    }

    /// Adds `raw` raw units.
    #[inline]
    pub fn add(&self, raw: u64) {
        self.cells[0].fetch_add(raw, Ordering::Relaxed);
    }

    /// Adds a duration, in the family's raw units.
    #[inline]
    pub fn add_duration(&self, duration: Duration) {
        self.add(self.descriptor.raw_from_duration(duration));
    }

    /// The value, in raw units.
    pub fn value(&self) -> u64 {
        self.cells[0].load(Ordering::Relaxed)
    }
}

/// One series of a [`Counter`].
#[derive(Clone, Copy, Debug)]
pub struct CounterSeries<'a> {
    cell: Option<&'a AtomicU64>,
    descriptor: &'a Descriptor,
}

impl CounterSeries<'_> {
    /// Adds one.
    #[inline]
    pub fn inc(&self) {
        self.add(1);
    }

    /// Adds `raw` raw units.
    #[inline]
    pub fn add(&self, raw: u64) {
        if let Some(cell) = self.cell {
            cell.fetch_add(raw, Ordering::Relaxed);
        }
    }

    /// Adds a duration, in the family's raw units.
    #[inline]
    pub fn add_duration(&self, duration: Duration) {
        self.add(self.descriptor.raw_from_duration(duration));
    }
}

impl<L: LabelSet, const N: usize> MetricFamily for Counter<L, N> {
    fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    fn kind(&self) -> MetricKind {
        MetricKind::Counter
    }

    fn label_names(&self) -> &'static [&'static str] {
        L::NAMES
    }

    fn label_value(&self, series: usize, label: usize) -> &'static str {
        L::value(series, label)
    }

    fn visit(&self, visitor: &mut dyn FnMut(usize, Sample<'_>)) {
        for (series, cell) in self.cells.iter().enumerate() {
            visitor(series, Sample::Counter(cell.load(Ordering::Relaxed)));
        }
    }
}

impl<L: LabelSet, const N: usize> fmt::Debug for Counter<L, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Counter")
            .field("name", &self.descriptor.name())
            .field("series", &N)
            .finish_non_exhaustive()
    }
}

/// A counter family whose every series keeps `S` copies, each shard on cache lines of its own; a
/// thread adds to the copy of its slot, and a scrape sums the copies. `S` is a power of two.
///
/// A sharded family does not slow with the number of threads that update it. With `S = 1` it is
/// a padded family: its cells on cache lines of their own.
pub struct ShardedCounter<const S: usize, L: LabelSet = (), const N: usize = 1> {
    descriptor: Descriptor,
    shards: [CachePadded<[AtomicU64; N]>; S],
    labels: PhantomData<fn() -> L>,
}

impl<const S: usize, L: LabelSet, const N: usize> ShardedCounter<S, L, N> {
    /// A family at zero. `N` must equal `L::CARDINALITY` and `S` must be a power of two; the build
    /// fails otherwise.
    pub const fn new(descriptor: Descriptor) -> Self {
        const {
            assert!(
                N == L::CARDINALITY,
                "a family has one series per member of its label set"
            );
            check_label_names(L::NAMES, false);
            check_shards(S);
        }
        Self {
            descriptor,
            shards: [const { CachePadded::new([const { AtomicU64::new(0) }; N]) }; S],
            labels: PhantomData,
        }
    }

    /// The series of `labels`.
    #[inline]
    pub fn with(&self, labels: L) -> ShardedCounterSeries<'_, S, L, N> {
        ShardedCounterSeries {
            family: self,
            series: labels.index(),
        }
    }

    /// The value of the series of `labels`: the sum of its copies, in raw units.
    pub fn get(&self, labels: L) -> u64 {
        self.sum(labels.index())
    }

    /// The family's descriptor.
    pub const fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    #[inline]
    fn add_to(&self, series: usize, raw: u64) {
        let shard = &self.shards[thread_slot() & (S - 1)];
        if let Some(cell) = shard.get(series) {
            cell.fetch_add(raw, Ordering::Relaxed);
        }
    }

    fn sum(&self, series: usize) -> u64 {
        self.shards
            .iter()
            .filter_map(|shard| shard.get(series))
            .fold(0u64, |total, cell| {
                total.wrapping_add(cell.load(Ordering::Relaxed))
            })
    }
}

impl<const S: usize> ShardedCounter<S, (), 1> {
    /// Adds one.
    #[inline]
    pub fn inc(&self) {
        self.add_to(0, 1);
    }

    /// Adds `raw` raw units.
    #[inline]
    pub fn add(&self, raw: u64) {
        self.add_to(0, raw);
    }

    /// Adds a duration, in the family's raw units.
    #[inline]
    pub fn add_duration(&self, duration: Duration) {
        self.add_to(0, self.descriptor.raw_from_duration(duration));
    }

    /// The value: the sum of the copies, in raw units.
    pub fn value(&self) -> u64 {
        self.sum(0)
    }
}

/// One series of a [`ShardedCounter`].
pub struct ShardedCounterSeries<'a, const S: usize, L: LabelSet, const N: usize> {
    family: &'a ShardedCounter<S, L, N>,
    series: usize,
}

impl<const S: usize, L: LabelSet, const N: usize> ShardedCounterSeries<'_, S, L, N> {
    /// Adds one to this thread's copy.
    #[inline]
    pub fn inc(&self) {
        self.family.add_to(self.series, 1);
    }

    /// Adds `raw` raw units to this thread's copy.
    #[inline]
    pub fn add(&self, raw: u64) {
        self.family.add_to(self.series, raw);
    }

    /// Adds a duration, in the family's raw units, to this thread's copy.
    #[inline]
    pub fn add_duration(&self, duration: Duration) {
        self.family.add_to(
            self.series,
            self.family.descriptor.raw_from_duration(duration),
        );
    }
}

impl<const S: usize, L: LabelSet, const N: usize> fmt::Debug for ShardedCounterSeries<'_, S, L, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShardedCounterSeries")
            .field("name", &self.family.descriptor.name())
            .field("series", &self.series)
            .finish()
    }
}

impl<const S: usize, L: LabelSet, const N: usize> MetricFamily for ShardedCounter<S, L, N> {
    fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    fn kind(&self) -> MetricKind {
        MetricKind::Counter
    }

    fn label_names(&self) -> &'static [&'static str] {
        L::NAMES
    }

    fn label_value(&self, series: usize, label: usize) -> &'static str {
        L::value(series, label)
    }

    fn visit(&self, visitor: &mut dyn FnMut(usize, Sample<'_>)) {
        for series in 0..N {
            visitor(series, Sample::Counter(self.sum(series)));
        }
    }
}

impl<const S: usize, L: LabelSet, const N: usize> fmt::Debug for ShardedCounter<S, L, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShardedCounter")
            .field("name", &self.descriptor.name())
            .field("series", &N)
            .field("shards", &S)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "counter.test.rs"]
mod tests;
