//! The ledger of hot entries: one chain of one held startup checkpoint, warmed into the sparse
//! cache by a hot fill, with the ranges the fill brought in.
//!
//! - **What the ledger holds** is what the sparse cache holds of the entries' ranges, each chunk
//!   once, however many entries name it. A look reads the cache's own records at most every
//!   [`LOOK_EVERY`]; an object that the store of complete objects holds counts as there and costs
//!   the budget nothing.
//! - **A hot job is allowed** when its key was not lost within the hour, was not let go as idle
//!   unless its template or checkpoint started since, and is held already or fits the budget with
//!   its cap.
//! - **A fill** replaces its entry's ranges. An entry of which a look finds less than half is
//!   *lost*: it leaves the ledger, and its key is not allowed for an hour. Its chunks are left to
//!   the cache, whose own eviction took the rest.
//! - **A sweep** lets go an entry no pass derived for ten minutes, one whose template and
//!   checkpoint have not started for the idle span (counted from its first fill where neither
//!   has started since), then the longest unused while the ledger holds more than the budget. What it lets go is withdrawn from the cache, less the chunks a kept entry names.
//! - **A restart** of the control process goes on with the ledger the last one kept in a file: what
//!   it brought in is still let go for its idle span and the budget. A file that does not read is an
//!   empty ledger.

use std::ops::Range;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agentrun_artifact_format::{ObjectName, PUBLICATION_CHUNK_BYTES};
use agentrun_metrics::LabelSet;
use agentrun_node_channel::records::backing::LogicalExtent;
use agentrun_node_channel::records::jobs::{HotOutcome, HotRange};

/// How long a finished hot job counts as held.
pub const HOT_HELD: Duration = Duration::from_secs(60 * 60);

/// How long a lost entry's key is not allowed.
pub const LOST_FOR: Duration = Duration::from_secs(60 * 60);

/// The least time from one look at what the stores hold of the entries to the next.
pub const LOOK_EVERY: Duration = Duration::from_secs(10);

/// How long an entry no pass derives stays.
pub const UNDERIVED_FOR: Duration = Duration::from_secs(10 * 60);

const CHUNK: u64 = PUBLICATION_CHUNK_BYTES as u64;

/// One entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotEntry {
    /// Its job's key.
    pub key: String,
    /// What its last fill brought into the cache.
    pub ranges: Vec<HotRange>,
    /// The bytes of those ranges.
    pub bytes: u64,
    /// What of it the sparse cache holds, as the last look found; its ranges until then.
    pub here: Vec<HotRange>,
    /// The bytes of its plan that its cap left out.
    pub cut_bytes: u64,
    /// The references whose starts use it: its template's and its checkpoint's.
    pub starts: Vec<String>,
    /// The last pass that derived it.
    pub derived: Instant,
    /// Its first fill, kept by those that renew it: with no start since, its idle span counts
    /// from then.
    pub first_filled: Instant,
    /// Its last fill.
    pub filled: Instant,
}

/// Why a hot job is not allowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Lost within the hour.
    Lost,
    /// Let go as idle, and nothing of it started since.
    Idle,
    /// Not held, and the ledger has no room for its cap.
    Budget,
}

/// Why an entry went.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, LabelSet)]
#[label(name = "reason")]
pub enum Gone {
    /// No pass derived it for ten minutes.
    Underived,
    /// Nothing of it started for the idle span.
    Idle,
    /// The ledger held more than its budget.
    Budget,
}

/// An entry the sweep let go, and what of it is withdrawn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LetGo {
    pub key: String,
    pub why: Gone,
    /// The bytes it held.
    pub bytes: u64,
    /// Its chunks no kept entry names.
    pub withdraw: Vec<HotRange>,
}

/// What a look found of one object.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Here {
    /// The store of complete objects holds it whole.
    Whole,
    /// The sparse cache holds these runs of the chunks asked for.
    Chunks(Vec<Range<u64>>),
}

/// An entry that was lost.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lost {
    pub key: String,
    /// What it had brought in.
    pub bytes: u64,
    /// What of it was still there.
    pub here: u64,
}

/// The clock of the process beside the clock of the ledger's file.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    now: Instant,
    wall: SystemTime,
}

impl Clock {
    /// Both clocks now.
    pub fn now() -> Self {
        Clock {
            now: Instant::now(),
            wall: SystemTime::now(),
        }
    }

    /// The milliseconds since the epoch at `at`.
    fn kept(&self, at: Instant) -> u64 {
        let wall = match at.checked_duration_since(self.now) {
            Some(ahead) => self.wall.checked_add(ahead),
            None => self.wall.checked_sub(self.now.duration_since(at)),
        };
        wall.and_then(|wall| wall.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |since| {
                u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
            })
    }

