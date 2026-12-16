//! The baseline file a run is compared with, and the comparison.
//!
//! A baseline holds, per host key and level, the p50 and p99 of each population and a rate, and
//! the tolerance a run may exceed them by. A population regresses when its p50 or p99 exceeds the
//! baseline's by more than the tolerance; a rate when it falls below the baseline's by more. A
//! population or a rate the baseline does not hold is not compared. A burst's phases come from no
//! single create, so no `snapshot` baseline is recorded from a burst.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::levels::report::LevelReport;

/// The baseline file's schema.
pub const SCHEMA: u32 = 1;
/// The tolerance a baseline names when it names none, in percent.
pub const DEFAULT_TOLERANCE_PERCENT: f64 = 10.0;

/// One population's bound.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bound {
    pub p50_us: u64,
    pub p99_us: u64,
}

/// One level's baseline.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LevelBaseline {
    #[serde(default)]
    pub populations: BTreeMap<String, Bound>,
    #[serde(default)]
    pub rate_per_sec: Option<f64>,
}

/// A baseline file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Baseline {
    pub schema: u32,
    #[serde(default = "default_tolerance")]
    pub tolerance_percent: f64,
    /// By host key, then by level.
    #[serde(default)]
    pub hosts: BTreeMap<String, BTreeMap<String, LevelBaseline>>,
}

fn default_tolerance() -> f64 {
    DEFAULT_TOLERANCE_PERCENT
}

impl Default for Baseline {
    fn default() -> Self {
        Baseline {
            schema: SCHEMA,
            tolerance_percent: DEFAULT_TOLERANCE_PERCENT,
            hosts: BTreeMap::new(),
        }
    }
}

/// What a comparison found.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Comparison {
    /// Each comparison made, as a line.
    pub checked: Vec<String>,
    /// Each one past the tolerance.
    pub regressions: Vec<String>,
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
    if !(baseline.tolerance_percent.is_finite() && baseline.tolerance_percent >= 0.0) {
        return Err(format!(
            "tolerance_percent {} is not a percentage",
            baseline.tolerance_percent
        ));
    }
    Ok(baseline)
}

/// The level's name of a report.
fn level_name(report: &LevelReport) -> &'static str {
    report.level.map_or("unknown", |level| level.as_str())
}

/// Compares `report` with `baseline`'s entry for its host and level.
pub fn compare(report: &LevelReport, baseline: &Baseline) -> Comparison {
    let mut comparison = Comparison::default();
    let level = level_name(report);
    let Some(entry) = baseline
        .hosts
        .get(&report.host_key)
        .and_then(|levels| levels.get(level))
    else {
        comparison
            .checked
            .push(format!("{level}: the baseline holds nothing for this host"));
        return comparison;
    };
    let over = 1.0 + baseline.tolerance_percent / 100.0;
    let under = 1.0 - baseline.tolerance_percent / 100.0;
    for (name, bound) in &entry.populations {
        let Some(population) = report.populations.get(name) else {
            continue;
        };
        for (what, got, base) in [
            ("p50", population.p50_us, bound.p50_us),
            ("p99", population.p99_us, bound.p99_us),
        ] {
            let line = format!("{level} {name} {what}: {got} us against {base} us");
            if got as f64 > base as f64 * over {
                comparison.regressions.push(line.clone());
            }
            comparison.checked.push(line);
        }
    }
    if let (Some(got), Some(base)) = (report.rate_per_sec, entry.rate_per_sec) {
        let line = format!("{level} rate: {got:.1} against {base:.1} a second");
        if got < base * under {
            comparison.regressions.push(line.clone());
        }
        comparison.checked.push(line);
    }
    comparison
}

/// Files `report` in `baseline` under its host and level. A burst records no `snapshot`
/// baseline.
pub fn record(report: &LevelReport, baseline: &mut Baseline) -> Result<(), String> {
    let level = level_name(report);
    let concurrency = report.arguments["concurrency"].as_u64().unwrap_or(1);
    if level == "snapshot" && concurrency > 1 {
        return Err("a burst's phases come from no single create: no snapshot baseline is recorded from a burst".to_owned());
    }
    if report.authority != "exclusive" {
        return Err(format!(
            "a {} run is no baseline: only an exclusive one is",
            report.authority
        ));
    }
    let entry = LevelBaseline {
        populations: report
            .populations
            .iter()
            .map(|(name, population)| {
                (
                    name.clone(),
                    Bound {
                        p50_us: population.p50_us,
                        p99_us: population.p99_us,
                    },
                )
            })
            .collect(),
        rate_per_sec: report.rate_per_sec,
    };
    baseline
        .hosts
        .entry(report.host_key.clone())
        .or_default()
        .insert(level.to_owned(), entry);
    Ok(())
}

#[cfg(test)]
#[path = "baseline.test.rs"]
mod tests;
