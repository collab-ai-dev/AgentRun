//! Histograms: counts of observations in fixed buckets, and their sum.

use std::fmt;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crossbeam_utils::CachePadded;

use crate::descriptor::Descriptor;
use crate::family::{HistogramSample, MetricFamily, MetricKind, Sample};
use crate::label::{LabelSet, check_label_names};
use crate::shard::{check_shards, thread_slot};

/// One series' cells: a count per finite bucket, the count above the last edge, and the sum.
/// There is no count cell: the count is the sum of the buckets.
struct Cell<const B: usize> {
    buckets: [AtomicU64; B],
    overflow: AtomicU64,
    sum: AtomicU64,
}

impl<const B: usize> Cell<B> {
    const fn new() -> Self {
        Self {
            buckets: [const { AtomicU64::new(0) }; B],
            overflow: AtomicU64::new(0),
            sum: AtomicU64::new(0),
        }
    }

    /// Two relaxed atomic adds: the bucket's count and the sum.
    #[inline]
    fn observe(&self, bucket: usize, raw: u64) {
        match self.buckets.get(bucket) {
            Some(count) => count.fetch_add(1, Ordering::Relaxed),
            None => self.overflow.fetch_add(1, Ordering::Relaxed),
        };
        self.sum.fetch_add(raw, Ordering::Relaxed);
    }

    /// Adds this cell's reading to `counts`, `overflow` and `sum`.
    fn read_into(&self, counts: &mut [u64; B], overflow: &mut u64, sum: &mut u64) {
        for (total, count) in counts.iter_mut().zip(&self.buckets) {
            *total = total.wrapping_add(count.load(Ordering::Relaxed));
        }
        *overflow = overflow.wrapping_add(self.overflow.load(Ordering::Relaxed));
        *sum = sum.wrapping_add(self.sum.load(Ordering::Relaxed));
    }
}

/// The raw edges of a histogram: each edge times the scale, rounded. Fails (at compile time, in a
/// constant context) unless the edges are finite, zero or more and rising, and stay distinct at
/// the scale.
const fn raw_edges<const B: usize>(edges: &[f64; B], scale: u64) -> [u64; B] {
    let mut raw = [0u64; B];
    let mut i = 0;
    while i < B {
        let edge = edges[i];
        assert!(
            edge >= 0.0 && edge < f64::INFINITY,
            "a bucket edge is a finite number, zero or more"
        );
        let scaled = edge * scale as f64;
        assert!(
            scaled < 1.8e19,
            "a bucket edge fits in the family's raw units"
        );
        raw[i] = (scaled + 0.5) as u64;
        if i > 0 {
            assert!(edges[i - 1] < edge, "bucket edges rise strictly");
            assert!(
                raw[i - 1] < raw[i],
                "two bucket edges round to one raw value at the family's scale"
            );
        }
        i += 1;
    }
    raw
}

/// The bucket of a raw observation: the first edge at or above it, or `B` above the last.
#[inline]
fn bucket_of<const B: usize>(raw_edges: &[u64; B], raw: u64) -> usize {
    raw_edges.partition_point(|edge| *edge < raw)
}

/// A histogram family with `B` finite bucket edges: one series per member of the label set `L`,
/// of which there are `N`.
///
/// An observation is two relaxed atomic adds, its bucket and the sum; `_count` is the sum of the
/// buckets. Edges are given in rendered units and compared in raw units.
///
/// ```
/// use std::time::Duration;
///
/// use agentrun_metrics::{Descriptor, Histogram};
///
/// const EDGES: [f64; 3] = [0.001, 0.01, 0.1];
/// static WAIT: Histogram<3> =
///     Histogram::new(Descriptor::new("agentrun_demo_wait_seconds", "Waits."), &EDGES);
///
/// WAIT.observe_duration(Duration::from_millis(5));
/// assert_eq!(WAIT.count(), 1);
/// assert_eq!(WAIT.sum(), 5_000_000);
/// ```
///
/// Edges that do not rise fail the build:
///
/// ```compile_fail
/// use agentrun_metrics::{Descriptor, Histogram};
///
/// const EDGES: [f64; 2] = [0.1, 0.01];
/// static WAIT: Histogram<2> =
///     Histogram::new(Descriptor::new("agentrun_demo_wait_seconds", "Waits."), &EDGES);
/// ```
pub struct Histogram<const B: usize, L: LabelSet = (), const N: usize = 1> {
    descriptor: Descriptor,
    edges: &'static [f64; B],
    raw_edges: [u64; B],
    cells: [Cell<B>; N],
    labels: PhantomData<fn() -> L>,
}

impl<const B: usize, L: LabelSet, const N: usize> Histogram<B, L, N> {
    /// A family at zero. `N` must equal `L::CARDINALITY`, `B` is at least 1, no label is `le`, and
    /// the edges rise; the build fails otherwise.
    pub const fn new(descriptor: Descriptor, edges: &'static [f64; B]) -> Self {
        const {
            assert!(B >= 1, "a histogram has at least one bucket edge");
            assert!(
                N == L::CARDINALITY,
                "a family has one series per member of its label set"
            );
            check_label_names(L::NAMES, true);
        }
        Self {
            raw_edges: raw_edges(edges, descriptor.scale()),
            descriptor,
            edges,
            cells: [const { Cell::new() }; N],
            labels: PhantomData,
        }
    }

