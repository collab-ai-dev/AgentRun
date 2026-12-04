//! The live map of a writer, shared by the engines of a drive's queues: per block, its
//! ownership in the low two bits, and the holds of the changes that run on it above them (bits 2
//! to 6 count shared holds, bit 7 holds the block alone). It lives in memory only.
//!
//! Eight blocks share one atomic word, so a hold or an ownership change of a run of blocks is
//! one compare-and-swap per eight blocks.

use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::delta::{DeltaLayout, MAP_PAGE, Ownership, OwnershipMap, ZERO_MAP_PAGE_CRC};

const OWN: u8 = 0b0000_0011;
const SHARED_ONE: u8 = 0b0000_0100;
const SHARED: u8 = 0b0111_1100;
const ALONE: u8 = 0b1000_0000;
/// The most shared holds of one block: one per engine.
const MAX_SHARED: u8 = SHARED >> 2;
const LANES: u64 = 8;

/// `byte` in every lane of a word.
const fn rep(byte: u8) -> u64 {
    byte as u64 * 0x0101_0101_0101_0101
}

/// How a change holds its blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Hold {
    /// Among whole-block changes: a write of whole blocks, an aligned zero.
    Shared,
    /// No other change of the blocks runs at once: a partial block, an unaligned zero.
    Alone,
}

/// One bit per map page, set and read atomically.
#[derive(Debug)]
pub(crate) struct PageBits(Box<[AtomicU64]>);

/// `len` atomic words, zero, from zeroed memory: the allocator hands out pages the kernel fills
/// on first touch, so a word costs no resident memory until it changes.
#[allow(unsafe_code)]
fn zeroed_words(len: usize) -> Box<[AtomicU64]> {
    const _: () = assert!(
        std::mem::size_of::<AtomicU64>() == std::mem::size_of::<u64>()
            && std::mem::align_of::<AtomicU64>() == std::mem::align_of::<u64>()
    );
    let words: Box<[u64]> = vec![0u64; len].into_boxed_slice();
    // SAFETY: `AtomicU64` has the size and bit validity of `u64`, and the assertion above
    // checks that its alignment is the same on this target, so the allocation of `len` zero
    // `u64`s is a valid allocation of `len` zero `AtomicU64`s with the same layout, and the
    // box frees it with that layout.
    unsafe { Box::from_raw(Box::into_raw(words) as *mut [AtomicU64]) }
}

impl PageBits {
    fn new(pages: u64) -> Self {
        PageBits(zeroed_words(pages.div_ceil(64) as usize))
    }

    fn set(&self, page: u64) {
        let word = &self.0[(page / 64) as usize];
        let bit = 1u64 << (page % 64);
        if word.load(Ordering::Relaxed) & bit == 0 {
            word.fetch_or(bit, Ordering::Relaxed);
        }
    }

    pub(crate) fn get(&self, page: u64) -> bool {
        self.0
            .get((page / 64) as usize)
            .is_some_and(|w| w.load(Ordering::Relaxed) >> (page % 64) & 1 == 1)
    }

    fn clear_all(&self) {
        for word in self.0.iter() {
            word.store(0, Ordering::Relaxed);
        }
    }

    /// Every set page, in order.
    pub(crate) fn pages(&self) -> impl Iterator<Item = u64> + '_ {
        self.0.iter().enumerate().flat_map(|(i, word)| {
            let mut bits = word.load(Ordering::Relaxed);
            std::iter::from_fn(move || {
                if bits == 0 {
                    return None;
                }
                let bit = u64::from(bits.trailing_zeros());
                bits &= bits - 1;
                Some(i as u64 * 64 + bit)
            })
        })
    }
}

/// The live map of a writer.
#[derive(Debug)]
pub(crate) struct LiveMap {
    words: Box<[AtomicU64]>,
    blocks: u64,
    /// Map pages that hold a block that does not inherit.
    owned: PageBits,
    /// Map pages changed since the last seal.
    changed: PageBits,
}

impl LiveMap {
    /// A map of `blocks` blocks in which every block inherits and none is held.
    pub(crate) fn new(blocks: u64) -> Self {
        let pages = blocks.div_ceil(MAP_PAGE);
        LiveMap {
            words: zeroed_words(blocks.div_ceil(LANES) as usize),
            blocks,
            owned: PageBits::new(pages),
            changed: PageBits::new(pages),
        }
    }