    /// The instant that was kept as `millis`; now where this process's clock cannot name it.
    fn instant(&self, millis: u64) -> Instant {
        let wall = UNIX_EPOCH + Duration::from_millis(millis);
        match wall.duration_since(self.wall) {
            Ok(ahead) => self.now.checked_add(ahead),
            Err(behind) => self.now.checked_sub(behind.duration()),
        }
        .unwrap_or(self.now)
    }
}

/// The ledger's file. Times are milliseconds since the epoch.
#[derive(Debug, Default, serde::Serialize, serde::Deserialize)]
struct KeptLedger {
    entries: Vec<KeptEntry>,
    lost: Vec<(String, u64)>,
    idle: Vec<(String, u64)>,
    /// The last start of each reference an entry names.
    starts: Vec<(String, u64)>,
}

#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct KeptEntry {
    key: String,
    ranges: Vec<HotRange>,
    cut_bytes: u64,
    starts: Vec<String>,
    first_filled: u64,
    filled: u64,
}

/// The ledger.
#[derive(Debug, Default)]
pub struct HotLedger {
    entries: Vec<HotEntry>,
    lost: ahash::AHashMap<String, Instant>,
    /// Each key let go as idle, with when, and when a pass derived it last.
    idle: ahash::AHashMap<String, (Instant, Instant)>,
    /// Whether what its file keeps changed since it was last asked for.
    changed: bool,
}

impl HotLedger {
    /// The ledger that `bytes` keep, with the last start of each reference its entries name: what
    /// [`HotLedger::kept`] answered. Every entry counts as derived now, and as there until a look.
    pub fn of_kept(
        bytes: &[u8],
        clock: Clock,
    ) -> Result<(HotLedger, Vec<(String, Instant)>), serde_json::Error> {
        let kept: KeptLedger = serde_json::from_slice(bytes)?;
        let at = |times: Vec<(String, u64)>| {
            let times = times.into_iter();
            times.map(|(key, millis)| (key, clock.instant(millis)))
        };
        let entries = kept.entries.into_iter().map(|entry| HotEntry {
            bytes: bytes_of(&chunks(&entry.ranges)),
            here: entry.ranges.clone(),
            key: entry.key,
            ranges: entry.ranges,
            cut_bytes: entry.cut_bytes,
            starts: entry.starts,
            derived: clock.now,
            first_filled: clock.instant(entry.first_filled),
            filled: clock.instant(entry.filled),
        });
        let ledger = HotLedger {
            entries: entries.collect(),
            lost: at(kept.lost).collect(),
            idle: at(kept.idle)
                .map(|(key, idle)| (key, (idle, clock.now)))
                .collect(),
            changed: false,
        };
        Ok((ledger, at(kept.starts).collect()))
    }

    /// What its file keeps, with each entry's last start from `last_start`.
    pub fn kept(
        &self,
        clock: Clock,
        last_start: impl Fn(&str) -> Option<Instant>,
    ) -> Result<Vec<u8>, serde_json::Error> {
        let mut references: Vec<&String> = self
            .entries
            .iter()
            .flat_map(|entry| &entry.starts)
            .collect();
        references.sort();
        references.dedup();
        serde_json::to_vec(&KeptLedger {
            entries: self
                .entries
                .iter()
                .map(|entry| KeptEntry {
                    key: entry.key.clone(),
                    ranges: entry.ranges.clone(),
                    cut_bytes: entry.cut_bytes,
                    starts: entry.starts.clone(),
                    first_filled: clock.kept(entry.first_filled),
                    filled: clock.kept(entry.filled),
                })
                .collect(),
            lost: self
                .lost
                .iter()
                .map(|(key, until)| (key.clone(), clock.kept(*until)))
                .collect(),
            idle: self
                .idle
                .iter()
                .map(|(key, (at, _))| (key.clone(), clock.kept(*at)))
                .collect(),
            starts: references
                .into_iter()
                .filter_map(|name| Some((name.clone(), clock.kept(last_start(name)?))))
                .collect(),
        })
    }

    /// Whether what its file keeps changed since the last call.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    /// Each object the entries name, with the runs of its chunks they name: what a look looks for.
    pub fn named(&self) -> Vec<(HotRange, Vec<Range<u64>>)> {
        let ranges = self.entries.iter().flat_map(|entry| &entry.ranges);
        chunks(ranges).into_values().collect()
    }

