//! A generation bitmap: one bit per guest page, with its CRC32C and a rank index.

use crate::error::{BitsPastEndSnafu, CrcSnafu, LengthSnafu, Result};

/// Words between two entries of the rank index.
const RANK_STRIDE: usize = 16;

/// The pages a memory generation owns, or the owned pages that read as zero.
///
/// Its bytes are `ceil(pages / 64)` little-endian u64 words (bit `i` of word `w` is page
/// `64w + i`) followed by the CRC32C (standard) of the words' bytes, little-endian. A reader
/// checks the CRC before it reads a bit: a bitmap has an assigned name that nothing checks its
/// bytes against, and damage that kept the count of set bits would move every later page.
///
/// Beside the words it keeps a rank index (a running count of set bits every 16 words), so a
/// rank is one lookup and at most 16 population counts, in a sixteenth of the bitmap's size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenerationBitmap {
    pages: u64,
    words: Vec<u64>,
    ranks: Vec<u64>,
}

impl GenerationBitmap {
    /// A bitmap of `pages` pages, none set.
    pub fn new(pages: u64) -> Self {
        let words = vec![0; word_count(pages)];
        let ranks = vec![0; words.len().div_ceil(RANK_STRIDE)];
        GenerationBitmap {
            pages,
            words,
            ranks,
        }
    }

    /// A bitmap of `pages` pages, every one set: the owned and the zero bitmap of the empty
    /// generation of that length, one object for both and the same for every chain of it.
    pub fn every_page(pages: u64) -> Self {
        let mut words = vec![u64::MAX; word_count(pages)];
        if let Some(last) = words.last_mut()
            && !pages.is_multiple_of(64)
        {
            *last = (1u64 << (pages % 64)) - 1;
        }
        GenerationBitmap::ranked(pages, words)
    }

    /// A bitmap of `pages` pages from its words, the first page's first; none are short of it, and
    /// bits past the last page are left out.
    pub fn from_words(pages: u64, words: impl IntoIterator<Item = u64>) -> Self {
        let mut words: Vec<u64> = words.into_iter().take(word_count(pages)).collect();
        words.resize(word_count(pages), 0);
        if let Some(last) = words.last_mut()
            && !pages.is_multiple_of(64)
        {
            *last &= (1u64 << (pages % 64)) - 1;
        }
        GenerationBitmap::ranked(pages, words)
    }

    /// The bitmap of `words`, with their rank index.
    fn ranked(pages: u64, words: Vec<u64>) -> Self {
        let mut ranks = Vec::with_capacity(words.len().div_ceil(RANK_STRIDE));
        let mut seen = 0u64;
        for block in words.chunks(RANK_STRIDE) {
            ranks.push(seen);
            seen += block.iter().map(|w| u64::from(w.count_ones())).sum::<u64>();
        }
        GenerationBitmap {
            pages,
            words,
            ranks,
        }
    }

    /// The bits of pages `64 * index` to `64 * index + 63`, the first page's lowest; no bit past
    /// the last page.
    pub fn word(&self, index: usize) -> u64 {
        self.words.get(index).copied().unwrap_or(0)
    }

    /// The bytes of its words and its rank index.
    pub fn held_bytes(&self) -> u64 {
        (self.words.len() + self.ranks.len()) as u64 * 8
    }

    /// The bytes a bitmap of `pages` pages encodes to.
    pub fn encoded_len(pages: u64) -> u64 {
        pages.div_ceil(64) * 8 + 4
    }

    /// The number of pages.
    pub fn pages(&self) -> u64 {
        self.pages
    }

    /// Sets the bit of `page`; a page past the end is ignored.
    pub fn set(&mut self, page: u64) {
        if page >= self.pages {
            return;
        }
        let (w, bit) = split(page);
        if let Some(word) = self.words.get_mut(w)
            && *word & bit == 0
        {
            *word |= bit;
            for rank in self.ranks.iter_mut().skip(w / RANK_STRIDE + 1) {
                *rank += 1;
            }
        }
    }

