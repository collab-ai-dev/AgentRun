//! What the registry and the encoder read from a family.

use crate::descriptor::Descriptor;

/// The kind of a family, as the `# TYPE` line names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MetricKind {
    /// A value that only grows while its process runs.
    Counter,
    /// A value that goes up and down.
    Gauge,
    /// Counts of observations in fixed buckets, and their sum.
    Histogram,
}

impl MetricKind {
    /// The kind's name in the text format.
    pub const fn as_str(self) -> &'static str {
        match self {
            MetricKind::Counter => "counter",
            MetricKind::Gauge => "gauge",
            MetricKind::Histogram => "histogram",
        }
    }
}

/// One series' reading, in raw units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sample<'a> {
    /// A counter's value.
    Counter(u64),
    /// A gauge's value.
    Gauge(i64),
    /// A histogram's buckets and sum.
    Histogram(HistogramSample<'a>),
}

/// A histogram series' reading.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HistogramSample<'a> {
    /// The upper bound of each finite bucket, in rendered units, rising.
    pub edges: &'a [f64],
    /// The observations in each finite bucket, not cumulative: `counts[i]` were above
    /// `edges[i - 1]` and at most `edges[i]`.
    pub counts: &'a [u64],
    /// The observations above the last edge.
    pub overflow: u64,
    /// The sum of the observations, in raw units.
    pub sum: u64,
}

impl HistogramSample<'_> {
    /// The number of observations: the sum of every bucket.
    pub fn count(&self) -> u64 {
        self.counts
            .iter()
            .fold(self.overflow, |total, count| total.wrapping_add(*count))
    }
}

/// A family as the registry holds it and the encoder reads it: a descriptor, a label set and one
/// reading per series. Every instrument of this crate implements it; a process may implement it
/// for a family it computes at a scrape from state it already holds.
pub trait MetricFamily: Send + Sync {
    /// The family's name, help text and scale.
    fn descriptor(&self) -> &Descriptor;

    /// The family's kind.
    fn kind(&self) -> MetricKind;

    /// The label names of every series, in order.
    fn label_names(&self) -> &'static [&'static str];

    /// The value of label number `label` in series number `series`; empty in a family whose labels
    /// are made while the process runs, which only [`MetricFamily::visit_labelled`] tells.
    fn label_value(&self, series: usize, label: usize) -> &'static str;

    /// Calls `visitor` once per series, in series order, with its reading.
    fn visit(&self, visitor: &mut dyn FnMut(usize, Sample<'_>));

    /// Calls `visitor` once per series, in series order, with its label values, one per label name,
    /// and its reading. A family whose series come and go implements this itself, so that a
    /// series' labels and its reading are of one moment.
    fn visit_labelled(&self, visitor: &mut dyn FnMut(&[&str], Sample<'_>)) {
        let labels = self.label_names().len();
        let mut values = Vec::with_capacity(labels);
        self.visit(&mut |series, sample| {
            values.clear();
            values.extend((0..labels).map(|label| self.label_value(series, label)));
            visitor(&values, sample);
        });
    }
}

/// A struct of families. Derive it with `#[derive(Collection)]`, which also writes the struct's
/// `const fn new()`.
pub trait Collection: Send + Sync {
    /// Calls `visitor` once per family of the collection.
    fn visit<'a>(&'a self, visitor: &mut dyn FnMut(&'a dyn MetricFamily));
}