    /// The series of `labels`.
    #[inline]
    pub fn with(&self, labels: L) -> HistogramSeries<'_, B> {
        HistogramSeries {
            cell: self.cells.get(labels.index()),
            raw_edges: &self.raw_edges,
            descriptor: &self.descriptor,
        }
    }

    /// The observations of the series of `labels`.
    pub fn count_of(&self, labels: L) -> u64 {
        self.read(labels.index()).0
    }

    /// The sum of the observations of the series of `labels`, in raw units.
    pub fn sum_of(&self, labels: L) -> u64 {
        self.read(labels.index()).1
    }

    /// The family's descriptor.
    pub const fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    fn read(&self, series: usize) -> (u64, u64) {
        let mut counts = [0u64; B];
        let (mut overflow, mut sum) = (0u64, 0u64);
        if let Some(cell) = self.cells.get(series) {
            cell.read_into(&mut counts, &mut overflow, &mut sum);
        }
        let count = counts.iter().fold(overflow, |t, c| t.wrapping_add(*c));
        (count, sum)
    }
}

impl<const B: usize> Histogram<B, (), 1> {
    /// Records one observation of `raw` raw units.
    #[inline]
    pub fn observe(&self, raw: u64) {
        self.cells[0].observe(bucket_of(&self.raw_edges, raw), raw);
    }

    /// Records one observation of a duration, in the family's raw units.
    #[inline]
    pub fn observe_duration(&self, duration: Duration) {
        self.observe(self.descriptor.raw_from_duration(duration));
    }

    /// The observations.
    pub fn count(&self) -> u64 {
        self.read(0).0
    }

    /// The sum of the observations, in raw units.
    pub fn sum(&self) -> u64 {
        self.read(0).1
    }
}

/// One series of a [`Histogram`].
pub struct HistogramSeries<'a, const B: usize> {
    cell: Option<&'a Cell<B>>,
    raw_edges: &'a [u64; B],
    descriptor: &'a Descriptor,
}

impl<const B: usize> HistogramSeries<'_, B> {
    /// Records one observation of `raw` raw units.
    #[inline]
    pub fn observe(&self, raw: u64) {
        if let Some(cell) = self.cell {
            cell.observe(bucket_of(self.raw_edges, raw), raw);
        }
    }

    /// Records one observation of a duration, in the family's raw units.
    #[inline]
    pub fn observe_duration(&self, duration: Duration) {
        self.observe(self.descriptor.raw_from_duration(duration));
    }
}

impl<const B: usize> fmt::Debug for HistogramSeries<'_, B> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HistogramSeries")
            .field("name", &self.descriptor.name())
            .finish_non_exhaustive()
    }
}

impl<const B: usize, L: LabelSet, const N: usize> MetricFamily for Histogram<B, L, N> {
    fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    fn kind(&self) -> MetricKind {
        MetricKind::Histogram
    }

    fn label_names(&self) -> &'static [&'static str] {
        L::NAMES
    }

    fn label_value(&self, series: usize, label: usize) -> &'static str {
        L::value(series, label)
    }

    fn visit(&self, visitor: &mut dyn FnMut(usize, Sample<'_>)) {
        for (series, cell) in self.cells.iter().enumerate() {
            let mut counts = [0u64; B];
            let (mut overflow, mut sum) = (0u64, 0u64);
            cell.read_into(&mut counts, &mut overflow, &mut sum);
            visitor(
                series,
                Sample::Histogram(HistogramSample {
                    edges: self.edges,
                    counts: &counts,
                    overflow,
                    sum,
                }),
            );
        }
    }
}

impl<const B: usize, L: LabelSet, const N: usize> fmt::Debug for Histogram<B, L, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Histogram")
            .field("name", &self.descriptor.name())
            .field("edges", &self.edges)
            .field("series", &N)
            .finish_non_exhaustive()
    }
}

/// A histogram family whose every series keeps `S` copies, each shard on cache lines of its own;
/// a thread observes into the copy of its slot, and a scrape sums the copies. `S` is a power of
/// two; with `S = 1` it is a padded family.
pub struct ShardedHistogram<const S: usize, const B: usize, L: LabelSet = (), const N: usize = 1> {
    descriptor: Descriptor,
    edges: &'static [f64; B],
    raw_edges: [u64; B],
    shards: [CachePadded<[Cell<B>; N]>; S],
    labels: PhantomData<fn() -> L>,
}

