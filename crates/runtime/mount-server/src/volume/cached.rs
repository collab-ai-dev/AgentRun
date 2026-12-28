//! What a cache file holds of its file, by parts of 1 MiB.
//!
//! A part that is [`Part::Missing`] is read from the object that the file's [`Base`] names, on
//! its first use. One that a client wrote is the file's own, and an upload sends it; the store
//! can copy the others from the base.

use std::ops::Range;

use tokio::sync::watch;

use super::fetch::Progress;
use crate::store::Tag;

/// The parts that a file is cut into, all of this size but the last one. A first use of a file
/// reads one of them from the store.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Grid(pub(super) u64);

impl Default for Grid {
    fn default() -> Self {
        Grid(1 << 20)
    }
}

impl Grid {
    /// The parts that `length` bytes at `offset` are in.
    pub(super) fn over(self, offset: u64, length: u64) -> Range<usize> {
        let part = |at: u64| usize::try_from(at).unwrap_or(usize::MAX);
        let first = part(offset / self.0);
        if length == 0 {
            return first..first;
        }
        first..part(offset.saturating_add(length).div_ceil(self.0))
    }

    /// The offset of part `at`.
    pub(super) fn start(self, at: usize) -> u64 {
        at as u64 * self.0
    }

    /// How many bytes of a file of `size` part `at` has.
    pub(super) fn length(self, at: usize, size: u64) -> usize {
        let length = self.0.min(size.saturating_sub(self.start(at)));
        usize::try_from(length).unwrap_or(0)
    }
}

/// The most parts that a client which reads on and on has fetched before it asks for them.
pub(super) const AHEAD_MOST: usize = 64;

/// How far before and after the furthest part it asked for a read still belongs to a run: a client
/// sends the calls of one run beside each other.
const RUN_BEFORE: usize = 16;
const RUN_AFTER: usize = 4;

/// Where one part of a file is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    /// In the file's base alone.
    Missing,
    /// In the cache as it is in the base.
    Held,
    /// In the cache alone.
    Own,
    /// As [`Part::Own`], and unchanged since the last upload of the file began.
    Sent,
}

/// The object that has the bytes of a file which its cache lacks. Every part that is
/// [`Part::Missing`] or [`Part::Held`] has them up to `limit`, and zeros from there on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Base {
    /// Its key, where that is not the file's: the one the file was renamed from.
    pub(super) key: Option<Box<str>>,
    pub(super) etag: Option<Tag>,
    pub(super) size: u64,
    /// How many of its bytes are the file's: there the file was cut.
    pub(super) limit: u64,
}

/// Parts of a file on their way from the store.
#[derive(Debug)]
pub(super) struct Coming {
    pub(super) parts: Range<usize>,
    pub(super) progress: watch::Receiver<Progress>,
}

/// A file's place in the cache. The cache file is made with the first byte that it holds.
#[derive(Debug)]
pub(super) struct Cached {
    /// The cache file's name.
    pub(super) id: u64,
    /// The cache file is there, as long as the file.
    pub(super) made: bool,
    /// The map beside it, for the next server, says which parts are there.
    pub(super) mapped: bool,
    /// How often the base was replaced by another writer's: a fetch from an earlier one is void.
    pub(super) epoch: u32,
    /// A part that is missing may have bytes of an earlier base in the cache file.
    pub(super) stale: bool,
    /// The shortest that the file was since its last upload began.
    pub(super) cut: u64,
    pub(super) coming: Vec<Coming>,
    pub(super) grid: Grid,
    parts: Vec<Part>,
    missing: usize,
    /// The part after the furthest one that a read asked for, and how many parts beyond it the
    /// next one has fetched.
    edge: usize,
    window: usize,
}

impl Cached {
    /// A place for a file of `size` bytes, every part of it `part`.
    pub(super) fn new(id: u64, grid: Grid, size: u64, part: Part) -> Cached {
        let count = grid.over(0, size).len();
        Cached {
            id,
            made: false,
            mapped: false,
            epoch: 0,
            stale: false,
            cut: u64::MAX,
            coming: Vec::new(),
            grid,
            parts: vec![part; count],
            missing: if part == Part::Missing { count } else { 0 },
            edge: 0,
            window: 0,
        }
    }

    /// The number of parts.
    pub(super) fn count(&self) -> usize {
        self.parts.len()
    }

    pub(super) fn part(&self, at: usize) -> Option<Part> {
        self.parts.get(at).copied()
    }

