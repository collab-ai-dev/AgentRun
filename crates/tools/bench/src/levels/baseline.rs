//! The baselines a run is judged by, how one is built, and the judgement.
//!
//! A baseline is built from at least ten exclusive reports of one level, one host key (the host
//! and the level's concurrency) and one commit. Each metric's band runs from its lowest to its
//! highest value, widened on each side by half that range, so the host's own spread sets the
//! band. The metrics are the wall population's p50 and p90, the p50 of each named phase, and
//! the rates and density where the level has them. A run is `slower` past a band's slow edge and
//! fails; a metric the baseline holds and the run lacks is `missing` and fails; `faster` passes.
//! A baseline also holds the highest CPU and I/O stall of its reports: a run that stalled more
//! is not exclusive.
//!
//! A baseline file holds hosts by key, then levels by name; a directory of baseline files is
//! read as one.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::host::StallPpm;
use crate::levels::args::DensityStart;
use crate::levels::report::LevelReport;

/// The baseline file's schema.
pub const SCHEMA: u32 = 2;
/// The fewest reports a baseline is built from.
pub const MIN_REPORTS: usize = 10;

/// Which way a metric gets worse.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Worse {
    /// A latency or a cost: worse when higher.
    Higher,
    /// A rate: worse when lower.
    Lower,
}

/// One metric's band.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Band {
    pub min: f64,
    pub max: f64,
    /// `min` less half the range.
    pub low: f64,
    /// `max` plus half the range.
    pub high: f64,
    pub worse: Worse,
}

impl Band {
    /// The band of `values`, each a report's reading; `None` for no reading.
    pub fn of(values: &[f64], worse: Worse) -> Option<Band> {
        let min = values.iter().copied().reduce(f64::min)?;
        let max = values.iter().copied().reduce(f64::max)?;
        let half = (max - min) / 2.0;
        Some(Band {
            min,
            max,
            low: min - half,
            high: max + half,
            worse,
        })
    }

    /// How `value` stands against the band.
    pub fn judge(&self, value: f64) -> Verdict {
        match self.worse {
            Worse::Higher if value > self.high => Verdict::Slower,
            Worse::Higher if value < self.low => Verdict::Faster,
            Worse::Lower if value < self.low => Verdict::Slower,
            Worse::Lower if value > self.high => Verdict::Faster,
            _ => Verdict::Within,
        }
    }
}

/// How a run's metric stands against its baseline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Within,
    Faster,
    Slower,
    Missing,
}

impl Verdict {
    /// Whether the verdict fails the run.
    pub const fn fails(self) -> bool {
        matches!(self, Verdict::Slower | Verdict::Missing)
    }
}

/// One level's baseline on one host key.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LevelBaseline {
    /// The reports it was built from.
    pub reports: usize,
    /// The commit they measured.
    pub commit: Option<String>,
    pub metrics: BTreeMap<String, Band>,
    /// The highest stall of its reports.
    pub stall_ppm: Option<StallPpm>,
}

/// A baseline file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Baseline {
    pub schema: u32,
    /// By host key, then by level.
    #[serde(default)]
    pub hosts: BTreeMap<String, BTreeMap<String, LevelBaseline>>,
}

impl Default for Baseline {
    fn default() -> Self {
        Baseline {
            schema: SCHEMA,
            hosts: BTreeMap::new(),
        }
    }
}

impl Baseline {
    /// The entry of `report`'s host key and level.
    pub fn entry(&self, report: &LevelReport) -> Option<&LevelBaseline> {
        self.hosts
            .get(&report.host_key)
            .and_then(|levels| levels.get(level_name(report)))
    }

    /// Whether `report`'s stall stayed within its entry's; `None` where no entry holds one.
    pub fn stall_within(&self, report: &LevelReport) -> Option<bool> {
        let bound = self.entry(report)?.stall_ppm?;
        Some(
            report
                .stall_ppm
                .is_some_and(|stall| stall.cpu <= bound.cpu && stall.io <= bound.io),
        )
    }
}

