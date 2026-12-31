//! Compares the commands of a full host with those of a nearly empty one, call by call.
//!
//! - Recorded work: a call is compared with the same call of the same recording, and each such
//!   call weighs the same however often a run played it. The change of the median and of the 99th
//!   percentile comes with an interval, by drawing the minutes of both runs again and again: the
//!   calls of one minute share one state of the host, and are drawn together.
//! - What decides is the time in the guest of the calls that ask nobody outside, and nothing else.
//! - The synthetic mix has a handful of kinds, and a percentile over them is one kind's: it is
//!   compared kind by kind, without a verdict.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use ahash::AHashMap;
use clap::Args;
use serde::Serialize;
use serde_json::Value;
use snafu::ResultExt as _;

use crate::density::draw::Draws;
use crate::density::error::{
    BadFileSnafu, EXIT_CHECK_FAILED, EXIT_PASSED, EXIT_UNDECIDED, ReadFileSnafu, Result, UsageSnafu,
};
use crate::density::place::PLAYED_COLUMNS;
use crate::density::report::Spread;

/// The kind of the calls that ask others, whose time is not the host's.
const NETWORK: &str = "network";
/// The group of every other call: the one that decides.
const OFFLINE: &str = "offline";
/// A run that failed more of its calls is not judged.
const FAILED_MOST: f64 = 0.01;
/// How long a reading of the foreign programs stands for: until the next one.
pub const OTHERS_EVERY_MS: u64 = 10_000;
/// The calls that a band of busy CPUs needs before it says anything.
const BAND_LEAST: usize = 300;
/// The calls that a band counts: a shorter one is mostly noise, a longer one spans several bands.
const BAND_CALLS_US: std::ops::RangeInclusive<f64> = 2_000.0..=10_000_000.0;

/// The flags of a comparison.
#[derive(Clone, Debug, Args)]
pub struct CompareArgs {
    /// The played table of the nearly empty host.
    #[arg(long)]
    pub base: PathBuf,
    /// The played table of the full host; repeated for more runs of it.
    #[arg(long, required = true)]
    pub full: Vec<PathBuf>,
    /// Leaves out the calls of so many seconds from each window's first call, in both runs.
    #[arg(long, default_value_t = 0.0)]
    pub head_secs: f64,
    /// Leaves out the calls of so many seconds from the full run's first call.
    #[arg(long, default_value_t = 0.0)]
    pub ramp_secs: f64,
    /// The first window that counts, of the nearly empty host.
    #[arg(long, default_value_t = 1)]
    pub base_first_window: u32,
    /// The first window that counts, of the full host.
    #[arg(long, default_value_t = 1)]
    pub full_first_window: u32,
    /// The log of the foreign programs of either run; repeated.
    #[arg(long)]
    pub others: Vec<PathBuf>,
    /// The full run's report or its log, whose samples say how busy the host's CPUs were.
    #[arg(long)]
    pub series: Option<PathBuf>,
    /// The width of a band of busy CPUs.
    #[arg(long, default_value_t = 20)]
    pub bins: u32,
    /// How often the minutes are drawn again.
    #[arg(long, default_value_t = 2_000)]
    pub resamples: u32,
    #[arg(long, default_value_t = 1)]
    pub seed: u64,
    /// The change that a command may take on a full host, in percent.
    #[arg(long, default_value_t = 10.0)]
    pub limit_percent: f64,
    /// The comparison as a file.
    #[arg(long)]
    pub output: Option<PathBuf>,
}

/// One call of a played table.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    window: u32,
    template: String,
    recording: String,
    step: String,
    kind: String,
    at_secs: f64,
    took_us: u64,
    guest_us: Option<u64>,
    failed: bool,
}

/// A played table: what ran, when it began, and its calls.
#[derive(Clone, Debug, Default, PartialEq)]
struct Table {
    commands: String,
    began_unix_ms: u64,
    rows: Vec<Row>,
}

/// The first line of a played table: what ran and when.
pub fn heading(commands: &str, began_unix_ms: u64) -> String {
    format!("# commands={commands} began_unix_ms={began_unix_ms}\n{PLAYED_COLUMNS}\n")
}