    /// Takes in what a look at `now` found of the objects [`HotLedger::named`] answered, and
    /// answers the entries it lost by that. An object the look could not tell of leaves the
    /// entries that name it as they were.
    pub fn looked(&mut self, found: &ahash::AHashMap<ObjectName, Here>, now: Instant) -> Vec<Lost> {
        let mut lost = Vec::new();
        self.entries.retain_mut(|entry| {
            let (mut held, mut here) = (0u64, Vec::new());
            for (name, (range, runs)) in chunks(&entry.ranges) {
                let bytes = |runs: &[Range<u64>]| {
                    let runs = runs.iter().map(|run| run_bytes(run, range.size));
                    runs.fold(0u64, u64::saturating_add)
                };
                match found.get(&name) {
                    None => return true,
                    Some(Here::Whole) => held = held.saturating_add(bytes(&runs)),
                    Some(Here::Chunks(present)) => {
                        let runs = both(&runs, present);
                        held = held.saturating_add(bytes(&runs));
                        here.push(of_runs(&range, &runs));
                    }
                }
            }
            if held.saturating_mul(2) >= entry.bytes {
                entry.here = here;
                return true;
            }
            lost.push(Lost {
                key: entry.key.clone(),
                bytes: entry.bytes,
                here: held,
            });
            false
        });
        for entry in &lost {
            self.lost.insert(entry.key.clone(), now + LOST_FOR);
            self.changed = true;
        }
        lost
    }

    /// The entries.
    pub fn entries(&self) -> &[HotEntry] {
        &self.entries
    }

    /// The bytes the sparse cache holds of the entries, each chunk once.
    pub fn held_bytes(&self) -> u64 {
        bytes_of(&chunks(self.entries.iter().flat_map(|entry| &entry.here)))
    }

    /// The bytes of the entries' plans that their caps left out.
    pub fn cut_bytes(&self) -> u64 {
        self.entries.iter().map(|entry| entry.cut_bytes).sum()
    }

    /// Whether the hot job `key` may run at `now`, with `cap` bytes at most, under `budget`;
    /// `started_since(at)` answers whether its template or checkpoint started after `at`.
    pub fn admit(
        &mut self,
        key: &str,
        cap: u64,
        budget: u64,
        now: Instant,
        started_since: impl Fn(Instant) -> bool,
    ) -> Result<(), Refused> {
        self.lost.retain(|_, until| *until > now);
        if self.lost.contains_key(key) {
            return Err(Refused::Lost);
        }
        if let Some((at, _)) = self.idle.get(key).copied() {
            if !started_since(at) {
                return Err(Refused::Idle);
            }
            self.idle.remove(key);
        }
        if self.entries.iter().any(|entry| entry.key == key) {
            return Ok(());
        }
        if self.held_bytes().saturating_add(cap) > budget {
            return Err(Refused::Budget);
        }
        Ok(())
    }

    /// Marks the entries of `keys` derived at `now`.
    pub fn derived<'a>(&mut self, keys: impl IntoIterator<Item = &'a str>, now: Instant) {
        for key in keys {
            if let Some(entry) = self.entries.iter_mut().find(|entry| entry.key == key) {
                entry.derived = now;
            } else if let Some((_, derived)) = self.idle.get_mut(key) {
                *derived = now;
            }
        }
    }

    /// Records the fill of `key` at `now`, its entry used by the starts of `starts`.
    pub fn filled(&mut self, key: &str, starts: Vec<String>, outcome: &HotOutcome, now: Instant) {
        let before = self.entries.iter().position(|entry| entry.key == key);
        let bytes = bytes_of(&chunks(&outcome.ranges));
        let first_filled = before.map_or(now, |at| self.entries[at].first_filled);
        let entry = HotEntry {
            key: key.to_owned(),
            ranges: outcome.ranges.clone(),
            here: outcome.ranges.clone(),
            bytes,
            cut_bytes: outcome.cut_bytes,
            starts,
            derived: now,
            first_filled,
            filled: now,
        };
        match before {
            Some(at) => self.entries[at] = entry,
            None => self.entries.push(entry),
        }
        self.changed = true;
    }

    /// Lets go, at `now`: each entry no pass derived for [`UNDERIVED_FOR`]; each whose
    /// first fill and its starts' last, from `last_start`, are both `idle` ago; then the longest
    /// unused while the ledger holds more than `budget`. A key let go as idle is
    /// forgotten once no pass derived it for [`UNDERIVED_FOR`].
    pub fn sweep(
        &mut self,
        now: Instant,
        budget: u64,
        idle: Duration,
        last_start: impl Fn(&[String]) -> Option<Instant>,
    ) -> Vec<LetGo> {
        self.idle
            .retain(|_, (_, derived)| now.saturating_duration_since(*derived) < UNDERIVED_FOR);
        let mut gone: Vec<(HotEntry, Gone)> = Vec::new();
        let used = |entry: &HotEntry| -> Instant {
            last_start(&entry.starts).map_or(entry.filled, |start| start.max(entry.filled))
        };
        let mut kept = Vec::with_capacity(self.entries.len());
        for entry in std::mem::take(&mut self.entries) {
            let since = last_start(&entry.starts)
                .map_or(entry.first_filled, |start| start.max(entry.first_filled));
            if now.saturating_duration_since(entry.derived) >= UNDERIVED_FOR {
                gone.push((entry, Gone::Underived));
            } else if now.saturating_duration_since(since) >= idle {
                self.idle.insert(entry.key.clone(), (now, now));
                gone.push((entry, Gone::Idle));
            } else {
                kept.push(entry);
            }
        }
        self.entries = kept;
        while self.held_bytes() > budget {
            let Some(at) = self
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, entry)| used(entry))
                .map(|(at, _)| at)
            else {
                break;
            };
            let entry = self.entries.remove(at);
            gone.push((entry, Gone::Budget));
        }
        self.changed |= !gone.is_empty();
        let kept = chunks(self.entries.iter().flat_map(|entry| &entry.ranges));
        gone.into_iter()
            .map(|(entry, why)| LetGo {
                withdraw: ranges_less(&entry.ranges, &kept),
                bytes: entry.bytes,
                key: entry.key,
                why,
            })
            .collect()
    }
}