impl<const S: usize, const B: usize, L: LabelSet, const N: usize> ShardedHistogram<S, B, L, N> {
    /// A family at zero, with the checks of [`Histogram::new`]; `S` must be a power of two.
    pub const fn new(descriptor: Descriptor, edges: &'static [f64; B]) -> Self {
        const {
            assert!(B >= 1, "a histogram has at least one bucket edge");
            assert!(
                N == L::CARDINALITY,
                "a family has one series per member of its label set"
            );
            check_label_names(L::NAMES, true);
            check_shards(S);
        }
        Self {
            raw_edges: raw_edges(edges, descriptor.scale()),
            descriptor,
            edges,
            shards: [const { CachePadded::new([const { Cell::new() }; N]) }; S],
            labels: PhantomData,
        }
    }

    /// The series of `labels`.
    #[inline]
    pub fn with(&self, labels: L) -> ShardedHistogramSeries<'_, S, B, L, N> {
        ShardedHistogramSeries {
            family: self,
            series: labels.index(),
        }
    }

    /// The observations of the series of `labels`, over every copy.
    pub fn count_of(&self, labels: L) -> u64 {
        self.read(labels.index()).0
    }

    /// The sum of the observations of the series of `labels`, over every copy, in raw units.
    pub fn sum_of(&self, labels: L) -> u64 {
        self.read(labels.index()).1
    }

    /// The family's descriptor.
    pub const fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    #[inline]
    fn observe_in(&self, series: usize, raw: u64) {
        let shard = &self.shards[thread_slot() & (S - 1)];
        if let Some(cell) = shard.get(series) {
            cell.observe(bucket_of(&self.raw_edges, raw), raw);
        }
    }

    fn read_series(&self, series: usize) -> ([u64; B], u64, u64) {
        let mut counts = [0u64; B];
        let (mut overflow, mut sum) = (0u64, 0u64);
        for shard in &self.shards {
            if let Some(cell) = shard.get(series) {
                cell.read_into(&mut counts, &mut overflow, &mut sum);
            }
        }
        (counts, overflow, sum)
    }

    fn read(&self, series: usize) -> (u64, u64) {
        let (counts, overflow, sum) = self.read_series(series);
        let count = counts.iter().fold(overflow, |t, c| t.wrapping_add(*c));
        (count, sum)
    }
}

impl<const S: usize, const B: usize> ShardedHistogram<S, B, (), 1> {
    /// Records one observation of `raw` raw units in this thread's copy.
    #[inline]
    pub fn observe(&self, raw: u64) {
        self.observe_in(0, raw);
    }

    /// Records one observation of a duration, in the family's raw units, in this thread's copy.
    #[inline]
    pub fn observe_duration(&self, duration: Duration) {
        self.observe_in(0, self.descriptor.raw_from_duration(duration));
    }

    /// The observations, over every copy.
    pub fn count(&self) -> u64 {
        self.read(0).0
    }

    /// The sum of the observations, over every copy, in raw units.
    pub fn sum(&self) -> u64 {
        self.read(0).1
    }
}

/// One series of a [`ShardedHistogram`].
pub struct ShardedHistogramSeries<'a, const S: usize, const B: usize, L: LabelSet, const N: usize> {
    family: &'a ShardedHistogram<S, B, L, N>,
    series: usize,
}

impl<const S: usize, const B: usize, L: LabelSet, const N: usize>
    ShardedHistogramSeries<'_, S, B, L, N>
{
    /// Records one observation of `raw` raw units in this thread's copy.
    #[inline]
    pub fn observe(&self, raw: u64) {
        self.family.observe_in(self.series, raw);
    }

    /// Records one observation of a duration, in the family's raw units, in this thread's copy.
    #[inline]
    pub fn observe_duration(&self, duration: Duration) {
        self.family.observe_in(
            self.series,
            self.family.descriptor.raw_from_duration(duration),
        );
    }
}

impl<const S: usize, const B: usize, L: LabelSet, const N: usize> fmt::Debug
    for ShardedHistogramSeries<'_, S, B, L, N>
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShardedHistogramSeries")
            .field("name", &self.family.descriptor.name())
            .field("series", &self.series)
            .finish()
    }
}

impl<const S: usize, const B: usize, L: LabelSet, const N: usize> MetricFamily
    for ShardedHistogram<S, B, L, N>
{
    fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    fn kind(&self) -> MetricKind {
        MetricKind::Histogram
    }

    fn label_names(&self) -> &'static [&'static str] {
        L::NAMES
    }

    fn label_value(&self, series: usize, label: usize) -> &'static str {
        L::value(series, label)
    }

    fn visit(&self, visitor: &mut dyn FnMut(usize, Sample<'_>)) {
        for series in 0..N {
            let (counts, overflow, sum) = self.read_series(series);
            visitor(
                series,
                Sample::Histogram(HistogramSample {
                    edges: self.edges,
                    counts: &counts,
                    overflow,
                    sum,
                }),
            );
        }
    }
}

impl<const S: usize, const B: usize, L: LabelSet, const N: usize> fmt::Debug
    for ShardedHistogram<S, B, L, N>
{
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ShardedHistogram")
            .field("name", &self.descriptor.name())
            .field("edges", &self.edges)
            .field("series", &N)
            .field("shards", &S)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "histogram.test.rs"]
mod tests;