fn parse(text: &str) -> Result<Table, String> {
    let mut lines = text.lines();
    let mut table = Table::default();
    let heading = lines.next().unwrap_or_default();
    for word in heading.trim_start_matches('#').split_whitespace() {
        match word.split_once('=') {
            Some(("commands", digest)) => table.commands = digest.to_owned(),
            Some(("began_unix_ms", at)) => {
                table.began_unix_ms = at.parse().map_err(|_| "its start does not parse")?;
            }
            _ => return Err(format!("its first line is {heading:?}")),
        }
    }
    if lines.next() != Some(PLAYED_COLUMNS) {
        return Err("it is no played table: its columns differ".to_owned());
    }
    for (number, line) in lines.enumerate() {
        let fields: Vec<&str> = line.split('\t').collect();
        let bad = || format!("line {} does not parse: {line:?}", number + 3);
        let [
            window,
            _,
            template,
            recording,
            step,
            kind,
            at,
            took,
            guest,
            _,
            failure,
        ] = fields.as_slice()
        else {
            return Err(bad());
        };
        table.rows.push(Row {
            window: window.parse().map_err(|_| bad())?,
            template: (*template).to_owned(),
            recording: (*recording).to_owned(),
            step: (*step).to_owned(),
            kind: (*kind).to_owned(),
            at_secs: at.parse().map_err(|_| bad())?,
            took_us: took.parse().map_err(|_| bad())?,
            guest_us: if *guest == "-" {
                None
            } else {
                Some(guest.parse().map_err(|_| bad())?)
            },
            failed: *failure != "-",
        });
    }
    Ok(table)
}

/// The moments of a log of foreign programs, in Unix milliseconds.
fn foreign(text: &str) -> BTreeSet<u64> {
    text.lines()
        .filter_map(|line| line.split('\t').next()?.parse().ok())
        .collect()
}

impl Table {
    /// Leaves out the calls that do not count.
    fn cut(&mut self, first_window: u32, head: f64, ramp: f64, others: &BTreeSet<u64>) {
        let mut opened: BTreeMap<u32, f64> = BTreeMap::new();
        for row in &self.rows {
            let first = opened.entry(row.window).or_insert(row.at_secs);
            *first = first.min(row.at_secs);
        }
        let began = opened.values().copied().fold(f64::INFINITY, f64::min);
        let run = self.began_unix_ms;
        self.rows.retain(|row| {
            let from = run + (row.at_secs * 1e3) as u64;
            let until = from + row.took_us.div_ceil(1_000);
            // A reading stands until the next one.
            let beside = others
                .range(from.saturating_sub(OTHERS_EVERY_MS - 1)..=until)
                .next();
            row.window >= first_window
                && row.at_secs >= opened.get(&row.window).copied().unwrap_or(0.0) + head
                && row.at_secs >= began + ramp
                && beside.is_none()
        });
    }

    /// Whether its commands are the synthetic mix, which knows no template.
    fn is_mix(&self) -> bool {
        self.rows.iter().all(|row| row.template == "-")
    }
}

/// The clock that a time is read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Clock {
    /// The command's own time in the guest.
    Guest,
    /// From the request to the answer.
    Call,
}

/// What an interval says of a limit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Held,
    Exceeded,
    Undecided,
}

/// The change at one quantile.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Change {
    pub group: String,
    pub clock: Clock,
    pub quantile: f64,
    pub base_us: u64,
    pub full_us: u64,
    pub change_percent: f64,
    /// The middle 95 % of the changes that the drawn minutes show.
    pub interval_percent: [f64; 2],
    pub verdict: Verdict,
    /// The calls above the quantile in the full run: a few of them move a high one.
    pub calls_above: usize,
}

/// A group of calls: how many, and how many failed.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Group {
    pub group: String,
    /// The calls that both runs played.
    pub keys: usize,
    /// The calls that one run alone played: a run that fails early plays fewer, and looks better.
    pub keys_of_base_alone: usize,
    pub keys_of_full_alone: usize,
    pub calls_base: usize,
    pub calls_full: usize,
    pub failed_base: usize,
    pub failed_full: usize,
    /// The middle one of what each call's median grew to.
    pub step_ratio_p50: Option<f64>,
}

