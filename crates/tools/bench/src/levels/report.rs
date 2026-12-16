//! The levels report: every field, its unit and where it comes from, as JSON and as the text a
//! wrapper reads.
//!
//! Populations are in microseconds, nearest rank, every sample kept. Phases are milliseconds from
//! the node's metrics around one create alone; `moved` counts what the level's run moved in the
//! node's counters; `stocks_at_start` is the node's stock series when the run began.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::levels::args::Level;
use crate::levels::metrics::PhaseDelta;

/// The report's schema.
pub const SCHEMA: u32 = 1;

/// A population of spans: nearest-rank statistics in microseconds, with every sample.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Population {
    pub count: usize,
    pub min_us: u64,
    pub p50_us: u64,
    pub p90_us: u64,
    pub p99_us: u64,
    pub max_us: u64,
    pub mean_us: u64,
    pub samples_us: Vec<u64>,
}

impl Population {
    /// The population of `samples`.
    pub fn of(samples: &[Duration]) -> Population {
        let mut us: Vec<u64> = samples
            .iter()
            .map(|span| u64::try_from(span.as_micros()).unwrap_or(u64::MAX))
            .collect();
        let kept = us.clone();
        us.sort_unstable();
        let rank = |q: f64| -> u64 {
            if us.is_empty() {
                return 0;
            }
            let at = ((q * us.len() as f64).ceil() as usize).clamp(1, us.len());
            us[at - 1]
        };
        let mean = if us.is_empty() {
            0
        } else {
            us.iter().sum::<u64>() / us.len() as u64
        };
        Population {
            count: us.len(),
            min_us: us.first().copied().unwrap_or(0),
            p50_us: rank(0.50),
            p90_us: rank(0.90),
            p99_us: rank(0.99),
            max_us: us.last().copied().unwrap_or(0),
            mean_us: mean,
            samples_us: kept,
        }
    }
}

/// One level's report.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct LevelReport {
    pub schema: u32,
    pub level: Option<Level>,
    /// The tree under test, as `--commit` named it.
    pub commit: Option<String>,
    /// `not_authoritative`, `shared` or `exclusive`.
    pub authority: String,
    pub authority_reasons: Vec<String>,
    /// The key a baseline of this host and concurrency is filed under.
    pub host_key: String,
    /// The flags of the run, bearers left out.
    pub arguments: serde_json::Value,
    /// When the run began, RFC 3339.
    pub started_at: String,
    /// The run's wall time, in milliseconds.
    pub wall_ms: f64,
    /// The level's populations, by name: `create`, `build`, `exec`, `batch`, `refill`,
    /// `rate_<r>`.
    pub populations: BTreeMap<String, Population>,
    /// A burst's or an arrival's completions a second, from its rate window.
    pub rate_per_sec: Option<f64>,
    /// The phases of one create alone, from the node's metrics; none for a burst.
    pub phases: BTreeMap<String, PhaseDelta>,
    /// The node's counters the level moved.
    pub moved: BTreeMap<String, f64>,
    /// The node's stock series when the run began.
    pub stocks_at_start: BTreeMap<String, f64>,
    /// How the measured creates were served: `warm`, `snapshot`, `template`.
    pub served_from: BTreeMap<String, u64>,
    /// The guests' boot marks, which the node does not expose: always 0.
    pub boot_marks: u64,
    pub notes: Vec<String>,
}

impl LevelReport {
    /// A report of `level` with nothing measured yet.
    pub fn new(level: Level) -> LevelReport {
        LevelReport {
            schema: SCHEMA,
            level: Some(level),
            ..LevelReport::default()
        }
    }
}

/// Milliseconds of a microsecond count, to a tenth.
fn ms(us: u64) -> String {
    format!("{:.1}", us as f64 / 1000.0)
}

/// The report as text: one line a level, then one a population and one a phase.
pub fn text(report: &LevelReport) -> String {
    let level = report.level.map_or("unknown", Level::as_str);
    let mut lines = vec![format!(
        "level {level}: {} in {:.0} ms ({}{})",
        report
            .populations
            .values()
            .map(|population| population.count)
            .sum::<usize>(),
        report.wall_ms,
        report.authority,
        report
            .commit
            .as_deref()
            .map_or_else(String::new, |commit| format!(", {commit}")),
    )];
    for (name, population) in &report.populations {
        lines.push(format!(
            "  {name}: n {} min {} p50 {} p90 {} p99 {} max {} ms",
            population.count,
            ms(population.min_us),
            ms(population.p50_us),
            ms(population.p90_us),
            ms(population.p99_us),
            ms(population.max_us)
        ));
    }
    if let Some(rate) = report.rate_per_sec {
        lines.push(format!("  rate: {rate:.1} a second"));
    }
    for (phase, delta) in &report.phases {
        lines.push(format!(
            "  phase {phase}: {:.1} ms x{}",
            delta.mean_ms(),
            delta.count
        ));
    }
    for note in &report.notes {
        lines.push(format!("  note: {note}"));
    }
    lines.join("\n")
}

#[cfg(test)]
#[path = "report.test.rs"]
mod tests;