/// What a judgement found.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Comparison {
    /// Each metric judged, as a line.
    pub checked: Vec<String>,
    /// Each metric that failed: slower or missing.
    pub regressions: Vec<String>,
    /// Each metric past the band's fast edge.
    pub faster: Vec<String>,
}

impl Comparison {
    /// Whether the run is within its baseline.
    pub fn passed(&self) -> bool {
        self.regressions.is_empty()
    }
}

/// Parses a baseline file.
pub fn parse(text: &str) -> Result<Baseline, String> {
    let baseline: Baseline = serde_json::from_str(text).map_err(|error| error.to_string())?;
    if baseline.schema != SCHEMA {
        return Err(format!("schema {} is not {SCHEMA}", baseline.schema));
    }
    Ok(baseline)
}

/// Reads `path`: a baseline file, or a directory whose `.json` files are read as one baseline.
/// Two files that hold one host key's level are refused.
pub fn load(path: &Path) -> Result<Baseline, String> {
    if !path.is_dir() {
        let text = std::fs::read_to_string(path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        return parse(&text).map_err(|error| format!("{}: {error}", path.display()));
    }
    let mut files: Vec<_> = std::fs::read_dir(path)
        .map_err(|error| format!("{}: {error}", path.display()))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|file| {
            file.extension()
                .is_some_and(|extension| extension == "json")
        })
        .collect();
    files.sort();
    let mut merged = Baseline::default();
    let mut from: BTreeMap<(String, String), String> = BTreeMap::new();
    for file in files {
        let text = std::fs::read_to_string(&file)
            .map_err(|error| format!("{}: {error}", file.display()))?;
        let one = parse(&text).map_err(|error| format!("{}: {error}", file.display()))?;
        for (host, levels) in one.hosts {
            for (level, entry) in levels {
                let key = (host.clone(), level.clone());
                if let Some(earlier) = from.get(&key) {
                    return Err(format!(
                        "{} and {earlier} both hold the {level} baseline of host {host}",
                        file.display()
                    ));
                }
                from.insert(key, file.display().to_string());
                merged
                    .hosts
                    .entry(host.clone())
                    .or_default()
                    .insert(level, entry);
            }
        }
    }
    Ok(merged)
}

/// The level's name of a report. The density of restored guests has one of its own: a booted
/// guest's is no measure for it.
fn level_name(report: &LevelReport) -> &'static str {
    match &report.density {
        Some(density) if density.start == DensityStart::Restore => "density-restore",
        _ => report.level.map_or("unknown", |level| level.as_str()),
    }
}

/// The metrics a report is judged on, by name, each with the way it gets worse.
pub fn metrics(report: &LevelReport) -> BTreeMap<String, (f64, Worse)> {
    let mut metrics = BTreeMap::new();
    if let Some(wall) = report.wall().filter(|wall| wall.count > 0) {
        metrics.insert(
            "wall_p50_us".to_owned(),
            (wall.p50_us as f64, Worse::Higher),
        );
        metrics.insert(
            "wall_p90_us".to_owned(),
            (wall.p90_us as f64, Worse::Higher),
        );
    }
    for (name, population) in &report.phase_populations {
        if population.count > 0 {
            metrics.insert(
                format!("phase_{name}_p50_us"),
                (population.p50_us as f64, Worse::Higher),
            );
        }
    }
    if let Some(rate) = report.rate_per_sec {
        metrics.insert("rate_per_sec".to_owned(), (rate, Worse::Lower));
    }
    if let Some(density) = report.density.as_ref().filter(|density| density.counts) {
        metrics.insert(
            "density_p50_bytes".to_owned(),
            (density.p50_bytes as f64, Worse::Higher),
        );
        if let Some(leaf) = density.leaf_p50_bytes {
            metrics.insert(
                "density_leaf_p50_bytes".to_owned(),
                (leaf as f64, Worse::Higher),
            );
        }
    }
    metrics
}