/// How much slower commands are while so many of the host's CPUs are busy.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Band {
    pub busy_cpus_from: u32,
    pub calls: usize,
    pub ratio_p50: f64,
}

/// One kind of the synthetic mix on both hosts.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct KindRow {
    pub kind: String,
    pub count_base: usize,
    pub count_full: usize,
    pub p50: Side,
    pub p99: Side,
}

/// A percentile of a kind: the nearly empty host's, and of the full one's windows the middle, the
/// lowest and the highest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Side {
    pub base_us: u64,
    pub full_us: u64,
    pub full_least_us: u64,
    pub full_most_us: u64,
    pub change_percent: f64,
}

/// What a comparison came to.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Comparison {
    pub groups: Vec<Group>,
    pub changes: Vec<Change>,
    pub bands: Vec<Band>,
    /// The kinds of the synthetic mix; empty for recorded work.
    pub kinds: Vec<KindRow>,
    /// Why nothing is judged, where nothing is.
    pub not_judged: Option<String>,
}

impl Comparison {
    /// The exit code: recorded work is judged by its offline calls in the guest, the synthetic mix
    /// is not judged.
    pub fn exit_code(&self) -> u8 {
        if !self.kinds.is_empty() {
            return EXIT_PASSED;
        }
        if self.not_judged.is_some() {
            return EXIT_UNDECIDED;
        }
        let deciding = |verdict: Verdict| {
            self.changes.iter().any(|change| {
                change.group == OFFLINE && change.clock == Clock::Guest && change.verdict == verdict
            })
        };
        if deciding(Verdict::Exceeded) {
            EXIT_CHECK_FAILED
        } else if deciding(Verdict::Undecided) {
            EXIT_UNDECIDED
        } else {
            EXIT_PASSED
        }
    }

    /// The comparison for a reader.
    pub fn text(&self) -> String {
        let ms = |us: u64| us as f64 / 1e3;
        let mut text = String::new();
        for row in &self.kinds {
            for (name, side) in [("p50", row.p50), ("p99", row.p99)] {
                let _ = writeln!(
                    text,
                    "{} {name}: {:.1} ms on {} calls, {:.1} ms on {} ({:.1} to {:.1} by window): {:+.1} %",
                    row.kind,
                    ms(side.base_us),
                    row.count_base,
                    ms(side.full_us),
                    row.count_full,
                    ms(side.full_least_us),
                    ms(side.full_most_us),
                    side.change_percent
                );
            }
        }
        for change in &self.changes {
            let _ = writeln!(
                text,
                "{} {} p{:.0}: {:.1} ms to {:.1} ms, {:+.1} % ({:+.1} to {:+.1}), {}, {} calls above",
                change.group,
                match change.clock {
                    Clock::Guest => "in the guest",
                    Clock::Call => "for the caller",
                },
                change.quantile * 100.0,
                ms(change.base_us),
                ms(change.full_us),
                change.change_percent,
                change.interval_percent[0],
                change.interval_percent[1],
                match change.verdict {
                    Verdict::Held => "held",
                    Verdict::Exceeded => "exceeded",
                    Verdict::Undecided => "undecided",
                },
                change.calls_above
            );
        }
        for group in &self.groups {
            let _ = writeln!(
                text,
                "{}: {} calls in common, {} of the empty host alone, {} of the full one alone; {} and {} played, {} and {} failed",
                group.group,
                group.keys,
                group.keys_of_base_alone,
                group.keys_of_full_alone,
                group.calls_base,
                group.calls_full,
                group.failed_base,
                group.failed_full
            );
        }
        for band in &self.bands {
            let _ = writeln!(
                text,
                "from {} busy CPUs: {:.2} times on {} calls",
                band.busy_cpus_from, band.ratio_p50, band.calls
            );
        }
        if let Some(why) = &self.not_judged {
            let _ = writeln!(text, "not judged: {why}");
        }
        text
    }
}

