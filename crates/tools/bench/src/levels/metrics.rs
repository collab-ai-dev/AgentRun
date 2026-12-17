//! The node's Prometheus scrape, and what a level reads of it: the phases of each create from the
//! deltas around it, the reference's named phases among them, which pool served a boot, and the
//! counters a level moved.
//!
//! The node answers no phase timing on a create, so a named phase is read from the node's phase
//! and operation histograms around one create alone: `vm_start` is the driver's boot or restore,
//! `agent_connect` and `agent_handshake` the agent's connection and handshake, `agent_ready` the
//! wait for the agent, and `total` the create's operation end to end.

use std::collections::BTreeMap;
use std::time::Duration;

/// A scrape: each series (its name and labels as written) and its value.
pub type Scrape = BTreeMap<String, f64>;

/// The phase histogram every operation records its timed parts in.
pub const PHASE: &str = "agentrun_phase_duration_seconds";
/// The wait of an operation for its lane.
pub const LANE_WAIT: &str = "agentrun_lane_wait_seconds";
/// The histogram of each operation end to end.
pub const OPERATION: &str = "agentrun_operation_duration_seconds";
/// The process pool's claims, by `outcome` (`hit`, `miss`).
pub const POOL_CLAIMS: &str = "agentrun_process_pool_claims_total";
/// The process pool's ready processes, by jail.
pub const POOL_AVAILABLE: &str = "agentrun_process_pool_available";
/// The warm takes, and the takes that found no warm stock by reason.
pub const WARM_TAKES: [&str; 3] = [
    "agentrun_warm_takes_total",
    "agentrun_warm_take_failures_total",
    "agentrun_warm_no_warm_total",
];

/// Where a named phase is read: a phase of the phase histogram, or an operation of the
/// operation histogram.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhaseSource {
    Phase(&'static str),
    Operation(&'static str),
}

/// A phase the reference names, and where the node records it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NamedPhase {
    pub name: &'static str,
    pub source: PhaseSource,
}

/// The snapshot level's named phases.
pub const SNAPSHOT_PHASES: [NamedPhase; 5] = [
    NamedPhase {
        name: "vm_start",
        source: PhaseSource::Phase("restore"),
    },
    NamedPhase {
        name: "agent_connect",
        source: PhaseSource::Phase("agent_connect"),
    },
    NamedPhase {
        name: "agent_handshake",
        source: PhaseSource::Phase("agent_handshake"),
    },
    NamedPhase {
        name: "agent_ready",
        source: PhaseSource::Phase("readiness"),
    },
    NamedPhase {
        name: "total",
        source: PhaseSource::Operation("sandbox_restore"),
    },
];

/// The template level's named phases.
pub const TEMPLATE_PHASES: [NamedPhase; 2] = [
    NamedPhase {
        name: "vm_start",
        source: PhaseSource::Phase("boot"),
    },
    NamedPhase {
        name: "agent_ready",
        source: PhaseSource::Phase("readiness"),
    },
];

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

/// The change of `family`'s series between two scrapes, summed over those whose label `name`
/// reads `value` (every series where `label` is `None`).
pub fn delta(
    before: &Scrape,
    after: &Scrape,
    family_name: &str,
    label_is: Option<(&str, &str)>,
) -> f64 {
    after
        .iter()
        .filter(|(series, _)| family(series) == family_name)
        .filter(|(series, _)| {
            label_is.is_none_or(|(name, value)| label(series, name) == Some(value))
        })
        .map(|(series, value)| value - before.get(series).copied().unwrap_or(0.0))
        .sum()
}

/// The time one create spent in `phase`, from the deltas around it; `None` where the phase did
/// not run between the two scrapes.
pub fn named_phase(before: &Scrape, after: &Scrape, phase: &NamedPhase) -> Option<Duration> {
    let (family_name, label_name, value) = match phase.source {
        PhaseSource::Phase(value) => (PHASE, "phase", value),
        PhaseSource::Operation(value) => (OPERATION, "operation", value),
    };
    let count = delta(
        before,
        after,
        &format!("{family_name}_count"),
        Some((label_name, value)),
    );
    if count <= 0.0 {
        return None;
    }
    let seconds = delta(
        before,
        after,
        &format!("{family_name}_sum"),
        Some((label_name, value)),
    );
    (seconds.is_finite() && seconds >= 0.0).then(|| Duration::from_secs_f64(seconds))
}

/// Which pool served a boot, from the process pool's claims around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PoolServed {
    /// Every claim found a ready process.
    Hit,
    /// Every claim spawned one.
    Miss,
    /// Some of each.
    Mixed,
    /// The pool counted no claim.
    Unattributed,
    /// The node's metrics were not read.
    Unread,
}

impl PoolServed {
    /// The name in a report.
    pub const fn as_str(self) -> &'static str {
        match self {
            PoolServed::Hit => "hit",
            PoolServed::Miss => "miss",
            PoolServed::Mixed => "mixed",
            PoolServed::Unattributed => "unattributed",
            PoolServed::Unread => "unread",
        }
    }
}

/// Which pool served the create between `before` and `after`; `None` scrapes were not read.
pub fn pool_served(before: Option<&Scrape>, after: Option<&Scrape>) -> PoolServed {
    let (Some(before), Some(after)) = (before, after) else {
        return PoolServed::Unread;
    };
    let hits = delta(before, after, POOL_CLAIMS, Some(("outcome", "hit")));
    let misses = delta(before, after, POOL_CLAIMS, Some(("outcome", "miss")));
    match (hits > 0.0, misses > 0.0) {
        (true, false) => PoolServed::Hit,
        (false, true) => PoolServed::Miss,
        (true, true) => PoolServed::Mixed,
        (false, false) => PoolServed::Unattributed,
    }
}

/// The phases of `more` added to `into`.
pub fn add_phases(into: &mut BTreeMap<String, PhaseDelta>, more: BTreeMap<String, PhaseDelta>) {
    for (phase, delta) in more {
        let entry = into.entry(phase).or_default();
        entry.count += delta.count;
        entry.total_ms += delta.total_ms;
    }
}

/// The sum of `family`'s series in a scrape.
pub fn total(scrape: &Scrape, family_name: &str) -> f64 {
    scrape
        .iter()
        .filter(|(series, _)| family(series) == family_name)
        .map(|(_, value)| *value)
        .sum()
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