/// Judges `report` by `baseline`'s entry for its host key and level.
pub fn compare(report: &LevelReport, baseline: &Baseline) -> Comparison {
    let mut comparison = Comparison::default();
    let level = level_name(report);
    let Some(entry) = baseline.entry(report) else {
        comparison.checked.push(format!(
            "{level}: the baseline holds nothing for host key {}",
            report.host_key
        ));
        return comparison;
    };
    let got = metrics(report);
    for (name, band) in &entry.metrics {
        let (line, verdict) = match got.get(name) {
            Some((value, _)) => {
                let verdict = band.judge(*value);
                (
                    format!(
                        "{level} {name}: {value:.1} against {:.1} to {:.1}: {verdict:?}",
                        band.low, band.high
                    ),
                    verdict,
                )
            }
            None => (
                format!("{level} {name}: the run has no reading: Missing"),
                Verdict::Missing,
            ),
        };
        if verdict.fails() {
            comparison.regressions.push(line.clone());
        } else if verdict == Verdict::Faster {
            comparison.faster.push(line.clone());
        }
        comparison.checked.push(line);
    }
    comparison
}

/// Builds the baseline of `reports`: at least ten exclusive reports of one level, one host key
/// and one commit. Answers the host key, the level and its entry.
pub fn build(reports: &[LevelReport]) -> Result<(String, String, LevelBaseline), String> {
    let first = reports
        .first()
        .ok_or("a baseline is built from reports: none was named")?;
    if reports.len() < MIN_REPORTS {
        return Err(format!(
            "a baseline is built from at least {MIN_REPORTS} exclusive reports, not {}",
            reports.len()
        ));
    }
    let level = level_name(first);
    for (index, report) in reports.iter().enumerate() {
        if report.authority != "exclusive" {
            return Err(format!(
                "report {index} is {}: only an exclusive run builds a baseline",
                report.authority
            ));
        }
        if level_name(report) != level {
            return Err(format!(
                "report {index} is of level {}, not {level}",
                level_name(report)
            ));
        }
        if report.host_key != first.host_key {
            return Err(format!(
                "report {index} is of another host or concurrency (key {})",
                report.host_key
            ));
        }
        if report.commit != first.commit {
            return Err(format!(
                "report {index} measured commit {:?}, not {:?}",
                report.commit, first.commit
            ));
        }
    }
    let mut readings: BTreeMap<String, (Vec<f64>, Worse)> = BTreeMap::new();
    for report in reports {
        for (name, (value, worse)) in metrics(report) {
            readings
                .entry(name)
                .or_insert_with(|| (Vec::new(), worse))
                .0
                .push(value);
        }
    }
    let mut bands = BTreeMap::new();
    for (name, (values, worse)) in readings {
        if values.len() != reports.len() {
            return Err(format!(
                "{name} was read in {} of {} reports: a baseline holds a metric every report read",
                values.len(),
                reports.len()
            ));
        }
        if let Some(band) = Band::of(&values, worse) {
            bands.insert(name, band);
        }
    }
    let stalls: Vec<StallPpm> = reports
        .iter()
        .filter_map(|report| report.stall_ppm)
        .collect();
    let stall_ppm = (stalls.len() == reports.len()).then(|| StallPpm {
        cpu: stalls.iter().map(|stall| stall.cpu).max().unwrap_or(0),
        io: stalls.iter().map(|stall| stall.io).max().unwrap_or(0),
    });
    Ok((
        first.host_key.clone(),
        level.to_owned(),
        LevelBaseline {
            reports: reports.len(),
            commit: first.commit.clone(),
            metrics: bands,
            stall_ppm,
        },
    ))
}

/// Files the baseline built from `reports` in `baseline`, replacing its host key's level.
pub fn record(reports: &[LevelReport], baseline: &mut Baseline) -> Result<(), String> {
    let (host, level, entry) = build(reports)?;
    baseline.hosts.entry(host).or_default().insert(level, entry);
    Ok(())
}

#[cfg(test)]
#[path = "baseline.test.rs"]
mod tests;
