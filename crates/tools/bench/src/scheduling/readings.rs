//! What the process's metric families counted over a run: every replica of the process counts in
//! the same families, so a reading sums them.

use std::collections::BTreeMap;

use agentrun_metrics::{Collection, MetricFamily, Sample};
use serde::Serialize;

/// The observations of a histogram's series.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub(crate) struct Spread {
    pub(crate) count: u64,
    /// The sum, in the family's unit.
    pub(crate) total: f64,
    /// Upper bounds of the buckets the percentiles fell in; none past the last bucket.
    pub(crate) p50: Option<f64>,
    pub(crate) p95: Option<f64>,
    pub(crate) p99: Option<f64>,
    #[serde(skip)]
    edges: Vec<f64>,
    #[serde(skip)]
    counts: Vec<u64>,
}

impl Spread {
    fn of(edges: &[f64], counts: Vec<u64>, total: f64) -> Self {
        let count: u64 = counts.iter().sum();
        let percentile = |percent: u64| {
            let rank = (count * percent).div_ceil(100).max(1);
            let mut upto = 0;
            let bucket = counts.iter().position(|of| {
                upto += of;
                upto >= rank
            })?;
            edges.get(bucket).copied()
        };
        Spread {
            count,
            total,
            p50: percentile(50),
            p95: percentile(95),
            p99: percentile(99),
            edges: edges.to_vec(),
            counts,
        }
    }

    fn since(&self, before: &Spread) -> Self {
        let counts = self
            .counts
            .iter()
            .enumerate()
            .map(|(at, count)| count - before.counts.get(at).copied().unwrap_or_default())
            .collect();
        Spread::of(&self.edges, counts, self.total - before.total)
    }
}

/// The values of every series, by `family{label values}` without the families' prefix.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub(crate) struct Readings {
    pub(crate) counters: BTreeMap<String, u64>,
    pub(crate) gauges: BTreeMap<String, i64>,
    pub(crate) spreads: BTreeMap<String, Spread>,
}

/// The raw units of one rendered unit.
fn scale(family: &dyn MetricFamily) -> f64 {
    family
        .descriptor()
        .raw_from_duration(std::time::Duration::from_secs(1)) as f64
}

impl Readings {
    /// Reads `collection` now; a gauge of an extreme starts again.
    pub(crate) fn of(collection: &dyn Collection, prefix: &str) -> Self {
        let mut read = Readings::default();
        collection.visit(&mut |family| {
            let name = family.descriptor().name();
            let name = name.strip_prefix(prefix).unwrap_or(name);
            let labels = family.label_names().len();
            family.visit(&mut |series, sample| {
                let values: Vec<&str> = (0..labels)
                    .map(|label| family.label_value(series, label))
                    .collect();
                let name = if values.is_empty() {
                    name.to_owned()
                } else {
                    format!("{name}{{{}}}", values.join(","))
                };
                match sample {
                    Sample::Counter(value) => {
                        read.counters.insert(name, value);
                    }
                    Sample::Gauge(value) => {
                        read.gauges.insert(name, value);
                    }
                    Sample::Histogram(of) => {
                        let mut counts = of.counts.to_vec();
                        counts.push(of.overflow);
                        let total = of.sum as f64 / scale(family);
                        read.spreads
                            .insert(name, Spread::of(of.edges, counts, total));
                    }
                }
            });
        });
        read
    }

    /// What was counted since `before`; gauges as they are now, series that counted nothing left
    /// out.
    pub(crate) fn since(&self, before: &Readings) -> Self {
        Readings {
            counters: self
                .counters
                .iter()
                .map(|(name, value)| {
                    let before = before.counters.get(name).copied().unwrap_or_default();
                    (name.clone(), value - before)
                })
                .filter(|(_, value)| *value > 0)
                .collect(),
            gauges: self.gauges.clone(),
            spreads: self
                .spreads
                .iter()
                .map(|(name, spread)| {
                    let before = before.spreads.get(name);
                    (
                        name.clone(),
                        before.map_or_else(|| spread.clone(), |before| spread.since(before)),
                    )
                })
                .filter(|(_, spread)| spread.count > 0)
                .collect(),
        }
    }

    /// The sum of a family's counters, over its labels.
    pub(crate) fn count(&self, family: &str) -> u64 {
        self.counters
            .iter()
            .filter(|(name, _)| name.split('{').next() == Some(family))
            .map(|(_, value)| value)
            .sum()
    }

    /// The sum of a family's observations, over its labels.
    pub(crate) fn total(&self, family: &str) -> f64 {
        self.spreads
            .iter()
            .filter(|(name, _)| name.split('{').next() == Some(family))
            .map(|(_, spread)| spread.total)
            .sum()
    }

    pub(crate) fn gauge(&self, name: &str) -> i64 {
        self.gauges.get(name).copied().unwrap_or_default()
    }
}

#[cfg(test)]
#[path = "readings.test.rs"]
mod tests;
