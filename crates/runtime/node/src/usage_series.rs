//! What each VMM of the node uses, as series by sandbox and tenant. A scrape takes a new reading of
//! every VMM the node holds, which replaces the one before it: a sandbox that ended, or whose
//! cgroup could not be read, has no series, and never one at zero.

use std::sync::Arc;

use agentrun_metrics::{Descriptor, MetricFamily, MetricKind, Sample};
use agentrun_vmm_driver::VmUsage;
use parking_lot::Mutex;

/// One sandbox's reading.
#[derive(Clone, Debug)]
pub struct SandboxUsage {
    pub sandbox: Arc<str>,
    pub tenant: Arc<str>,
    pub usage: VmUsage,
}

#[derive(Clone, Debug)]
struct Series {
    sandbox: Arc<str>,
    tenant: Arc<str>,
    value: u64,
}

/// A value of each sandbox: a counter of its VMM where `COUNTS`, else a gauge.
#[derive(Debug)]
pub struct UsageSeries<const COUNTS: bool> {
    descriptor: Descriptor,
    series: Mutex<Vec<Series>>,
}

impl<const COUNTS: bool> UsageSeries<COUNTS> {
    /// A family with no series.
    pub const fn new(descriptor: Descriptor) -> Self {
        UsageSeries {
            descriptor,
            series: Mutex::new(Vec::new()),
        }
    }

    /// Its series are those of `readings` from now on: none for a reading without the value.
    pub fn replace(&self, readings: &[SandboxUsage], value: impl Fn(&VmUsage) -> Option<u64>) {
        let series = readings.iter().filter_map(|reading| {
            Some(Series {
                sandbox: Arc::clone(&reading.sandbox),
                tenant: Arc::clone(&reading.tenant),
                value: value(&reading.usage)?,
            })
        });
        let series = series.collect();
        *self.series.lock() = series;
    }

    fn sample(value: u64) -> Sample<'static> {
        if COUNTS {
            Sample::Counter(value)
        } else {
            Sample::Gauge(i64::try_from(value).unwrap_or(i64::MAX))
        }
    }
}

impl<const COUNTS: bool> MetricFamily for UsageSeries<COUNTS> {
    fn descriptor(&self) -> &Descriptor {
        &self.descriptor
    }

    fn kind(&self) -> MetricKind {
        if COUNTS {
            MetricKind::Counter
        } else {
            MetricKind::Gauge
        }
    }

    fn label_names(&self) -> &'static [&'static str] {
        &["sandbox_id", "tenant_id"]
    }

    fn label_value(&self, _series: usize, _label: usize) -> &'static str {
        ""
    }

    fn visit(&self, visitor: &mut dyn FnMut(usize, Sample<'_>)) {
        for (at, series) in self.series.lock().iter().enumerate() {
            visitor(at, Self::sample(series.value));
        }
    }

    fn visit_labelled(&self, visitor: &mut dyn FnMut(&[&str], Sample<'_>)) {
        for series in self.series.lock().iter() {
            visitor(
                &[&series.sandbox, &series.tenant],
                Self::sample(series.value),
            );
        }
    }
}

#[cfg(test)]
#[path = "usage_series.test.rs"]
mod tests;
