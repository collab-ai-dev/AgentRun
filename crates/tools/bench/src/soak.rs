//! What a long run says of the things that must not grow. A map entry, a stream or a row that
//! stays for each sandbox is invisible after fifty sandboxes and ends a process after two
//! million, so a run holds a population for a while, samples every size it can read, and judges
//! the line through each.
//!
//! The line is the median of the slopes between all pairs of samples: a population that breathes
//! and a single late sample move it little, where a least-squares line follows both. A size grew
//! where the line rises by more than its rule allows and by more than twice the spread of the
//! samples around it: below that, the run was too short to say.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::levels::metrics::{Scrape, family};

/// The most samples a line is drawn through: a longer series is thinned evenly, as every pair is
/// compared.
const MOST_POINTS: usize = 400;

/// How much one size may rise over the judged part of the run.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rule {
    /// This share of its first value: memory, which allocators keep and give back in steps.
    Share(f64),
    /// This many: a count that belongs to what lives now.
    Count(f64),
    /// Whatever it does: it holds history on purpose. It is reported, not judged.
    History,
}

/// One size over a run: the instant of each sample in seconds since the load began, its value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Series(Vec<(f64, f64)>);

impl Series {
    /// Adds a sample.
    pub fn push(&mut self, at_secs: f64, value: f64) {
        self.0.push((at_secs, value));
    }

    /// The samples from `from_secs` on, thinned to what a line needs.
    fn judged(&self, from_secs: f64) -> Vec<(f64, f64)> {
        let judged: Vec<(f64, f64)> = self
            .0
            .iter()
            .copied()
            .filter(|(at, _)| *at >= from_secs)
            .collect();
        let every = judged.len().div_ceil(MOST_POINTS).max(1);
        judged.into_iter().step_by(every).collect()
    }
}

/// What the line through one size says.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Slope {
    /// The line at the start of the judged part.
    pub start: f64,
    /// The line at its end.
    pub end: f64,
    /// The rise in an hour.
    pub per_hour: f64,
    /// Half of the samples are at most this far from the line.
    pub spread: f64,
    /// What it may do.
    pub rule: Rule,
    /// What became of it.
    pub verdict: Verdict,
}

/// What became of one size.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// It rose by no more than its rule allows.
    Holds,
    /// It rose by more, and by more than the spread of its samples.
    Grows,
    /// It rose by more than its rule allows and by less than its samples spread, or there are too
    /// few samples: a longer run is needed.
    TooShort,
    /// Its rule asks nothing.
    NotJudged,
}

/// The fewest samples a line is drawn through.
pub const FEWEST_POINTS: usize = 6;

/// When the memory of a steady load is judged from, whatever the warm-up. A scheduler keeps an
/// operation for ten minutes after its end and a node its end for fifteen, so what they hold
/// rises with every life until the first of them are let go. A leak goes on after that.
pub const MEMORY_SETTLES_SECS: f64 = 960.0;

/// The judged part that memory needs after it.
pub const MEMORY_NEEDS_SECS: f64 = 600.0;

/// Judges `series` under `rule`, from `from_secs` on.
pub fn judge(series: &Series, rule: Rule, from_secs: f64) -> Slope {
    let from_secs = match rule {
        Rule::Share(_) => from_secs.max(MEMORY_SETTLES_SECS),
        Rule::Count(_) | Rule::History => from_secs,
    };
    let points = series.judged(from_secs);
    let line = line_through(&points);
    let (first, last) = (
        points.first().map_or(0.0, |(at, _)| *at),
        points.last().map_or(0.0, |(at, _)| *at),
    );
    let (start, end) = (line.at(first), line.at(last));
    let spread = median(
        points
            .iter()
            .map(|(at, value)| (value - line.at(*at)).abs())
            .collect(),
    );
    let rose = end - start;
    let allowed = match rule {
        Rule::Share(share) => start.abs() * share,
        Rule::Count(count) => count,
        Rule::History => f64::INFINITY,
    };
    let verdict = if rule == Rule::History {
        Verdict::NotJudged
    } else if points.len() < FEWEST_POINTS
        || (matches!(rule, Rule::Share(_)) && last - first < MEMORY_NEEDS_SECS)
    {
        Verdict::TooShort
    } else if rose <= allowed {
        Verdict::Holds
    } else if rose <= 2.0 * spread {
        Verdict::TooShort
    } else {
        Verdict::Grows
    };
    Slope {
        start,
        end,
        per_hour: line.slope * 3_600.0,
        spread,
        rule,
        verdict,
    }
}

struct Line {
    slope: f64,
    intercept: f64,
}

