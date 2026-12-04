//! Instruments with closed labels, the registry, the one encoder of the Prometheus text, and the
//! export of a registry to files.
//!
//! - A family is a `static` built from a constant [`Descriptor`], so an invalid name, label set or
//!   set of bucket edges fails the build.
//! - Labels are closed sets ([`LabelSet`], derived on an enum or a struct of enums); a labelled
//!   family is an array indexed by its set: no lookup, no lock.
//! - A [`Counter`] or [`Gauge`] update is one relaxed atomic; a [`Histogram`] observation is two
//!   (its bucket and its sum), and its count is the sum of its buckets.
//! - A series that every worker thread updates is a [`ShardedCounter`] or a [`ShardedHistogram`]:
//!   one copy per thread slot, each on cache lines of its own, summed at a scrape. Only additive
//!   series are sharded; there is no sharded gauge.
//! - A [`Registry`] holds a process's families in the order of their names; a name conflict is
//!   counted, not written.
//! - [`TextEncoder`] is the one writer of the Prometheus text format in the workspace.
//! - [`Exporter`] writes the registry to files: once at exit, and every interval if asked.
//!
//! ```
//! use agentrun_metrics::{Collection, Counter, Histogram, LabelSet, Registry, TextEncoder};
//!
//! #[derive(Clone, Copy, LabelSet)]
//! enum Lane {
//!     Reads,
//!     Starts,
//! }
//!
//! const WAIT_EDGES: [f64; 2] = [0.001, 0.1];
//!
//! #[derive(Collection)]
//! #[metrics(prefix = "agentrun_demo_")]
//! struct LaneMetrics {
//!     /// Calls admitted to each lane.
//!     admitted_total: Counter<Lane, { Lane::CARDINALITY }>,
//!     /// Each call's wait for its lane.
//!     #[metric(buckets = WAIT_EDGES)]
//!     wait_seconds: Histogram<2, Lane, { Lane::CARDINALITY }>,
//! }
//!
//! static LANES: LaneMetrics = LaneMetrics::new();
//! static REGISTRY: Registry = Registry::new();
//!
//! REGISTRY.register_collection(&LANES);
//! LANES.admitted_total.with(Lane::Reads).inc();
//! let text = TextEncoder::encode_to_string(&REGISTRY);
//! assert!(text.contains("agentrun_demo_admitted_total{lane=\"reads\"} 1\n"));
//! ```

#![forbid(unsafe_code)]

extern crate self as agentrun_metrics;

mod counter;
mod descriptor;
mod encoder;
mod error;
mod export;
mod family;
mod gauge;
mod histogram;
mod label;
mod registry;
mod shard;

pub use agentrun_metrics_macro::{Collection, LabelSet};
pub use counter::{Counter, CounterSeries, ShardedCounter, ShardedCounterSeries};
pub use descriptor::{Descriptor, NANOS_PER_SECOND};
pub use encoder::TextEncoder;
pub use error::Error;
pub use export::{
    ExportSettings, Exporter, MIN_PERIODIC_INTERVAL_SECS, PeriodicExport, write_exit_snapshot,
    write_snapshot,
};
pub use family::{Collection, HistogramSample, MetricFamily, MetricKind, Sample};
pub use gauge::{Gauge, GaugeSeries};
pub use histogram::{Histogram, HistogramSeries, ShardedHistogram, ShardedHistogramSeries};
pub use label::LabelSet;
pub use registry::Registry;