    /// The live map of a writer opened with `map`; every page that owns a block is marked
    /// changed, so the next seal writes it from memory.
    pub(crate) fn from_map(map: &OwnershipMap) -> Self {
        let live = Self::new(map.blocks());
        for (word, chunk) in live.words.iter().zip(map.as_bytes().chunks(LANES as usize)) {
            let mut bytes = [0u8; 8];
            bytes[..chunk.len()].copy_from_slice(chunk);
            let value = u64::from_le_bytes(bytes) & rep(OWN);
            // A word every block of which inherits stays untouched, so unresident.
            if value != 0 {
                word.store(value, Ordering::Relaxed);
            }
        }
        for (block, _) in map.owned() {
            live.owned.set(block / MAP_PAGE);
            live.changed.set(block / MAP_PAGE);
        }
        live
    }

    /// The number of blocks.
    pub(crate) fn blocks(&self) -> u64 {
        self.blocks
    }

    /// The ownership of `block`; a block past the end inherits.
    pub(crate) fn get(&self, block: u64) -> Ownership {
        let Some(word) = self.words.get((block / LANES) as usize) else {
            return Ownership::Inherit;
        };
        let byte = (word.load(Ordering::Acquire) >> (8 * (block % LANES))) as u8 & OWN;
        match byte {
            1 => Ownership::Data,
            2 => Ownership::Zero,
            _ => Ownership::Inherit,
        }
    }

    /// Each word of `blocks` with the mask of its lanes in the range.
    fn words(&self, blocks: Range<u64>) -> impl Iterator<Item = (usize, u64)> {
        let end = blocks.end.min(self.blocks);
        let start = blocks.start.min(end);
        let (first, last) = if start < end {
            (start / LANES, end.div_ceil(LANES))
        } else {
            (0, 0)
        };
        (first..last).map(move |w| {
            let lo = start.max(w * LANES) - w * LANES;
            let hi = end.min((w + 1) * LANES) - w * LANES;
            let lanes = if hi - lo == LANES {
                u64::MAX
            } else {
                ((1u64 << (8 * (hi - lo))) - 1) << (8 * lo)
            };
            (w as usize, lanes)
        })
    }

    /// Whether every block of `blocks` has `ownership`.
    pub(crate) fn all_are(&self, blocks: Range<u64>, ownership: Ownership) -> bool {
        self.words(blocks).all(|(w, lanes)| {
            let word = self.words[w].load(Ordering::Acquire);
            word & rep(OWN) & lanes == rep(ownership.as_byte()) & lanes
        })
    }

    /// Whether any block of `blocks` has `ownership`.
    pub(crate) fn any_is(&self, blocks: Range<u64>, ownership: Ownership) -> bool {
        let want = ownership.as_byte();
        self.words(blocks).any(|(w, lanes)| {
            let word = self.words[w].load(Ordering::Acquire) & lanes;
            word.to_le_bytes()
                .iter()
                .zip((lanes & rep(OWN)).to_le_bytes())
                .any(|(byte, mask)| mask != 0 && byte & OWN == want)
        })
    }