/// One side of a group: its calls by time, each with the number of its key and of its minute.
struct Calls {
    /// The time, the key and the minute of each call, the shortest first.
    sorted: Vec<(u64, u32, u32)>,
    minutes: u32,
}

impl Calls {
    fn of(calls: impl Iterator<Item = (u64, u32, f64)>) -> Self {
        let mut minutes: AHashMap<u64, u32> = AHashMap::new();
        let mut sorted: Vec<(u64, u32, u32)> = calls
            .map(|(us, key, at_secs)| {
                let next = u32::try_from(minutes.len()).unwrap_or(u32::MAX);
                let minute = *minutes.entry((at_secs / 60.0) as u64).or_insert(next);
                (us, key, minute)
            })
            .collect();
        sorted.sort_unstable();
        Calls {
            sorted,
            minutes: u32::try_from(minutes.len()).unwrap_or(u32::MAX),
        }
    }

    /// How often each minute is drawn: once, or as `draws` say.
    fn minutes(&self, draws: Option<&mut Draws>) -> Vec<u32> {
        let Some(draws) = draws else {
            return vec![1; self.minutes as usize];
        };
        let mut drawn = vec![0; self.minutes as usize];
        for _ in 0..self.minutes {
            let minute = draws.number() % u64::from(self.minutes);
            drawn[minute as usize] += 1;
        }
        drawn
    }

    /// How often each key was played in the drawn minutes.
    fn plays(&self, minutes: &[u32], keys: usize) -> Vec<u32> {
        let mut plays = vec![0; keys];
        for (_, key, minute) in &self.sorted {
            plays[*key as usize] += minutes[*minute as usize];
        }
        plays
    }

    /// The values at `quantiles`, each key of `common` weighing the same however often it was
    /// played.
    fn quantiles<const N: usize>(
        &self,
        minutes: &[u32],
        plays: &[u32],
        common: &[bool],
        quantiles: [f64; N],
    ) -> [u64; N] {
        let keys = common.iter().filter(|common| **common).count() as f64;
        let mut found = [0; N];
        let (mut sum, mut at) = (0.0, 0);
        for (us, key, minute) in &self.sorted {
            let (key, times) = (*key as usize, minutes[*minute as usize]);
            if times == 0 || !common[key] {
                continue;
            }
            sum += f64::from(times) / f64::from(plays[key]);
            // The sums of thirds and sevenths end a little below what they are.
            while at < N && sum + 1e-6 >= quantiles[at] * keys {
                found[at] = *us;
                at += 1;
            }
            if at == N {
                break;
            }
        }
        found
    }
}

const QUANTILES: [f64; 2] = [0.50, 0.99];

fn percent(full: u64, base: u64) -> f64 {
    if base == 0 {
        return 0.0;
    }
    (full as f64 / base as f64 - 1.0) * 100.0
}

/// The quantiles of both sides over the keys that both played, in the drawn minutes.
fn both_sides(
    base: &Calls,
    full: &Calls,
    keys: usize,
    mut draws: Option<&mut Draws>,
) -> Option<([u64; 2], [u64; 2])> {
    let (base_minutes, full_minutes) = (base.minutes(draws.as_deref_mut()), full.minutes(draws));
    let (base_plays, full_plays) = (
        base.plays(&base_minutes, keys),
        full.plays(&full_minutes, keys),
    );
    let common: Vec<bool> = base_plays
        .iter()
        .zip(&full_plays)
        .map(|(base, full)| *base > 0 && *full > 0)
        .collect();
    if !common.contains(&true) {
        return None;
    }
    Some((
        base.quantiles(&base_minutes, &base_plays, &common, QUANTILES),
        full.quantiles(&full_minutes, &full_plays, &common, QUANTILES),
    ))
}

type Key<'a> = (&'a str, &'a str, &'a str, &'a str);

fn key_of(row: &Row) -> Key<'_> {
    (&row.template, &row.recording, &row.step, &row.kind)
}

/// The middle of sorted values, by nearest rank.
fn middle(values: &mut [f64]) -> Option<f64> {
    values.sort_by(f64::total_cmp);
    values.get(values.len().checked_sub(1)? / 2).copied()
}

