//! The ledger of hot entries: one chain of one held startup checkpoint, warmed into the sparse
//! cache by a hot fill, with the ranges the fill brought in.
//!
//! - **What the ledger holds** is counted from the entries' ranges, each chunk once, however
//!   many entries name it.
//! - **A hot job is allowed** when its key was not lost within the hour, was not let go as idle
//!   unless its template or checkpoint started since, and is held already or fits the budget with
//!   its cap.
//! - **A fill** replaces its entry's ranges. An entry whose fill found less than half of what it
//!   brought in last time still held is *lost*: it leaves the ledger, and its key is not allowed
//!   for an hour. Its chunks are left to the cache, whose own eviction took the rest.
//! - **A sweep** lets go an entry no pass derived for ten minutes, one whose template and
//!   checkpoint have not started for the idle span (counted from its first fill where neither
//!   has started since), then the longest unused while the ledger holds more than the budget. What it lets go is withdrawn from the cache, less the chunks a kept entry names.

use std::ops::Range;
use std::time::{Duration, Instant};

use agentrun_artifact_format::PUBLICATION_CHUNK_BYTES;
use agentrun_identity::ObjectDigest;
use agentrun_node_channel::records::backing::LogicalExtent;
use agentrun_node_channel::records::jobs::{HotOutcome, HotRange};

/// How long a finished hot job counts as held.
pub const HOT_HELD: Duration = Duration::from_secs(60 * 60);

/// How long a lost entry's key is not allowed.
pub const LOST_FOR: Duration = Duration::from_secs(60 * 60);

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

/// What a fill came to for the ledger.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filled {
    /// The entry holds what the fill brought in.
    Held,
    /// The entry held less than half of what it brought in last time: it left the ledger.
    Lost,
}

/// The ledger.
#[derive(Debug, Default)]
pub struct HotLedger {
    entries: Vec<HotEntry>,
    lost: ahash::AHashMap<String, Instant>,
    /// Each key let go as idle, with when, and when a pass derived it last.
    idle: ahash::AHashMap<String, (Instant, Instant)>,
}

impl HotLedger {
    /// The entries.
    pub fn entries(&self) -> &[HotEntry] {
        &self.entries
    }

    /// The bytes the entries hold, each chunk once.
    pub fn held_bytes(&self) -> u64 {
        bytes_of(&chunks(self.entries.iter().flat_map(|entry| &entry.ranges)))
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
    pub fn filled(
        &mut self,
        key: &str,
        starts: Vec<String>,
        outcome: &HotOutcome,
        now: Instant,
    ) -> Filled {
        let before = self.entries.iter().position(|entry| entry.key == key);
        if let Some(at) = before {
            let brought = self.entries[at].bytes;
            if outcome.held_bytes.saturating_mul(2) < brought {
                self.entries.remove(at);
                self.lost.insert(key.to_owned(), now + LOST_FOR);
                return Filled::Lost;
            }
        }
        let bytes = bytes_of(&chunks(&outcome.ranges));
        let first_filled = before.map_or(now, |at| self.entries[at].first_filled);
        let entry = HotEntry {
            key: key.to_owned(),
            ranges: outcome.ranges.clone(),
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
        Filled::Held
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
type Chunks = ahash::AHashMap<ObjectDigest, (HotRange, Vec<Range<u64>>)>;

fn chunks<'a>(ranges: impl IntoIterator<Item = &'a HotRange>) -> Chunks {
    let mut out: Chunks = ahash::AHashMap::new();
    for range in ranges {
        let runs = &mut out
            .entry(range.digest)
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

/// `ranges` less the chunks `kept` names, as ranges of whole chunks.
fn ranges_less(ranges: &[HotRange], kept: &Chunks) -> Vec<HotRange> {
    let mut out = Vec::new();
    for (digest, (range, runs)) in chunks(ranges) {
        let held: &[Range<u64>] = kept.get(&digest).map_or(&[], |(_, runs)| runs);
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
        if extents.is_empty() {
            continue;
        }
        out.push(HotRange {
            extents: extents
                .iter()
                .map(|run| {
                    let offset = run.start.saturating_mul(CHUNK).min(range.size);
                    LogicalExtent {
                        offset,
                        length: run_bytes(run, range.size),
                    }
                })
                .collect(),
            ..range
        });
    }
    out.sort_by_key(|range| range.digest);
    out
}

#[cfg(test)]
#[path = "hot.test.rs"]
mod tests;
