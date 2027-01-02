//! The levels report: every field, its unit and where it comes from, as JSON and as the text a
//! wrapper reads.
//!
//! Populations are in microseconds, nearest rank, every sample kept. `phases` sums the node's
//! phase deltas around each measured create; `phase_populations` holds the reference's named
//! phases, one sample a create; `moved` counts what the level's run moved in the node's counters;
//! `stocks_at_start` is the node's stock series when the run began. A report carries its host,
//! its authority and the host's pressure stall at its start and end.

use std::collections::BTreeMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::host::{Pressure, StallPpm};
use crate::levels::args::{DensityStart, Level};
use crate::levels::baseline::Comparison;
use crate::levels::churn::ChurnFigures;
use crate::levels::metrics::PhaseDelta;

/// The report's schema.
pub const SCHEMA: u32 = 2;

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

/// A closed-loop burst's figures. A completion is a create and its kill both answered; the rate
/// window opens at the first completion and closes at the last.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BurstFigures {
    pub samples: u64,
    pub concurrency: u32,
    /// From the first completion to the last, in milliseconds.
    pub window_ms: f64,
    /// From the burst's start to its last completion, in milliseconds.
    pub wall_ms: f64,
    /// The completions after the first over the window.
    pub rate_per_sec: Option<f64>,
    /// The process pool's ready processes before the burst, where the metrics were read.
    pub pool_available_at_start: Option<f64>,
}

/// What a run's creates came to, warm-up and builds included.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateCounts {
    /// Creates that answered a sandbox.
    pub answered: u64,
    /// Creates the service refused: it answered that it would not serve them, now or at all.
    pub refused: u64,
    /// Creates with any other end: no answer, or an answer that says something broke.
    pub failed: u64,
}

/// The density level's figures: the host's available memory each idle sandbox gave up.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DensityFigures {
    pub batch_size: u32,
    /// Each measured batch: `MemAvailable` before it less `MemAvailable` once its guests
    /// idled, over the batch's sandboxes, in bytes.
    pub per_sandbox_bytes: Vec<i64>,
    /// The p50 of the measured batches.
    pub p50_bytes: i64,
    /// How the guests started: a restored one's figure never compares with a booted one's.
    #[serde(default)]
    pub start: DensityStart,
    /// The same of what the VMMs' leaves are charged for, where the run was given the node's
    /// cgroup.
    #[serde(default)]
    pub leaf_bytes: Vec<i64>,
    #[serde(default)]
    pub leaf_p50_bytes: Option<i64>,
    /// Whether the guests were the one shape whose density counts (2 vCPUs, 2,048 MiB).
    pub counts: bool,
}

/// One offered rate of the arrival level.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RateFigures {
    /// Takes a second, offered.
    pub offered_per_sec: f64,
    /// Takes answered over the time from the first send to the last answer.
    pub answered_per_sec: f64,
    /// How the takes were served: `warm`, `template`, `snapshot`.
    pub served_from: BTreeMap<String, u64>,
    /// The node's warm-take counters over the rate.
    pub moved: BTreeMap<String, f64>,
}

/// One level's report.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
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
    /// The machine: CPU, cores, memory, kernel, whether nested, attested and shared.
    pub host: serde_json::Value,
    /// The host's CPU and I/O pressure at the run's start and end.
    pub pressure_at_start: Option<Pressure>,
    pub pressure_at_end: Option<Pressure>,
    /// The change of `some total=` over the run, in parts per million of its wall time.
    pub stall_ppm: Option<StallPpm>,
    /// The flags of the run, bearers left out.
    pub arguments: serde_json::Value,
    /// When the run began, RFC 3339.
    pub started_at: String,
    /// The run's wall time, in milliseconds.
    pub wall_ms: f64,
    /// The level's populations, by name: `create`, `build`, `exec`, `batch`, `take_<r>`.
    pub populations: BTreeMap<String, Population>,
    /// A burst's, a supply's or the last arrival rate's sandboxes a second.
    pub rate_per_sec: Option<f64>,
    /// A burst's figures.
    pub burst: Option<BurstFigures>,
    /// The phases of the measured creates, summed from the node's metrics; none for a burst.
    pub phases: BTreeMap<String, PhaseDelta>,
    /// The reference's named phases, one sample a measured create.
    pub phase_populations: BTreeMap<String, Population>,
    /// Which pool served each measured boot: `hit`, `miss`, `mixed`, `unattributed`, `unread`.
    pub pool_served: BTreeMap<String, u64>,
    /// The node's counters the level moved.
    pub moved: BTreeMap<String, f64>,
    /// The node's stock series when the run began.
    pub stocks_at_start: BTreeMap<String, f64>,
    /// How the measured creates were served: `warm`, `snapshot`, `template`.
    pub served_from: BTreeMap<String, u64>,
    /// What the level's own creates came to.
    pub creates: CreateCounts,
    /// What the creates of `--origin-template` beside the level came to, where any ran.
    pub beside: Option<CreateCounts>,
    /// The error that ended the run before it measured what it was asked: no figure of such a
    /// report counts.
    pub failure: Option<String>,
    /// The snapshot the snapshot or fanout level built and restored.
    pub snapshot: Option<String>,
    /// The p50 the level aims at, in milliseconds, and whether the run's met it.
    pub target_ms: Option<f64>,
    pub target_met: Option<bool>,
    /// The density level's figures.
    pub density: Option<DensityFigures>,
    /// The churn level's figures.
    pub churn: Option<ChurnFigures>,
    /// The arrival level's figures, by offered rate.
    pub rates: BTreeMap<String, RateFigures>,
    /// The judgement of `--baselines`, where named.
    pub baseline: Option<Comparison>,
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

    /// The population the level's target and wall figures read: `exec` for the exec levels,
    /// `batch` for supply and density, `resume` for the pause level, else `create`.
    pub fn wall(&self) -> Option<&Population> {
        let name = match self.level {
            Some(Level::Exec | Level::SandboxedExec) => "exec",
            Some(Level::Supply | Level::Density) => "batch",
            Some(Level::Pause) => "resume",
            _ => "create",
        };
        self.populations
            .get(name)
            .or_else(|| self.populations.get("create"))
    }

    /// Judges the level's p50 against `target_ms`; answers whether it met it.
    pub fn judge_target(&mut self, target_ms: Option<f64>) -> Option<bool> {
        self.target_ms = target_ms;
        self.target_met = match (target_ms, self.wall()) {
            (Some(target), Some(wall)) if wall.count > 0 => {
                Some(wall.p50_us as f64 <= target * 1000.0)
            }
            _ => None,
        };
        self.target_met
    }
}