/// The median time in the guest of each key.
fn medians<'a>(rows: &[&'a Row]) -> AHashMap<Key<'a>, f64> {
    let mut times: AHashMap<Key<'a>, Vec<f64>> = AHashMap::new();
    for row in rows {
        if let Some(us) = row.guest_us {
            times.entry(key_of(row)).or_default().push(us as f64);
        }
    }
    times
        .into_iter()
        .filter_map(|(key, mut times)| Some((key, middle(&mut times)?)))
        .collect()
}

/// Compares the group of the rows that `belongs` holds.
fn group(
    name: &str,
    (base, full): (&[Row], &[Row]),
    belongs: impl Fn(&Row) -> bool,
    args: &CompareArgs,
) -> (Group, Vec<Change>) {
    let of = |rows: &'_ [Row]| -> (usize, usize) {
        let mine = rows.iter().filter(|row| belongs(row));
        mine.fold((0, 0), |(all, failed), row| {
            (all + 1, failed + usize::from(row.failed))
        })
    };
    fn timed<'a>(rows: &'a [Row], belongs: &impl Fn(&Row) -> bool) -> Vec<&'a Row> {
        rows.iter()
            .filter(|row| belongs(row) && !row.failed && row.guest_us.is_some())
            .collect()
    }
    let ((calls_base, failed_base), (calls_full, failed_full)) = (of(base), of(full));
    let (base, full) = (timed(base, &belongs), timed(full, &belongs));
    let base_keys: BTreeSet<Key<'_>> = base.iter().map(|row| key_of(row)).collect();
    let full_keys: BTreeSet<Key<'_>> = full.iter().map(|row| key_of(row)).collect();
    let numbers: AHashMap<Key<'_>, u32> = base_keys
        .intersection(&full_keys)
        .copied()
        .zip(0..)
        .collect();
    let (before, after) = (medians(&base), medians(&full));
    let mut ratios: Vec<f64> = (numbers.keys())
        .filter_map(|key| Some(after.get(key)? / before.get(key)?.max(1.0)))
        .collect();
    let summary = Group {
        group: name.to_owned(),
        keys: numbers.len(),
        keys_of_base_alone: base_keys.len() - numbers.len(),
        keys_of_full_alone: full_keys.len() - numbers.len(),
        calls_base,
        calls_full,
        failed_base,
        failed_full,
        step_ratio_p50: middle(&mut ratios),
    };
    let mut changes = Vec::new();
    for clock in [Clock::Guest, Clock::Call] {
        let calls = |rows: &[&Row]| {
            Calls::of(rows.iter().filter_map(|row| {
                let us = match clock {
                    Clock::Guest => row.guest_us?,
                    Clock::Call => row.took_us,
                };
                Some((us, *numbers.get(&key_of(row))?, row.at_secs))
            }))
        };
        let (base, full) = (calls(&base), calls(&full));
        let Some((base_at, full_at)) = both_sides(&base, &full, numbers.len(), None) else {
            continue;
        };
        let mut draws = Draws::seeded(args.seed);
        let mut drawn: [Vec<f64>; 2] = [Vec::new(), Vec::new()];
        for _ in 0..args.resamples {
            let sides = both_sides(&base, &full, numbers.len(), Some(&mut draws));
            if let Some((base_at, full_at)) = sides {
                for (at, changes) in drawn.iter_mut().enumerate() {
                    changes.push(percent(full_at[at], base_at[at]));
                }
            }
        }
        for (at, mut spread) in drawn.into_iter().enumerate() {
            spread.sort_by(f64::total_cmp);
            let point = |share: f64| {
                let last = spread.len().saturating_sub(1);
                let index = (share * last as f64).round() as usize;
                spread.get(index).copied()
            };
            let change = percent(full_at[at], base_at[at]);
            let interval = [
                point(0.025).unwrap_or(change),
                point(0.975).unwrap_or(change),
            ];
            changes.push(Change {
                group: name.to_owned(),
                clock,
                quantile: QUANTILES[at],
                base_us: base_at[at],
                full_us: full_at[at],
                change_percent: change,
                interval_percent: interval,
                verdict: if interval[1] <= args.limit_percent {
                    Verdict::Held
                } else if interval[0] > args.limit_percent {
                    Verdict::Exceeded
                } else {
                    Verdict::Undecided
                },
                calls_above: (full.sorted.iter())
                    .filter(|(us, _, _)| *us > full_at[at])
                    .count(),
            });
        }
    }
    (summary, changes)
}

