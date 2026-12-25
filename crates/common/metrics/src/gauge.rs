//! Gauges: values that go up and down.

use std::fmt;
use std::marker::PhantomData;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use crate::descriptor::Descriptor;
use crate::family::{MetricFamily, MetricKind, Sample};
use crate::label::{LabelSet, check_label_names};

/// A gauge family: one series per member of the label set `L`, of which there are `N`.
///
/// A gauge is written and read in whole units of its name: a family in seconds takes seconds, and
/// a Unix time in seconds, whatever it counts in; [`Gauge::set_duration`] and [`Gauge::set_raw`]
/// keep the part of a unit. An update is one relaxed atomic operation. A gauge is not additive
/// across threads, so there is no sharded gauge.
pub struct Gauge<L: LabelSet = (), const N: usize = 1> {
    descriptor: Descriptor,
    cells: [AtomicI64; N],
    labels: PhantomData<fn() -> L>,
}

impl<L: LabelSet, const N: usize> Gauge<L, N> {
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
            cells: [const { AtomicI64::new(0) }; N],
            labels: PhantomData,
        }
    }

    /// The series of `labels`.
    #[inline]
    pub fn with(&self, labels: L) -> GaugeSeries<'_> {
        GaugeSeries {
            cell: self.cells.get(labels.index()),
            descriptor: &self.descriptor,
        }
    }

    /// The value of the series of `labels`, in whole units.
    pub fn get(&self, labels: L) -> i64 {
        let raw = self
            .cells
            .get(labels.index())
            .map_or(0, |cell| cell.load(Ordering::Relaxed));
        raw / scale_of(&self.descriptor)
    }

    /// The family's descriptor.
    pub const fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }
}

impl Gauge<(), 1> {
    /// Sets the value, in whole units. Saturates.
    #[inline]
    pub fn set(&self, units: i64) {
        self.set_raw(units_raw(&self.descriptor, units));
    }

    /// Sets the value in raw units, of which the family's scale makes one unit: for a fraction.
    #[inline]
    pub fn set_raw(&self, raw: i64) {
        self.cells[0].store(raw, Ordering::Relaxed);
    }

    /// Sets the value to a duration, with its part of a unit. Saturates.
    #[inline]
    pub fn set_duration(&self, duration: Duration) {
        self.set_raw(duration_raw(&self.descriptor, duration));
    }

    /// Adds one.
    #[inline]
    pub fn inc(&self) {
        self.add(1);
    }

    /// Takes one away.
    #[inline]
    pub fn dec(&self) {
        self.add(-1);
    }

    /// Adds whole units; a negative number takes them away.
    #[inline]
    pub fn add(&self, units: i64) {
        self.cells[0].fetch_add(units_raw(&self.descriptor, units), Ordering::Relaxed);
    }

    /// The value, in whole units.
    pub fn value(&self) -> i64 {
        self.get(())
    }
}

/// One series of a [`Gauge`].
#[derive(Clone, Copy, Debug)]
pub struct GaugeSeries<'a> {
    cell: Option<&'a AtomicI64>,
    descriptor: &'a Descriptor,
}

impl GaugeSeries<'_> {
    /// Sets the value, in whole units. Saturates.
    #[inline]
    pub fn set(&self, units: i64) {
        if let Some(cell) = self.cell {
            cell.store(units_raw(self.descriptor, units), Ordering::Relaxed);
        }
    }

    /// Sets the value to a duration, with its part of a unit. Saturates.
    #[inline]
    pub fn set_duration(&self, duration: Duration) {
        if let Some(cell) = self.cell {
            cell.store(duration_raw(self.descriptor, duration), Ordering::Relaxed);
        }
    }

    /// Adds one.
    #[inline]
    pub fn inc(&self) {
        self.add(1);
    }

    /// Takes one away.
    #[inline]
    pub fn dec(&self) {
        self.add(-1);
    }

    /// Adds whole units; a negative number takes them away.
    #[inline]
    pub fn add(&self, units: i64) {
        if let Some(cell) = self.cell {
            cell.fetch_add(units_raw(self.descriptor, units), Ordering::Relaxed);
        }
    }
}

/// The raw units in one unit: at most 10^9.
fn scale_of(descriptor: &Descriptor) -> i64 {
    descriptor.scale() as i64
}

fn units_raw(descriptor: &Descriptor, units: i64) -> i64 {
    units.saturating_mul(scale_of(descriptor))
}

fn duration_raw(descriptor: &Descriptor, duration: Duration) -> i64 {
    i64::try_from(descriptor.raw_from_duration(duration)).unwrap_or(i64::MAX)
}

impl<L: LabelSet, const N: usize> MetricFamily for Gauge<L, N> {
    fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    fn kind(&self) -> MetricKind {
        MetricKind::Gauge
    }

    fn label_names(&self) -> &'static [&'static str] {
        L::NAMES
    }

    fn label_value(&self, series: usize, label: usize) -> &'static str {
        L::value(series, label)
    }

    fn visit(&self, visitor: &mut dyn FnMut(usize, Sample<'_>)) {
        for (series, cell) in self.cells.iter().enumerate() {
            visitor(series, Sample::Gauge(cell.load(Ordering::Relaxed)));
        }
    }
}

impl<L: LabelSet, const N: usize> fmt::Debug for Gauge<L, N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Gauge")
            .field("name", &self.descriptor.name())
            .field("series", &N)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "gauge.test.rs"]
mod tests;