/// Milliseconds of a microsecond count, to a tenth.
fn ms(us: u64) -> String {
    format!("{:.1}", us as f64 / 1000.0)
}

/// The text of a population.
fn population_line(name: &str, population: &Population) -> String {
    format!(
        "  {name}: n {} min {} p50 {} p90 {} p99 {} max {} ms",
        population.count,
        ms(population.min_us),
        ms(population.p50_us),
        ms(population.p90_us),
        ms(population.p99_us),
        ms(population.max_us)
    )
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
        lines.push(population_line(name, population));
    }
    if let Some(rate) = report.rate_per_sec {
        lines.push(format!("  rate: {rate:.1} a second"));
    }
    if let Some(burst) = &report.burst {
        lines.push(format!(
            "  burst: {} at {} in flight, window {:.1} ms, wall {:.1} ms",
            burst.samples, burst.concurrency, burst.window_ms, burst.wall_ms
        ));
    }
    for (phase, delta) in &report.phases {
        lines.push(format!(
            "  phase {phase}: {:.1} ms x{}",
            delta.mean_ms(),
            delta.count
        ));
    }
    for (name, population) in &report.phase_populations {
        lines.push(population_line(&format!("named phase {name}"), population));
    }
    if !report.pool_served.is_empty() {
        lines.push(format!(
            "  pool: {}",
            report
                .pool_served
                .iter()
                .map(|(served, count)| format!("{served} {count}"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    lines.push(counts_line("creates", &report.creates));
    if let Some(beside) = &report.beside {
        lines.push(counts_line("creates beside the level", beside));
    }
    if let Some(failure) = &report.failure {
        lines.push(format!("  the run failed: {failure}"));
    }
    if let Some(density) = &report.density {
        lines.push(format!(
            "  density: {:.1} MiB a sandbox{} (p50 of {} batch(es) of {}){}",
            density.p50_bytes as f64 / f64::from(1 << 20),
            density.leaf_p50_bytes.map_or_else(String::new, |leaf| {
                format!(", {:.1} in its leaf", leaf as f64 / f64::from(1 << 20))
            }),
            density.per_sandbox_bytes.len(),
            density.batch_size,
            if density.counts {
                ""
            } else {
                "; does not count: not 2 vCPUs and 2048 MiB"
            }
        ));
    }
    for (rate, figures) in &report.rates {
        lines.push(format!(
            "  rate {rate}: offered {:.1}, answered {:.1} a second; {}",
            figures.offered_per_sec,
            figures.answered_per_sec,
            figures
                .served_from
                .iter()
                .map(|(served, count)| format!("{served} {count}"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if let Some(target) = report.target_ms {
        lines.push(format!(
            "  target: p50 {target} ms {}",
            match report.target_met {
                Some(true) => "met",
                Some(false) => "missed",
                None => "not judged",
            }
        ));
    }
    if let Some(stall) = report.stall_ppm {
        lines.push(format!(
            "  stall: cpu {} ppm, io {} ppm",
            stall.cpu, stall.io
        ));
    }
    for note in &report.notes {
        lines.push(format!("  note: {note}"));
    }
    lines.join("\n")
}

fn counts_line(what: &str, counts: &CreateCounts) -> String {
    format!(
        "  {what}: {} answered, {} refused, {} failed",
        counts.answered, counts.refused, counts.failed
    )
}

#[cfg(test)]
#[path = "report.test.rs"]
mod tests;
