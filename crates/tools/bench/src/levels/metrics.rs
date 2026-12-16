//! The node's Prometheus scrape, and what a level reads of it: the phases of one create from the
//! deltas around it, and the counters a level moved.

use std::collections::BTreeMap;

/// A scrape: each series (its name and labels as written) and its value.
pub type Scrape = BTreeMap<String, f64>;

/// The phase histogram every operation records its timed parts in.
pub const PHASE: &str = "agentrun_phase_duration_seconds";
/// The wait of an operation for its lane.
pub const LANE_WAIT: &str = "agentrun_lane_wait_seconds";

/// The counters a level's report keeps the movement of.
pub const MOVED: [&str; 6] = [
    "agentrun_process_pool_claims_total",
    "agentrun_vmm_restore_reads_total",
    "agentrun_restores_refused_total",
    "agentrun_vmm_deaths_total",
    "agentrun_lane_wait_seconds_count",
    "agentrun_operation_duration_seconds_count",
];

/// Parses Prometheus text: comments and lines that do not read are skipped.
pub fn parse(text: &str) -> Scrape {
    let mut scrape = Scrape::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        // The value follows the series; a timestamp may follow the value.
        let (series, rest) = match line.find('}') {
            Some(end) => (&line[..=end], line[end + 1..].trim()),
            None => match line.split_once(char::is_whitespace) {
                Some((series, rest)) => (series, rest.trim()),
                None => continue,
            },
        };
        let Some(value) = rest.split_whitespace().next() else {
            continue;
        };
        let value = match value {
            "+Inf" => f64::INFINITY,
            "-Inf" => f64::NEG_INFINITY,
            other => match other.parse::<f64>() {
                Ok(value) => value,
                Err(_) => continue,
            },
        };
        scrape.insert(series.to_owned(), value);
    }
    scrape
}

/// The family of a series: its name before the labels.
pub fn family(series: &str) -> &str {
    series.split('{').next().unwrap_or(series)
}

/// The value of label `name` of a series.
pub fn label<'s>(series: &'s str, name: &str) -> Option<&'s str> {
    let labels = series.split_once('{')?.1.strip_suffix('}')?;
    let mut rest = labels;
    while !rest.is_empty() {
        let (key, after) = rest.split_once("=\"")?;
        let mut end = 0;
        let bytes = after.as_bytes();
        while end < bytes.len() {
            match bytes[end] {
                b'\\' => end += 2,
                b'"' => break,
                _ => end += 1,
            }
        }
        let value = after.get(..end)?;
        if key.trim_start_matches(',').trim() == name {
            return Some(value);
        }
        rest = after.get(end + 1..)?.trim_start_matches(',');
    }
    None
}

/// What one phase took between two scrapes.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PhaseDelta {
    /// How many times the phase ran.
    pub count: f64,
    /// Its total time, in milliseconds.
    pub total_ms: f64,
}

impl PhaseDelta {
    /// Its mean time, in milliseconds.
    pub fn mean_ms(&self) -> f64 {
        if self.count > 0.0 {
            self.total_ms / self.count
        } else {
            0.0
        }
    }
}

/// The phases that ran between `before` and `after`, by their `phase` label.
pub fn phases(before: &Scrape, after: &Scrape) -> BTreeMap<String, PhaseDelta> {
    let mut phases: BTreeMap<String, PhaseDelta> = BTreeMap::new();
    let sum = format!("{PHASE}_sum");
    let count = format!("{PHASE}_count");
    for (series, value) in after {
        let family = family(series);
        let is_sum = family == sum;
        if !is_sum && family != count {
            continue;
        }
        let Some(phase) = label(series, "phase") else {
            continue;
        };
        let moved = value - before.get(series).copied().unwrap_or(0.0);
        if moved <= 0.0 {
            continue;
        }
        let entry = phases.entry(phase.to_owned()).or_default();
        if is_sum {
            entry.total_ms += moved * 1000.0;
        } else {
            entry.count += moved;
        }
    }
    phases.retain(|_, delta| delta.count > 0.0);
    phases
}

/// The counters of [`MOVED`] that moved between `before` and `after`, summed over their labels.
pub fn moved(before: &Scrape, after: &Scrape) -> BTreeMap<String, f64> {
    let mut moved = BTreeMap::new();
    for (series, value) in after {
        let family = family(series);
        if !MOVED.contains(&family) {
            continue;
        }
        let by = value - before.get(series).copied().unwrap_or(0.0);
        if by != 0.0 {
            *moved.entry(family.to_owned()).or_insert(0.0) += by;
        }
    }
    moved
}

/// `remote`'s series added to `control`'s: the two processes' families are their own.
pub fn merge(mut control: Scrape, remote: Scrape) -> Scrape {
    for (series, value) in remote {
        control.entry(series).or_insert(value);
    }
    control
}

#[cfg(test)]
#[path = "metrics.test.rs"]
mod tests;