impl HotLedger {
    /// `ranges` less the chunks a kept entry names.
    pub fn unnamed(&self, ranges: &[HotRange]) -> Vec<HotRange> {
        let kept = chunks(self.entries.iter().flat_map(|entry| &entry.ranges));
        ranges_less(ranges, &kept)
    }
}

/// The chunks `ranges` name, by object: its range and size, its chunk runs merged.
type Chunks = ahash::AHashMap<ObjectName, (HotRange, Vec<Range<u64>>)>;

fn chunks<'a>(ranges: impl IntoIterator<Item = &'a HotRange>) -> Chunks {
    let mut out: Chunks = ahash::AHashMap::new();
    for range in ranges {
        let runs = &mut out
            .entry(range.name)
            .or_insert_with(|| (range.clone(), Vec::new()))
            .1;
        for extent in &range.extents {
            if extent.length == 0 {
                continue;
            }
            let end = extent.offset.saturating_add(extent.length).min(range.size);
            if extent.offset >= end {
                continue;
            }
            runs.push(extent.offset / CHUNK..end.div_ceil(CHUNK));
        }
    }
    for (_, runs) in out.values_mut() {
        runs.sort_by_key(|run| run.start);
        let mut merged: Vec<Range<u64>> = Vec::with_capacity(runs.len());
        for run in runs.drain(..) {
            match merged.last_mut() {
                Some(last) if run.start <= last.end => last.end = last.end.max(run.end),
                _ => merged.push(run),
            }
        }
        *runs = merged;
    }
    out
}

/// The bytes of chunks `run` of an object of `size` bytes.
fn run_bytes(run: &Range<u64>, size: u64) -> u64 {
    let start = run.start.saturating_mul(CHUNK).min(size);
    let end = run.end.saturating_mul(CHUNK).min(size);
    end - start
}

fn bytes_of(chunks: &Chunks) -> u64 {
    chunks
        .values()
        .flat_map(|(range, runs)| runs.iter().map(|run| run_bytes(run, range.size)))
        .fold(0u64, u64::saturating_add)
}

/// The chunks `runs` of the object `range` names.
fn of_runs(range: &HotRange, runs: &[Range<u64>]) -> HotRange {
    HotRange {
        extents: runs
            .iter()
            .map(|run| LogicalExtent {
                offset: run.start.saturating_mul(CHUNK).min(range.size),
                length: run_bytes(run, range.size),
            })
            .collect(),
        ..range.clone()
    }
}

/// What both `one` and `other` name: runs in order, neither overlapping itself.
fn both(one: &[Range<u64>], other: &[Range<u64>]) -> Vec<Range<u64>> {
    let (mut out, mut rest) = (Vec::new(), other);
    for run in one {
        while let Some((next, after)) = rest.split_first() {
            let (start, end) = (run.start.max(next.start), run.end.min(next.end));
            if start < end {
                out.push(start..end);
            }
            if next.end > run.end {
                break;
            }
            rest = after;
        }
    }
    out
}

/// `ranges` less the chunks `kept` names, as ranges of whole chunks.
fn ranges_less(ranges: &[HotRange], kept: &Chunks) -> Vec<HotRange> {
    let mut out = Vec::new();
    for (name, (range, runs)) in chunks(ranges) {
        let held: &[Range<u64>] = kept.get(&name).map_or(&[], |(_, runs)| runs);
        let mut extents = Vec::new();
        for run in runs {
            let mut start = run.start;
            for other in held
                .iter()
                .filter(|other| other.start < run.end && run.start < other.end)
            {
                if other.start > start {
                    extents.push(start..other.start);
                }
                start = start.max(other.end);
            }
            if start < run.end {
                extents.push(start..run.end);
            }
        }
        if !extents.is_empty() {
            out.push(of_runs(&range, &extents));
        }
    }
    out.sort_by_key(|range| range.name);
    out
}

#[cfg(test)]
#[path = "hot.test.rs"]
mod tests;
