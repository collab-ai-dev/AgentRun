//! Sets of pages many tasks read and change at once: the pages removed (discarded by the guest)
//! and the pages served. Atomic 64-bit words, read relaxed; the order that matters is taken by
//! the install lock around them.

use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_artifact_format::GenerationBitmap;

use crate::error::{PagerError, Result};

/// A set of an image's pages.
#[derive(Debug)]
pub struct PageSet {
    pages: u64,
    words: Box<[AtomicU64]>,
}

impl PageSet {
    /// An empty set of `pages` pages.
    pub fn new(pages: u64) -> Self {
        let words = (0..pages.div_ceil(64)).map(|_| AtomicU64::new(0)).collect();
        PageSet { pages, words }
    }

    /// The image's pages.
    pub fn pages(&self) -> u64 {
        self.pages
    }

    fn clip(&self, range: Range<u64>) -> Range<u64> {
        range.start.min(self.pages)..range.end.min(self.pages)
    }

    /// Applies `f(word index, mask)` to each word `range` touches.
    fn each_word(range: Range<u64>, mut f: impl FnMut(usize, u64)) {
        let mut page = range.start;
        while page < range.end {
            let word = page / 64;
            let bit = page % 64;
            let take = (64 - bit).min(range.end - page);
            let mask = if take == 64 {
                u64::MAX
            } else {
                ((1u64 << take) - 1) << bit
            };
            f(word as usize, mask);
            page += take;
        }
    }

    /// Adds `range`.
    pub fn insert(&self, range: Range<u64>) {
        PageSet::each_word(self.clip(range), |w, mask| {
            if let Some(word) = self.words.get(w) {
                word.fetch_or(mask, Ordering::Relaxed);
            }
        });
    }

    /// Adds the pages of `range` that `other`, a set over the same image, does not hold.
    pub fn insert_unless(&self, range: Range<u64>, other: &PageSet) {
        PageSet::each_word(self.clip(range), |w, mask| {
            if let (Some(word), Some(held)) = (self.words.get(w), other.words.get(w)) {
                word.fetch_or(mask & !held.load(Ordering::Relaxed), Ordering::Relaxed);
            }
        });
    }

    /// Removes `range`.
    pub fn remove(&self, range: Range<u64>) {
        PageSet::each_word(self.clip(range), |w, mask| {
            if let Some(word) = self.words.get(w) {
                word.fetch_and(!mask, Ordering::Relaxed);
            }
        });
    }

    /// Whether `page` is in the set.
    pub fn contains(&self, page: u64) -> bool {
        page < self.pages
            && self
                .words
                .get((page / 64) as usize)
                .is_some_and(|w| w.load(Ordering::Relaxed) & (1 << (page % 64)) != 0)
    }

    /// Whether any page of `range` is in the set, checked word by word.
    pub fn any_in(&self, range: Range<u64>) -> bool {
        let mut any = false;
        PageSet::each_word(self.clip(range), |w, mask| {
            any |= self
                .words
                .get(w)
                .is_some_and(|word| word.load(Ordering::Relaxed) & mask != 0);
        });
        any
    }

    /// The first page of `range` in the set.
    pub fn first_in(&self, range: Range<u64>) -> Option<u64> {
        let range = self.clip(range);
        let mut page = range.start;
        while page < range.end {
            let word = self
                .words
                .get((page / 64) as usize)
                .map_or(0, |w| w.load(Ordering::Relaxed))
                >> (page % 64);
            if word != 0 {
                let found = page + u64::from(word.trailing_zeros());
                return (found < range.end).then_some(found);
            }
            page = (page / 64 + 1) * 64;
        }
        None
    }

    /// The pages of the set from `page` on, one after another, at most `limit`.
    pub fn run_from(&self, page: u64, limit: u64) -> u64 {
        let end = page.saturating_add(limit).min(self.pages);
        let mut at = page;
        while at < end {
            let word = self.words.get((at / 64) as usize);
            let set = word.map_or(0, |w| w.load(Ordering::Relaxed)) >> (at % 64);
            let run = u64::from(set.trailing_ones());
            at += run;
            if !at.is_multiple_of(64) || run == 0 {
                break;
            }
        }
        at.min(end).saturating_sub(page)
    }

    /// The pages in the set.
    pub fn count(&self) -> u64 {
        self.words
            .iter()
            .map(|w| u64::from(w.load(Ordering::Relaxed).count_ones()))
            .sum()
    }

    /// Adds every page `bitmap` sets; its page count must be the image's.
    pub fn insert_bitmap(&self, bitmap: &GenerationBitmap) -> Result<()> {
        if bitmap.pages() != self.pages {
            return Err(PagerError::refused(
                "a bitmap of discarded pages",
                format!("{} pages for an image of {}", bitmap.pages(), self.pages),
            ));
        }
        for (w, word) in self.words.iter().enumerate() {
            word.fetch_or(bitmap.word(w), Ordering::Relaxed);
        }
        Ok(())
    }

    /// The set as a bitmap.
    pub fn to_bitmap(&self) -> GenerationBitmap {
        let words = self.words.iter().map(|word| word.load(Ordering::Relaxed));
        GenerationBitmap::from_words(self.pages, words)
    }
}

#[cfg(test)]
#[path = "sets.test.rs"]
mod tests;
