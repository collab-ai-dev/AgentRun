//! A set of the pages of a table that holds one byte for each block of a disk. A table of a large
//! disk is mostly pages of zeros: what goes over the pages of its set, and not over all of it,
//! follows what was written and not the size of the disk.

use std::ops::Range;

/// A set of page numbers below a fixed count.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageSet {
    words: Box<[u64]>,
}

impl PageSet {
    /// The empty set of a table of `pages` pages.
    pub fn new(pages: u64) -> Self {
        PageSet {
            words: vec![0; pages.div_ceil(64) as usize].into(),
        }
    }

    /// Puts every page of `pages` in the set; one past the table's count is left out.
    pub fn insert(&mut self, pages: Range<u64>) {
        let mut page = pages.start;
        while page < pages.end {
            let Some(word) = self.words.get_mut((page / 64) as usize) else {
                return;
            };
            let first = page % 64;
            let count = (64 - first).min(pages.end - page);
            *word |= (u64::MAX >> (64 - count)) << first;
            page += count;
        }
    }

    /// Whether `page` is in the set.
    pub fn contains(&self, page: u64) -> bool {
        let word = usize::try_from(page / 64)
            .ok()
            .and_then(|at| self.words.get(at));
        word.is_some_and(|word| word >> (page % 64) & 1 == 1)
    }

    /// The pages of the set, in order.
    pub fn iter(&self) -> impl Iterator<Item = u64> + '_ {
        self.words.iter().enumerate().flat_map(|(at, word)| {
            let mut left = *word;
            std::iter::from_fn(move || {
                let bit = (left != 0).then(|| u64::from(left.trailing_zeros()))?;
                left &= left - 1;
                Some(at as u64 * 64 + bit)
            })
        })
    }
}

#[cfg(test)]
#[path = "page_set.test.rs"]
mod tests;