/// The synthetic mix, kind by kind.
fn kinds(base: &[Row], full: &[Row]) -> Vec<KindRow> {
    let kinds: BTreeSet<&str> = base
        .iter()
        .chain(full)
        .map(|row| row.kind.as_str())
        .collect();
    kinds
        .into_iter()
        .filter_map(|kind| {
            let times = |rows: &[Row], window: Option<u32>| -> Option<Spread> {
                Spread::of(
                    rows.iter()
                        .filter(|row| {
                            row.kind == kind
                                && !row.failed
                                && window.is_none_or(|window| row.window == window)
                        })
                        .filter_map(|row| row.guest_us)
                        .collect(),
                )
            };
            let (before, after) = (times(base, None)?, times(full, None)?);
            let windows: BTreeSet<u32> = full.iter().map(|row| row.window).collect();
            let by_window: Vec<Spread> = (windows.into_iter())
                .filter_map(|window| times(full, Some(window)))
                .collect();
            let side = |of: fn(&Spread) -> u64| {
                let mut values: Vec<u64> = by_window.iter().map(of).collect();
                values.sort_unstable();
                let full_us = values
                    .get(values.len().saturating_sub(1) / 2)
                    .copied()
                    .unwrap_or(0);
                Side {
                    base_us: of(&before),
                    full_us,
                    full_least_us: values.first().copied().unwrap_or(0),
                    full_most_us: values.last().copied().unwrap_or(0),
                    change_percent: percent(full_us, of(&before)),
                }
            };
            Some(KindRow {
                kind: kind.to_owned(),
                count_base: before.count,
                count_full: after.count,
                p50: side(|spread| spread.p50),
                p99: side(|spread| spread.p99),
            })
        })
        .collect()
}

/// The samples of a run's report, or of its log where the run left no report.
fn samples(text: &str) -> Result<Vec<Value>, String> {
    if let Ok(mut report) = serde_json::from_str::<Value>(text)
        && let Value::Array(samples) = report["samples"].take()
    {
        return Ok(samples);
    }
    let mut samples = Vec::new();
    for line in text.lines() {
        // The last line of a log may be a part of one.
        let Ok(mut event) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if event["event"] == "sample" {
            samples.push(event["sample"].take());
        }
    }
    if samples.is_empty() {
        return Err("it holds no samples of the host".to_owned());
    }
    Ok(samples)
}

/// When the host was how busy: the end of each reading, and the CPUs that were busy until it.
fn busy_series(samples: &[Value]) -> Vec<(f64, f64)> {
    let mut series: Vec<(f64, f64)> = (samples.iter())
        .filter_map(|sample| Some((sample["at_secs"].as_f64()?, sample["cpu"]["busy"].as_f64()?)))
        .collect();
    series.sort_by(|a, b| a.0.total_cmp(&b.0));
    series
}