    /// Sets every block of `blocks` to `ownership`, keeping their holds; returns whether any
    /// of them was `data` before.
    pub(crate) fn set(&self, blocks: Range<u64>, ownership: Ownership) -> bool {
        let value = rep(ownership.as_byte());
        let mut had_data = false;
        for (w, lanes) in self.words(blocks.clone()) {
            let own = rep(OWN) & lanes;
            let previous = self.words[w]
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |cur| {
                    Some((cur & !own) | (value & lanes))
                })
                .unwrap_or_else(|cur| cur);
            let data = previous & own;
            had_data |= data
                .to_le_bytes()
                .iter()
                .zip(lanes.to_le_bytes())
                .any(|(byte, mask)| mask != 0 && byte & OWN == 1);
        }
        if ownership != Ownership::Inherit && blocks.start < blocks.end {
            let first = blocks.start / MAP_PAGE;
            let last = (blocks.end - 1).min(self.blocks.saturating_sub(1)) / MAP_PAGE;
            for page in first..=last {
                self.owned.set(page);
                self.changed.set(page);
            }
        }
        had_data
    }

    /// Holds every block of `blocks`, whole or not at all: on a conflict with another hold, the
    /// words taken are released and `false` is returned.
    pub(crate) fn try_hold(&self, blocks: Range<u64>, hold: Hold) -> bool {
        let mut taken: Option<Range<u64>> = None;
        for (w, lanes) in self.words(blocks.clone()) {
            let word = &self.words[w];
            let ok = word
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |cur| {
                    let lane_bytes = cur.to_le_bytes();
                    let mask_bytes = lanes.to_le_bytes();
                    let free = lane_bytes.iter().zip(mask_bytes).all(|(byte, mask)| {
                        mask == 0
                            || match hold {
                                Hold::Shared => {
                                    byte & ALONE == 0 && (byte & SHARED) >> 2 < MAX_SHARED
                                }
                                Hold::Alone => byte & (ALONE | SHARED) == 0,
                            }
                    });
                    free.then(|| match hold {
                        Hold::Shared => cur + (rep(SHARED_ONE) & lanes),
                        Hold::Alone => cur | (rep(ALONE) & lanes),
                    })
                })
                .is_ok();
            if !ok {
                if let Some(taken) = taken {
                    self.release(taken, hold);
                }
                return false;
            }
            let first = (w as u64 * LANES).max(blocks.start);
            let end = ((w as u64 + 1) * LANES).min(blocks.end);
            taken = Some(taken.map_or(first..end, |t| t.start..end));
        }
        true
    }

    /// Releases a hold taken by [`LiveMap::try_hold`].
    pub(crate) fn release(&self, blocks: Range<u64>, hold: Hold) {
        for (w, lanes) in self.words(blocks) {
            match hold {
                Hold::Shared => {
                    self.words[w].fetch_sub(rep(SHARED_ONE) & lanes, Ordering::AcqRel);
                }
                Hold::Alone => {
                    self.words[w].fetch_and(!(rep(ALONE) & lanes), Ordering::AcqRel);
                }
            }
        }
    }

    /// Writes map page `page` (one ownership byte per block, zero past the last block) into
    /// `out`, 4096 bytes.
    pub(crate) fn page_bytes(&self, page: u64, out: &mut [u8]) {
        out.fill(0);
        let first_word = page * MAP_PAGE / LANES;
        for (i, chunk) in out.chunks_exact_mut(LANES as usize).enumerate() {
            if let Some(word) = self.words.get((first_word + i as u64) as usize) {
                let bytes = (word.load(Ordering::Acquire) & rep(OWN)).to_le_bytes();
                chunk.copy_from_slice(&bytes);
            }
        }
    }

    /// Whether map page `page` holds a block that does not inherit.
    pub(crate) fn page_owned(&self, page: u64) -> bool {
        self.owned.get(page)
    }

    /// Every map page that holds a block that does not inherit, in order.
    pub(crate) fn owned_pages(&self) -> impl Iterator<Item = u64> + '_ {
        self.owned.pages()
    }

    /// Every map page changed since the last seal, in order.
    pub(crate) fn changed_pages(&self) -> impl Iterator<Item = u64> + '_ {
        self.changed.pages()
    }

    /// Forgets every change: a seal wrote them.
    pub(crate) fn clear_changed(&self) {
        self.changed.clear_all();
    }

    /// The CRC table of a seal of this map: the CRC32C of every map page as it reads, a hole's
    /// included, then zero up to `crc_len` bytes.
    pub(crate) fn crc_table(&self, layout: &DeltaLayout) -> Vec<u8> {
        let mut table = vec![0u8; layout.crc_len as usize];
        let mut page_bytes = vec![0u8; MAP_PAGE as usize];
        for (page, entry) in table
            .chunks_exact_mut(4)
            .take(layout.map_pages() as usize)
            .enumerate()
        {
            let page = page as u64;
            let crc = if self.page_owned(page) {
                self.page_bytes(page, &mut page_bytes);
                crc32c::crc32c(&page_bytes)
            } else {
                ZERO_MAP_PAGE_CRC
            };
            entry.copy_from_slice(&crc.to_le_bytes());
        }
        table
    }

    /// The ownership of every block, as an [`OwnershipMap`] of `size` bytes.
    pub(crate) fn to_map(&self, size: u64) -> crate::error::Result<OwnershipMap> {
        let mut map = OwnershipMap::new(size)?;
        for page in self.owned_pages() {
            let first = page * MAP_PAGE;
            for block in first..(first + MAP_PAGE).min(self.blocks) {
                let ownership = self.get(block);
                if ownership != Ownership::Inherit {
                    map.set(block, ownership)?;
                }
            }
        }
        Ok(map)
    }
}

#[cfg(test)]
#[path = "live.test.rs"]
mod tests;
