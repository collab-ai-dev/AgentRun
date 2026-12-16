//! The cold-cell report, as JSON and as text.
//!
//! A burst's wall is its slowest restore; its first-wave split takes the first 240 restores in
//! the order they began (not the order they ended, which moves the wave's slowest into the
//! rest). Times are microseconds, nearest rank.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::levels::metrics::PhaseDelta;
use crate::levels::report::Population;
use serde::Serialize;

use crate::origin::sample::{HostMemory, ProcessStat};

/// The report's schema.
pub const SCHEMA: u32 = 1;
/// The restores the first wave holds.
pub const FIRST_WAVE: usize = 240;

/// One restore of a burst.
#[derive(Clone, Debug)]
pub struct Restore {
    pub began: Instant,
    pub ended: Instant,
    pub ok: bool,
    pub status: u16,
    pub reason: Option<String>,
}

impl Restore {
    pub fn span(&self) -> Duration {
        self.ended.duration_since(self.began)
    }
}

/// A checkpoint the producer made.
#[derive(Clone, Debug, Default, Serialize)]
pub struct CheckpointReport {
    pub artifact_id: String,
    pub create_ms: f64,
    pub fill_ms: f64,
    pub pause_ms: f64,
    pub publish_ms: f64,
    pub manifest_digest: Option<String>,
}

/// One burst's numbers.
#[derive(Clone, Debug, Default, Serialize)]
pub struct BurstReport {
    pub width: usize,
    pub ok: usize,
    pub failed: usize,
    /// The slowest restore of the burst.
    pub burst_wall_us: u64,
    pub fastest_us: u64,
    pub p50_us: u64,
    pub p99_us: u64,
    pub restores: Population,
    /// The first 240 restores in the order they began, and the rest.
    pub first_wave: Population,
    pub rest: Population,
    pub read_back: Option<Population>,
    pub read_back_failed: usize,
    /// The reduced columns of the consumer's metrics over the burst.
    pub counters: BTreeMap<String, f64>,
    /// The same columns from the burst's last answer to the end of its read-back and tail.
    pub tail_counters: BTreeMap<String, f64>,
    pub phases: BTreeMap<String, PhaseDelta>,
    pub host_before: Option<HostMemory>,
    pub host_after: Option<HostMemory>,
    pub processes_after: Vec<ProcessStat>,
    pub remote_cpu_secs: Option<f64>,
    /// The failed restores by the status they answered (0: no answer).
    pub failed_by_status: BTreeMap<u16, usize>,
    /// The first few reasons a restore failed.
    pub failures: Vec<String>,
}

/// The restores' population, the first wave's and the rest's.
pub fn waves(restores: &[Restore]) -> (Population, Population, Population) {
    let mut began: Vec<&Restore> = restores.iter().filter(|restore| restore.ok).collect();
    began.sort_by_key(|restore| restore.began);
    let spans: Vec<Duration> = began.iter().map(|restore| restore.span()).collect();
    let wave = spans.len().min(FIRST_WAVE);
    (
        Population::of(&spans),
        Population::of(&spans[..wave]),
        Population::of(&spans[wave..]),
    )
}

impl BurstReport {
    /// The numbers of `restores` (in any order).
    pub fn of(restores: &[Restore]) -> BurstReport {
        let (all, first_wave, rest) = waves(restores);
        BurstReport {
            width: restores.len(),
            ok: restores.iter().filter(|restore| restore.ok).count(),
            failed: restores.iter().filter(|restore| !restore.ok).count(),
            burst_wall_us: all.max_us,
            fastest_us: all.min_us,
            p50_us: all.p50_us,
            p99_us: all.p99_us,
            restores: all,
            first_wave,
            rest,
            failed_by_status: restores.iter().filter(|restore| !restore.ok).fold(
                BTreeMap::new(),
                |mut counts, restore| {
                    *counts.entry(restore.status).or_insert(0) += 1;
                    counts
                },
            ),
            failures: restores
                .iter()
                .filter_map(|restore| restore.reason.clone())
                .take(10)
                .collect(),
            ..BurstReport::default()
        }
    }
}

