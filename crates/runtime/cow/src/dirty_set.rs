//! The dirty set file of a dirty page round: for each memory slot of a VM, the bitmap of the
//! pages written since the round before.
//!
//! ```text
//! magic `ARDIRTY1`, u64 page size (a power of two), u64 slot count (at most 4096), then per slot:
//! u32 slot number, 4 zero bytes, u64 guest address, u64 size in bytes (a multiple of the page
//! size), u64 host address, u64 word count (ceil(pages / 64)), then that many u64 words:
//! bit i of word w is page 64w + i.
//! ```
//!
//! All integers are little-endian and there is no checksum: the file is transient, in a
//! directory only the node writes. The file ends after its last slot.

use snafu::ensure;

use crate::codec::{array, check_magic, put};
use crate::error::{Format, FormatError, LengthSnafu, Result, ValueSnafu};

/// The magic of a dirty set file.
pub const DIRTY_MAGIC: [u8; 8] = *b"ARDIRTY1";
/// The most slots a dirty set holds.
pub const MAX_SLOTS: u64 = 4096;

const FORMAT: Format = Format::DirtySet;
const HEADER_LEN: usize = 24;
const SLOT_HEADER_LEN: usize = 40;

/// The written pages of one memory slot.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DirtySlot {
    /// The slot's number.
    pub slot: u32,
    /// The slot's first guest physical address.
    pub guest_address: u64,
    /// The slot's size in bytes, a multiple of the page size.
    pub size: u64,
    /// Where the slot is mapped in the VMM's process: a round's copy reads page p at
    /// `host_address + p * page_size`.
    pub host_address: u64,
    /// The bitmap: bit i of word w is page 64w + i. Exactly `ceil(pages / 64)` words, and no bit
    /// past the slot's last page.
    pub words: Vec<u64>,
}

impl DirtySlot {
    /// A slot of `size` bytes with no page written.
    pub fn new(
        slot: u32,
        guest_address: u64,
        size: u64,
        host_address: u64,
        page_size: u64,
    ) -> Result<Self> {
        check_page_size(page_size)?;
        let words = word_count(size, page_size)?;
        Ok(DirtySlot {
            slot,
            guest_address,
            size,
            host_address,
            words: vec![0; words],
        })
    }

    /// Marks page `page` written.
    pub fn mark(&mut self, page: u64) -> Result<()> {
        let word = usize::try_from(page / 64)
            .ok()
            .and_then(|w| self.words.get_mut(w))
            .ok_or_else(|| page_past_end(page))?;
        *word |= 1 << (page % 64);
        Ok(())
    }

    /// Whether page `page` is written.
    pub fn is_written(&self, page: u64) -> bool {
        usize::try_from(page / 64)
            .ok()
            .and_then(|w| self.words.get(w))
            .is_some_and(|word| word >> (page % 64) & 1 == 1)
    }

    /// The written pages, in order.
    pub fn written_pages(&self) -> impl Iterator<Item = u64> + '_ {
        self.words.iter().enumerate().flat_map(|(w, word)| {
            let mut rest = *word;
            std::iter::from_fn(move || {
                if rest == 0 {
                    return None;
                }
                let bit = u64::from(rest.trailing_zeros());
                rest &= rest - 1;
                Some(w as u64 * 64 + bit)
            })
        })
    }

    /// The number of written pages.
    pub fn written_count(&self) -> u64 {
        self.words.iter().map(|w| u64::from(w.count_ones())).sum()
    }

    fn check(&self, page_size: u64) -> Result<()> {
        let words = word_count(self.size, page_size)?;
        ensure!(
            self.words.len() == words,
            ValueSnafu {
                format: FORMAT,
                field: "words",
                value: self.words.len() as u64,
                reason: "the word count does not match the slot's size",
            }
        );
        let pages = self.size / page_size;
        let used = pages % 64;
        if let (Some(last), true) = (self.words.last(), used != 0) {
            ensure!(
                last >> used == 0,
                ValueSnafu {
                    format: FORMAT,
                    field: "bitmap",
                    value: u64::from(self.slot),
                    reason: "a bit past the slot's last page is set",
                }
            );
        }
        Ok(())
    }
}

/// A dirty set: the page size and the written pages of each slot.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DirtySet {
    /// The page size, a power of two.
    pub page_size: u64,
    /// The slots, at most 4096.
    pub slots: Vec<DirtySlot>,
}