    /// Whether `page` is set.
    pub fn get(&self, page: u64) -> bool {
        if page >= self.pages {
            return false;
        }
        let (w, bit) = split(page);
        self.words.get(w).is_some_and(|word| word & bit != 0)
    }

    /// The number of set pages before `page`: a set page's position among the set pages.
    pub fn rank(&self, page: u64) -> u64 {
        let page = page.min(self.pages);
        let (w, bit) = split(page);
        let block = (w / RANK_STRIDE).min(self.ranks.len().saturating_sub(1));
        let mut count = self.ranks.get(block).copied().unwrap_or(0);
        for word in self.words.iter().take(w).skip(block * RANK_STRIDE) {
            count += u64::from(word.count_ones());
        }
        if let Some(word) = self.words.get(w) {
            count += u64::from((word & (bit - 1)).count_ones());
        }
        count
    }

    /// The number of set pages.
    pub fn count_ones(&self) -> u64 {
        self.words.iter().map(|w| u64::from(w.count_ones())).sum()
    }

    /// Whether every page set in `other` is set here too, for bitmaps of as many pages.
    pub fn contains(&self, other: &GenerationBitmap) -> bool {
        self.pages == other.pages
            && self
                .words
                .iter()
                .zip(&other.words)
                .all(|(a, b)| b & !a == 0)
    }

    /// The set pages, ascending.
    pub fn iter_ones(&self) -> impl Iterator<Item = u64> + '_ {
        self.words.iter().enumerate().flat_map(|(w, &word)| {
            let base = w as u64 * 64;
            let mut rest = word;
            std::iter::from_fn(move || {
                if rest == 0 {
                    return None;
                }
                let i = rest.trailing_zeros();
                rest &= rest - 1;
                Some(base + u64::from(i))
            })
        })
    }

    /// The bitmap's bytes: the words, then their CRC32C.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.words.len() * 8 + 4);
        for word in &self.words {
            out.extend_from_slice(&word.to_le_bytes());
        }
        let crc = crate::crc32c(&out);
        out.extend_from_slice(&crc.to_le_bytes());
        out
    }

    /// Decodes the bitmap of `pages` pages from `bytes`, checking its length, its CRC32C and
    /// that no bit is set past the last page.
    pub fn decode(bytes: &[u8], pages: u64) -> Result<Self> {
        let expected = GenerationBitmap::encoded_len(pages);
        if bytes.len() as u64 != expected {
            return LengthSnafu {
                what: "a generation bitmap",
                expected,
                actual: bytes.len() as u64,
            }
            .fail();
        }
        let (data, crc) = bytes.split_at(bytes.len() - 4);
        let stored = u32::from_le_bytes([crc[0], crc[1], crc[2], crc[3]]);
        if crate::crc32c(data) != stored {
            return CrcSnafu {
                what: "a generation bitmap",
            }
            .fail();
        }
        let words: Vec<u64> = data
            .chunks_exact(8)
            .map(|c| u64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]))
            .collect();
        if let Some(&last) = words.last() {
            let used = pages % 64;
            if used != 0 && last >> used != 0 {
                let bit = (words.len() as u64 - 1) * 64
                    + u64::from((last >> used).trailing_zeros())
                    + used;
                return BitsPastEndSnafu { pages, bit }.fail();
            }
        }
        Ok(GenerationBitmap::ranked(pages, words))
    }
}

fn word_count(pages: u64) -> usize {
    usize::try_from(pages.div_ceil(64)).unwrap_or(usize::MAX)
}

fn split(page: u64) -> (usize, u64) {
    let w = usize::try_from(page / 64).unwrap_or(usize::MAX);
    (w, 1u64 << (page % 64))
}

#[cfg(test)]
#[path = "bitmap.test.rs"]
mod tests;