/// The whole run's report.
#[derive(Clone, Debug, Default, Serialize)]
pub struct OriginReport {
    pub schema: u32,
    pub cell: Option<String>,
    pub started_at: String,
    pub wall_ms: f64,
    pub arguments: serde_json::Value,
    pub source_profile: String,
    pub fetch_config: Option<String>,
    pub checkpoints: Vec<CheckpointReport>,
    /// How long the consumer took to hold what was pushed.
    pub push_settle_ms: Option<f64>,
    pub bursts: Vec<BurstReport>,
    pub warm_restore_us: Option<u64>,
    pub placed: Option<Population>,
    pub placed_usable: Option<Population>,
    pub cycles: Vec<f64>,
    pub restarts: Vec<RestartReport>,
    pub outage_creates: Option<Population>,
    pub beside_publish_ms: Option<f64>,
    pub recapture_ms: Option<f64>,
    pub resize: Option<Population>,
    pub notes: Vec<String>,
}

/// One restart of a consumer process, and what its probes found.
#[derive(Clone, Debug, Default, Serialize)]
pub struct RestartReport {
    pub process: String,
    pub down_ms: f64,
    pub probes_ok: usize,
    pub probes_failed: usize,
    pub probe: Option<Population>,
    pub fresh: Option<Population>,
}

fn ms(us: u64) -> String {
    format!("{:.1}", us as f64 / 1000.0)
}

fn population(name: &str, population: &Population) -> String {
    format!(
        "  {name}: n {} min {} p50 {} p99 {} max {} ms",
        population.count,
        ms(population.min_us),
        ms(population.p50_us),
        ms(population.p99_us),
        ms(population.max_us)
    )
}

/// The report as text.
pub fn text(report: &OriginReport) -> String {
    let mut lines = vec![format!(
        "cold cell {}: {} checkpoint(s), {} burst(s) in {:.0} ms",
        report.cell.as_deref().unwrap_or("-"),
        report.checkpoints.len(),
        report.bursts.len(),
        report.wall_ms
    )];
    if let Some(settle) = report.push_settle_ms {
        lines.push(format!("  push settled in {settle:.0} ms"));
    }
    for (index, burst) in report.bursts.iter().enumerate() {
        lines.push(format!(
            "burst {index}: width {} ok {} failed {}: wall {} fastest {} p50 {} p99 {} ms",
            burst.width,
            burst.ok,
            burst.failed,
            ms(burst.burst_wall_us),
            ms(burst.fastest_us),
            ms(burst.p50_us),
            ms(burst.p99_us)
        ));
        lines.push(population("first wave", &burst.first_wave));
        lines.push(population("rest", &burst.rest));
        if let Some(read_back) = &burst.read_back {
            lines.push(population("read-back", read_back));
        }
        for column in ["bytes_fetched", "requests", "joined"] {
            if let Some(value) = burst.counters.get(column) {
                lines.push(format!("  {column}: {value:.0}"));
            }
        }
        for failure in &burst.failures {
            lines.push(format!("  failed: {failure}"));
        }
    }
    for (name, value) in [
        ("placed", &report.placed),
        ("placed usable", &report.placed_usable),
        ("outage creates", &report.outage_creates),
        ("resize", &report.resize),
    ] {
        if let Some(value) = value {
            lines.push(population(name, value));
        }
    }
    for restart in &report.restarts {
        lines.push(format!(
            "restart of {}: down {:.0} ms, probes ok {} failed {}",
            restart.process, restart.down_ms, restart.probes_ok, restart.probes_failed
        ));
    }
    for note in &report.notes {
        lines.push(format!("note: {note}"));
    }
    lines.join("\n")
}

#[cfg(test)]
#[path = "report.test.rs"]
mod tests;