    pub(super) fn is_whole(&self) -> bool {
        self.missing == 0
    }

    /// Whether a part of `parts` is the file's own.
    pub(super) fn owns(&self, parts: Range<usize>) -> bool {
        let own = |part: &Part| matches!(part, Part::Own | Part::Sent);
        self.within(parts).iter().any(own)
    }

    pub(super) fn first_missing(&self, parts: Range<usize>) -> Option<usize> {
        let from = parts.start;
        let mut within = self.within(parts).iter();
        let at = within.position(|part| *part == Part::Missing)?;
        Some(from + at)
    }

    /// The first run of parts of `parts` that are missing and not on their way.
    pub(super) fn first_absent(&self, parts: Range<usize>) -> Option<Range<usize>> {
        let absent = |at: &usize| {
            self.part(*at) == Some(Part::Missing)
                && !self.coming.iter().any(|coming| coming.parts.contains(at))
        };
        let end = parts.end.min(self.parts.len());
        let first = (parts.start..end).find(absent)?;
        let last = (first..end).find(|at| !absent(at));
        Some(first..last.unwrap_or(end))
    }

    fn within(&self, parts: Range<usize>) -> &[Part] {
        let end = parts.end.min(self.parts.len());
        self.parts.get(parts.start.min(end)..end).unwrap_or(&[])
    }

    pub(super) fn set(&mut self, parts: Range<usize>, part: Part) {
        let end = parts.end.min(self.parts.len());
        for held in &mut self.parts[parts.start.min(end)..end] {
            self.missing -= usize::from(*held == Part::Missing);
            self.missing += usize::from(part == Part::Missing);
            *held = part;
        }
    }

    /// Has every part that is `from` be `to`.
    pub(super) fn turn(&mut self, from: Part, to: Part) {
        for at in 0..self.parts.len() {
            if self.parts[at] == from {
                self.set(at..at + 1, to);
            }
        }
    }

    /// The file has `size` bytes from now on: a part it did not have is its own, and zeros.
    pub(super) fn resize(&mut self, size: u64) {
        self.cut = self.cut.min(size);
        let count = self.grid.over(0, size).len();
        while self.parts.len() > count {
            self.missing -= usize::from(self.parts.pop() == Some(Part::Missing));
        }
        self.parts.resize(count, Part::Own);
        self.edge = self.edge.min(count);
    }

    /// Records that a read asks for `parts`; answers up to which part to fetch. A read that goes
    /// on where the ones before it were has more fetched each time, `most` parts at last, and any
    /// other one has what it asks for.
    pub(super) fn ahead(&mut self, parts: &Range<usize>, most: usize) -> usize {
        let is_run = parts.start <= self.edge + RUN_AFTER && parts.start + RUN_BEFORE >= self.edge;
        if !is_run {
            self.window = 0;
            self.edge = parts.end;
        } else if parts.end > self.edge {
            if self.edge > 0 {
                self.window = (self.window * 2).max(2).min(most);
            }
            self.edge = parts.end;
        }
        (parts.end + self.window).min(self.parts.len())
    }

    /// The fewest parts that a fetch ahead of a read is worth.
    pub(super) fn worth(&self) -> usize {
        self.window / 4
    }

    /// How many bytes of a file of `size` are in the parts that the cache has.
    pub(super) fn held(&self, size: u64) -> u64 {
        let held = (self.parts.len() - self.missing) as u64 * self.grid.0;
        match self.parts.split_last() {
            Some((last, others)) if *last != Part::Missing => {
                held - self.grid.0 + self.grid.length(others.len(), size) as u64
            }
            _ => held,
        }
    }

    /// The map of the parts for the next server: a byte for each.
    pub(super) fn map(&self) -> Vec<u8> {
        let byte = |part: &Part| if *part == Part::Missing { b'0' } else { b'1' };
        self.parts.iter().map(byte).collect()
    }

    /// The place of a file of `size` bytes as `map` says it: a part the cache has counts as the
    /// file's own, and so does one from `limit` on, which no base has.
    pub(super) fn read_map(id: u64, grid: Grid, size: u64, limit: u64, map: &[u8]) -> Cached {
        let mut cached = Cached::new(id, grid, size, Part::Own);
        for at in 0..cached.count() {
            if grid.start(at) < limit && map.get(at) != Some(&b'1') {
                cached.set(at..at + 1, Part::Missing);
            }
        }
        cached.mapped = true;
        cached
    }
}

#[cfg(test)]
#[path = "cached.test.rs"]
mod tests;