impl Line {
    fn at(&self, at: f64) -> f64 {
        self.intercept + self.slope * at
    }
}

fn line_through(points: &[(f64, f64)]) -> Line {
    let mut slopes = Vec::with_capacity(points.len() * points.len() / 2);
    for (i, (at, value)) in points.iter().enumerate() {
        for (later, then) in &points[i + 1..] {
            if later > at {
                slopes.push((then - value) / (later - at));
            }
        }
    }
    let slope = median(slopes);
    let intercept = median(
        points
            .iter()
            .map(|(at, value)| value - slope * at)
            .collect(),
    );
    Line { slope, intercept }
}

/// The median; zero of nothing.
fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    let half = values.len() / 2;
    match (values.get(half), values.len() % 2) {
        (Some(upper), 0) => (values[half - 1] + upper) / 2.0,
        (Some(middle), _) => *middle,
        (None, _) => 0.0,
    }
}

/// Every size of a run, by its name.
#[derive(Clone, Debug, Default)]
pub struct Sizes {
    by_name: BTreeMap<String, (Rule, Series)>,
}

impl Sizes {
    /// Adds a sample of `name`. A size that appears late was zero before: a gauge that nothing had
    /// set is not in the first scrapes, and its rise from nothing is a rise.
    pub fn sample(&mut self, at_secs: f64, name: &str, rule: Rule, value: f64) {
        let earlier = self.instants();
        let (_, series) = self
            .by_name
            .entry(name.to_owned())
            .or_insert_with(|| (rule, Series(earlier.iter().map(|at| (*at, 0.0)).collect())));
        series.push(at_secs, value);
    }

    /// The instants before the one being sampled: those of the size with the most samples, less
    /// its last where that is of now.
    fn instants(&self) -> Vec<f64> {
        let longest = self.by_name.values().map(|(_, series)| &series.0);
        let Some(longest) = longest.max_by_key(|samples| samples.len()) else {
            return Vec::new();
        };
        longest[..longest.len() - 1]
            .iter()
            .map(|(at, _)| *at)
            .collect()
    }

    /// Every size judged from `from_secs` on.
    pub fn judge(&self, from_secs: f64) -> BTreeMap<String, Slope> {
        self.by_name
            .iter()
            .map(|(name, (rule, series))| (name.clone(), judge(series, *rule, from_secs)))
            .collect()
    }
}

/// What a gauge of a process may do. Bytes and parts of a whole are judged by their share: a disk
/// holds more than the node's files. Of a log that a database begins again from its start only the
/// bound counts, which is the database's; a peak never falls again.
pub fn rule_of(series: &str) -> Rule {
    let family = family(series);
    if family.ends_with("_wal_bytes") || family.ends_with("_peak") {
        Rule::History
    } else if family.ends_with("_bytes") || family.ends_with("_ppm") {
        Rule::Share(0.02)
    } else {
        Rule::Count(4.0)
    }
}

/// The gauges of a scrape that count something. A counter only rises and a histogram holds two,
/// and a gauge in seconds, of a version or a name, or of how busy the host's CPUs are, is no size.
/// Nor is the gauge of one sandbox: it ends with it, and a series for each would make the report
/// grow with every life. What the largest sandbox holds is one of those, whichever it is; what all
/// hold together is a size.
pub fn counts_of(scrape: &Scrape) -> impl Iterator<Item = (String, f64)> {
    const NO_SIZE: [&str; 14] = [
        "_total",
        "_bucket",
        "_sum",
        "_count",
        "_seconds",
        "_info",
        "_fingerprint",
        "_revision",
        "_epoch",
        "_fence",
        "_version",
        "_ratio",
        "_cpus_busy",
        "_bytes_largest",
    ];
    let counts = |series: &str| {
        !series.contains("sandbox_id=\"")
            && !NO_SIZE.iter().any(|end| family(series).ends_with(end))
    };
    (scrape.iter())
        .filter(move |(series, _)| counts(series))
        .map(|(series, value)| (series.clone(), *value))
}

/// The names of the sizes that grow, each with its rise in an hour.
pub fn growing(slopes: &BTreeMap<String, Slope>) -> Vec<String> {
    slopes
        .iter()
        .filter(|(_, slope)| slope.verdict == Verdict::Grows)
        .map(|(name, slope)| {
            format!(
                "{name} rose from {:.0} to {:.0} ({:+.0} an hour)",
                slope.start, slope.end, slope.per_hour
            )
        })
        .collect()
}

#[cfg(test)]
#[path = "soak.test.rs"]
mod tests;
