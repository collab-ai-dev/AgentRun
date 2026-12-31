//! The read record a restore keeps: the pages its guest read first, in the order it read them.
//!
//! Recording is lock-free: one atomic add claims a slot and one store fills it, the first page in
//! 48 bits and the count in 16 (a longer read is recorded as its first 65,535 pages). The slots
//! come in segments of 512, each allocated by the first read that reaches it, up to 16,384 slots;
//! a read past them is not recorded. A full record costs one load.
//!
//! A device that plays a plan back records behind it: the plan's pages come first, in the plan's
//! order, whether or not the playback ends, and a read of them takes no slot. So what one restore
//! played back is not lost to the next.
//!
//! [`ReadRecord::runs`] normalizes what was recorded: first-read order, each page once, clipped to
//! the image, a run joined to the one before it where they touch, at most 16,384 runs.

use std::ops::Range;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use agentrun_artifact_format::{MAX_MEMORY_PREFETCH, PageRun};

/// The slots of one segment.
pub const SEGMENT_SLOTS: usize = 512;
/// The slots of a record.
pub const RECORD_SLOTS: usize = 16_384;
/// The segments of a record.
const SEGMENTS: usize = RECORD_SLOTS / SEGMENT_SLOTS;
/// The bits of a slot that hold the count.
const COUNT_BITS: u32 = 16;
/// The longest read one slot records.
const MAX_COUNT: u64 = (1 << COUNT_BITS) - 1;
/// The largest first page a slot holds.
const MAX_FIRST: u64 = (1 << (64 - COUNT_BITS)) - 1;

type Segment = Box<[AtomicU64]>;

/// The pages a guest read first, in order.
#[derive(Debug)]
pub struct ReadRecord {
    pages: u64,
    /// What the device plays back, in that order.
    plan: Vec<PageRun>,
    /// The same pages in the image's order, runs that touch joined.
    planned: Vec<Range<u64>>,
    next: AtomicUsize,
    segments: [OnceLock<Segment>; SEGMENTS],
}

impl ReadRecord {
    /// An empty record of an image of `pages` pages.
    pub fn new(pages: u64) -> Self {
        ReadRecord::behind(pages, &[])
    }

    /// A record of an image of `pages` pages whose device plays back `plan`, no read yet.
    pub fn behind(pages: u64, plan: &[Range<u64>]) -> Self {
        let mut sorted = plan.to_vec();
        sorted.retain(|run| !run.is_empty());
        sorted.sort_unstable_by_key(|run| run.start);
        let mut planned: Vec<Range<u64>> = Vec::with_capacity(sorted.len());
        for run in sorted {
            match planned.last_mut() {
                Some(last) if run.start <= last.end => last.end = last.end.max(run.end),
                _ => planned.push(run),
            }
        }
        ReadRecord {
            pages,
            plan: (plan.iter())
                .map(|run| PageRun {
                    first_page: run.start,
                    pages: run.end.saturating_sub(run.start),
                })
                .collect(),
            planned,
            next: AtomicUsize::new(0),
            segments: std::array::from_fn(|_| OnceLock::new()),
        }
    }

    /// What the device plays back, in that order.
    pub fn plan(&self) -> &[PageRun] {
        &self.plan
    }

    /// Whether the plan has every page of a read of `count` pages from `first`.
    fn is_planned(&self, first: u64, count: u64) -> bool {
        let end = first.saturating_add(count).min(self.pages);
        let at = self.planned.partition_point(|run| run.start <= first);
        (at.checked_sub(1).and_then(|at| self.planned.get(at))).is_some_and(|run| run.end >= end)
    }

    /// Records a read of `count` pages from `first`; a read of no page, one that starts past the
    /// image, one of pages that are all the plan's, and one past the record's last slot are not
    /// recorded.
    pub fn record(&self, first: u64, count: u64) {
        if count == 0 || first >= self.pages || first > MAX_FIRST {
            return;
        }
        if self.full() || self.is_planned(first, count) {
            return;
        }
        let slot = self.next.fetch_add(1, Ordering::Relaxed);
        if slot >= RECORD_SLOTS {
            return;
        }
        let segment = self.segments[slot / SEGMENT_SLOTS]
            .get_or_init(|| (0..SEGMENT_SLOTS).map(|_| AtomicU64::new(0)).collect());
        segment[slot % SEGMENT_SLOTS].store(
            (first << COUNT_BITS) | count.min(MAX_COUNT),
            Ordering::Release,
        );
    }