impl DirtySet {
    /// Decodes and validates a whole dirty set file.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let mut cursor = Cursor { bytes, at: 0 };
        check_magic(FORMAT, cursor.array("magic")?, &DIRTY_MAGIC, 1)?;
        let page_size = cursor.u64("page_size")?;
        check_page_size(page_size)?;
        let count = cursor.u64("slots")?;
        check_slot_count(count)?;
        // Each slot takes at least its 40 header bytes: bound the reservation by the input.
        let room = bytes.len().saturating_sub(HEADER_LEN) / SLOT_HEADER_LEN;
        let mut slots = Vec::with_capacity((count as usize).min(room));
        for _ in 0..count {
            let slot = cursor.u32("slot")?;
            let padding = cursor.u32("padding")?;
            ensure!(
                padding == 0,
                ValueSnafu {
                    format: FORMAT,
                    field: "padding",
                    value: u64::from(padding),
                    reason: "the padding after a slot number is not zero",
                }
            );
            let guest_address = cursor.u64("guest_address")?;
            let size = cursor.u64("size")?;
            let host_address = cursor.u64("host_address")?;
            let words = cursor.u64("words")?;
            let expected = word_count(size, page_size)?;
            ensure!(
                words == expected as u64,
                ValueSnafu {
                    format: FORMAT,
                    field: "words",
                    value: words,
                    reason: "the word count does not match the slot's size",
                }
            );
            let raw = cursor.take("bitmap", expected.saturating_mul(8))?;
            let words = raw
                .chunks_exact(8)
                .map(|w| u64::from_le_bytes(array(w, 0)))
                .collect();
            let slot = DirtySlot {
                slot,
                guest_address,
                size,
                host_address,
                words,
            };
            slot.check(page_size)?;
            slots.push(slot);
        }
        ensure!(
            cursor.at == bytes.len(),
            ValueSnafu {
                format: FORMAT,
                field: "trailing",
                value: (bytes.len() - cursor.at) as u64,
                reason: "bytes follow the last slot",
            }
        );
        Ok(DirtySet { page_size, slots })
    }

    /// Checks every rule a dirty set keeps, as [`DirtySet::decode`] does.
    pub fn validate(&self) -> Result<()> {
        check_page_size(self.page_size)?;
        check_slot_count(self.slots.len() as u64)?;
        self.slots.iter().try_for_each(|s| s.check(self.page_size))
    }

    /// The file's length.
    pub fn encoded_len(&self) -> usize {
        HEADER_LEN
            + self
                .slots
                .iter()
                .map(|s| SLOT_HEADER_LEN + 8 * s.words.len())
                .sum::<usize>()
    }

    /// The whole file, after [`DirtySet::validate`].
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        let mut out = Vec::with_capacity(self.encoded_len());
        out.extend_from_slice(&DIRTY_MAGIC);
        out.extend_from_slice(&self.page_size.to_le_bytes());
        out.extend_from_slice(&(self.slots.len() as u64).to_le_bytes());
        for slot in &self.slots {
            let mut header = [0u8; SLOT_HEADER_LEN];
            put(&mut header, 0, &slot.slot.to_le_bytes());
            put(&mut header, 8, &slot.guest_address.to_le_bytes());
            put(&mut header, 16, &slot.size.to_le_bytes());
            put(&mut header, 24, &slot.host_address.to_le_bytes());
            put(&mut header, 32, &(slot.words.len() as u64).to_le_bytes());
            out.extend_from_slice(&header);
            for word in &slot.words {
                out.extend_from_slice(&word.to_le_bytes());
            }
        }
        Ok(out)
    }
}

/// A reader over the file that refuses a short file.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, field: &'static str, len: usize) -> Result<&'a [u8]> {
        let slice = self
            .at
            .checked_add(len)
            .and_then(|end| self.bytes.get(self.at..end))
            .ok_or_else(|| {
                LengthSnafu {
                    format: FORMAT,
                    field,
                    expected: (self.at as u64).saturating_add(len as u64),
                    actual: self.bytes.len() as u64,
                }
                .build()
            })?;
        self.at += len;
        Ok(slice)
    }

    fn array<const N: usize>(&mut self, field: &'static str) -> Result<[u8; N]> {
        Ok(array(self.take(field, N)?, 0))
    }

    fn u32(&mut self, field: &'static str) -> Result<u32> {
        Ok(u32::from_le_bytes(self.array(field)?))
    }

    fn u64(&mut self, field: &'static str) -> Result<u64> {
        Ok(u64::from_le_bytes(self.array(field)?))
    }
}

fn check_page_size(page_size: u64) -> Result<()> {
    ensure!(
        page_size.is_power_of_two(),
        ValueSnafu {
            format: FORMAT,
            field: "page_size",
            value: page_size,
            reason: "the page size is not a power of two",
        }
    );
    Ok(())
}

fn check_slot_count(count: u64) -> Result<()> {
    ensure!(
        count <= MAX_SLOTS,
        ValueSnafu {
            format: FORMAT,
            field: "slots",
            value: count,
            reason: "the set holds more than 4096 slots",
        }
    );
    Ok(())
}

/// The words of a slot of `size` bytes: `ceil(pages / 64)`. Refuses a size that is not a
/// multiple of the page size.
fn word_count(size: u64, page_size: u64) -> Result<usize> {
    ensure!(
        size.is_multiple_of(page_size),
        ValueSnafu {
            format: FORMAT,
            field: "words",
            value: size,
            reason: "the slot's size is not a multiple of the page size",
        }
    );
    let words = (size / page_size).div_ceil(64);
    usize::try_from(words).ok().ok_or_else(|| {
        ValueSnafu {
            format: FORMAT,
            field: "words",
            value: words,
            reason: "the bitmap does not fit in memory on this platform",
        }
        .build()
    })
}

fn page_past_end(page: u64) -> FormatError {
    ValueSnafu {
        format: FORMAT,
        field: "page",
        value: page,
        reason: "the page is past the slot's end",
    }
    .build()
}

#[cfg(test)]
#[path = "dirty_set.test.rs"]
mod tests;