/// How much slower the full run's calls are than their medians on the empty host, by how many of
/// the host's CPUs were busy.
fn bands(base: &[Row], full: &[Row], series: &[(f64, f64)], width: u32) -> Vec<Band> {
    let counts = |rows: &'_ [Row]| -> Vec<usize> {
        (0..rows.len())
            .filter(|at| !rows[*at].failed && rows[*at].kind != NETWORK)
            .collect()
    };
    let base: Vec<&Row> = counts(base).into_iter().map(|at| &base[at]).collect();
    let medians = medians(&base);
    let mut ratios: BTreeMap<u32, Vec<f64>> = BTreeMap::new();
    for row in counts(full).into_iter().map(|at| &full[at]) {
        let middle = row.at_secs + row.took_us as f64 / 2e6;
        let reading = series.partition_point(|(end, _)| *end < middle);
        let (Some((_, busy)), Some(median), Some(us)) =
            (series.get(reading), medians.get(&key_of(row)), row.guest_us)
        else {
            continue;
        };
        if BAND_CALLS_US.contains(median) {
            let band = (*busy / f64::from(width.max(1))) as u32 * width;
            ratios.entry(band).or_default().push(us as f64 / median);
        }
    }
    ratios
        .into_iter()
        .filter(|(_, ratios)| ratios.len() >= BAND_LEAST)
        .filter_map(|(busy_cpus_from, mut ratios)| {
            Some(Band {
                busy_cpus_from,
                calls: ratios.len(),
                ratio_p50: middle(&mut ratios)?,
            })
        })
        .collect()
}

/// Compares two runs, after the cuts.
fn compared(base: &Table, full: &Table, samples: &[Value], args: &CompareArgs) -> Comparison {
    let sides = (base.rows.as_slice(), full.rows.as_slice());
    let bands = bands(sides.0, sides.1, &busy_series(samples), args.bins);
    if base.is_mix() && full.is_mix() {
        return Comparison {
            bands,
            kinds: kinds(sides.0, sides.1),
            ..Comparison::default()
        };
    }
    let mut comparison = Comparison {
        bands,
        ..Comparison::default()
    };
    let kinds: BTreeSet<&str> = (base.rows.iter().chain(&full.rows))
        .map(|row| row.kind.as_str())
        .collect();
    let (summary, changes) = group(OFFLINE, sides, |row| row.kind != NETWORK, args);
    let share = |failed: usize, calls: usize| failed as f64 / calls.max(1) as f64;
    let failed = share(summary.failed_base, summary.calls_base)
        .max(share(summary.failed_full, summary.calls_full));
    if failed > FAILED_MOST {
        comparison.not_judged = Some(format!(
            "{:.1} % of the calls of a run failed, more than {:.0} %",
            failed * 100.0,
            FAILED_MOST * 100.0
        ));
    }
    comparison.groups.push(summary);
    comparison.changes.extend(changes);
    for kind in kinds {
        let (summary, changes) = group(kind, sides, |row| row.kind == kind, args);
        comparison.groups.push(summary);
        comparison.changes.extend(changes);
    }
    comparison
}

fn read(path: &Path) -> Result<String> {
    std::fs::read_to_string(path).context(ReadFileSnafu { path })
}

fn table(path: &Path) -> Result<Table> {
    parse(&read(path)?).or_else(|reason| BadFileSnafu { path, reason }.fail())
}

/// Compares the runs that `args` names. Two runs without a call in common are an error, and so are
/// two that ran other commands.
pub fn compare(args: &CompareArgs) -> Result<Comparison> {
    let mut others = BTreeSet::new();
    for path in &args.others {
        others.extend(foreign(&read(path)?));
    }
    let mut base = table(&args.base)?;
    base.cut(args.base_first_window, args.head_secs, 0.0, &others);
    let mut full = Table::default();
    for path in &args.full {
        let mut one = table(path)?;
        if one.commands != base.commands {
            return UsageSnafu {
                message: format!(
                    "{} ran other commands than {}",
                    path.display(),
                    args.base.display()
                ),
            }
            .fail();
        }
        one.cut(
            args.full_first_window,
            args.head_secs,
            args.ramp_secs,
            &others,
        );
        full.rows.append(&mut one.rows);
    }
    let samples = match &args.series {
        Some(path) => {
            samples(&read(path)?).or_else(|reason| BadFileSnafu { path, reason }.fail())?
        }
        None => Vec::new(),
    };
    let base_keys: BTreeSet<Key<'_>> = base.rows.iter().map(key_of).collect();
    if !full.rows.iter().any(|row| base_keys.contains(&key_of(row))) {
        return UsageSnafu {
            message: "the two runs have no call in common, after what was left out",
        }
        .fail();
    }
    Ok(compared(&base, &full, &samples, args))
}

#[cfg(test)]
#[path = "compare.test.rs"]
mod tests;