    /// The reads recorded so far, the full record's included and the plan's not; the measure of
    /// its growth.
    pub fn reads(&self) -> usize {
        self.next.load(Ordering::Relaxed).min(RECORD_SLOTS)
    }

    /// Whether the record has no slot left.
    pub fn full(&self) -> bool {
        self.next.load(Ordering::Relaxed) >= RECORD_SLOTS
    }

    /// The recorded slots in order, each `(first, count)`; a slot claimed and not yet filled is
    /// skipped.
    fn slots(&self) -> impl Iterator<Item = (u64, u64)> + '_ {
        (0..self.reads()).filter_map(|slot| {
            let value = self.segments[slot / SEGMENT_SLOTS]
                .get()?
                .get(slot % SEGMENT_SLOTS)?
                .load(Ordering::Acquire);
            (value != 0).then_some((value >> COUNT_BITS, value & MAX_COUNT))
        })
    }

    /// The record normalized: the plan, then first-read order, each page once, clipped to the
    /// image, a run joined to the one before it where they touch, at most [`MAX_MEMORY_PREFETCH`]
    /// runs.
    pub fn runs(&self) -> Vec<PageRun> {
        self.runs_at_most(MAX_MEMORY_PREFETCH)
    }

    /// The record normalized as [`ReadRecord::runs`] normalizes it, at most `most` runs: a
    /// record of a disk's blocks is bound by its chain's prefetch list.
    pub fn runs_at_most(&self, most: usize) -> Vec<PageRun> {
        self.runs_after(&[], most)
    }

    /// The runs of `earlier`, a record of the same image, and then what this one has beside them,
    /// normalized as [`ReadRecord::runs_at_most`] normalizes them.
    pub fn runs_after(&self, earlier: &[PageRun], most: usize) -> Vec<PageRun> {
        let known = (earlier.iter().chain(&self.plan)).map(|run| (run.first_page, run.pages));
        self.normalized(known.chain(self.slots()), most)
    }

    fn normalized(&self, reads: impl Iterator<Item = (u64, u64)>, most: usize) -> Vec<PageRun> {
        let mut seen = PageBits::new(self.pages);
        let mut runs: Vec<PageRun> = Vec::new();
        for (first, count) in reads {
            let end = first.saturating_add(count).min(self.pages);
            let mut page = first;
            while page < end {
                // The next page not yet seen, then the run of pages not seen from it.
                while page < end && seen.get(page) {
                    page += 1;
                }
                let start = page;
                while page < end && !seen.get(page) {
                    seen.set(page);
                    page += 1;
                }
                if start == page {
                    continue;
                }
                match runs.last_mut() {
                    Some(last) if last.first_page + last.pages == start => {
                        last.pages += page - start;
                    }
                    _ => {
                        if runs.len() == most {
                            return runs;
                        }
                        runs.push(PageRun {
                            first_page: start,
                            pages: page - start,
                        });
                    }
                }
            }
        }
        runs
    }
}

/// One bit for each page of an image.
struct PageBits(Vec<u64>);

impl PageBits {
    fn new(pages: u64) -> Self {
        PageBits(vec![0; usize::try_from(pages.div_ceil(64)).unwrap_or(0)])
    }

    fn get(&self, page: u64) -> bool {
        usize::try_from(page / 64)
            .ok()
            .and_then(|word| self.0.get(word))
            .is_some_and(|word| word >> (page % 64) & 1 == 1)
    }

    fn set(&mut self, page: u64) {
        if let Some(word) = usize::try_from(page / 64)
            .ok()
            .and_then(|word| self.0.get_mut(word))
        {
            *word |= 1 << (page % 64);
        }
    }
}

#[cfg(test)]
#[path = "reads.test.rs"]
mod tests;
