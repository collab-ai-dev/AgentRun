//! The ownership map of a delta: one byte per block, and for a sealed file one CRC32C per map
//! page.

use std::ops::Range;

use snafu::ensure;

use super::{DeltaLayout, MAP_PAGE};
use crate::codec::{check_size, check_zero, put, to_usize, u32_at};
use crate::error::{ChecksumSnafu, Format, LengthSnafu, Result, ValueSnafu};

const FORMAT: Format = Format::OwnershipMap;
const PAGE: usize = MAP_PAGE as usize;

/// Where a block reads from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Ownership {
    /// From the parent.
    Inherit = 0,
    /// The payload at the same logical offset; a hole there reads as zero.
    Data = 1,
    /// Zero, whatever the parent holds.
    Zero = 2,
}

impl Ownership {
    /// The ownership of a map byte; `None` for a byte above 2, which a reader refuses.
    pub const fn from_byte(byte: u8) -> Option<Self> {
        match byte {
            0 => Some(Ownership::Inherit),
            1 => Some(Ownership::Data),
            2 => Some(Ownership::Zero),
            _ => None,
        }
    }

    /// The map byte of this ownership.
    pub const fn as_byte(self) -> u8 {
        self as u8
    }
}

/// The ownership map of a delta of a given size.
///
/// It holds the map's bytes as they lie in the file (`map_len` bytes: one per block, then zero
/// up to a whole page), each 0, 1 or 2, so a seal writes them without a copy.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct OwnershipMap {
    layout: DeltaLayout,
    bytes: Vec<u8>,
}

impl std::fmt::Debug for OwnershipMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnershipMap")
            .field("size", &self.layout.size)
            .field("blocks", &self.layout.blocks)
            .finish_non_exhaustive()
    }
}

impl OwnershipMap {
    /// A map of `size` bytes in which every block inherits.
    pub fn new(size: u64) -> Result<Self> {
        check_size(FORMAT, size)?;
        let layout = DeltaLayout::new(size);
        let len = to_usize(FORMAT, "map", layout.map_len)?;
        Ok(OwnershipMap {
            layout,
            bytes: vec![0; len],
        })
    }

    /// Decodes a sealed file's complete map and its CRC table, checking every page's CRC.
    ///
    /// `map` is the file's `map_len` bytes at offset 4096; `crc_table` its `crc_len` bytes after
    /// them.
    pub fn decode_sealed(size: u64, map: &[u8], crc_table: &[u8]) -> Result<Self> {
        check_size(FORMAT, size)?;
        let layout = DeltaLayout::new(size);
        // Check the lengths before allocating the map.
        Self::check_crc_table(&layout, crc_table)?;
        ensure!(
            map.len() as u64 == layout.map_len,
            LengthSnafu {
                format: FORMAT,
                field: "map",
                expected: layout.map_len,
                actual: map.len() as u64,
            }
        );
        let mut decoded = Self::new(size)?;
        for (page, bytes) in map.chunks_exact(PAGE).enumerate() {
            decoded.load_sealed_page(page as u64, bytes, crc_table)?;
        }
        Ok(decoded)
    }

    /// Loads one page of a sealed map after checking its CRC against the file's CRC table.
    ///
    /// A reader that loads a sparse map page by page passes over a page that is a hole: the map
    /// starts with every block inheriting.
    pub fn load_sealed_page(&mut self, page: u64, bytes: &[u8], crc_table: &[u8]) -> Result<()> {
        ensure!(
            page < self.layout.map_pages(),
            ValueSnafu {
                format: FORMAT,
                field: "map_page",
                value: page,
                reason: "the page is past the map's end",
            }
        );
        ensure!(
            bytes.len() == PAGE,
            LengthSnafu {
                format: FORMAT,
                field: "map_page",
                expected: MAP_PAGE,
                actual: bytes.len() as u64,
            }
        );
        let at = page as usize * 4;
        ensure!(
            crc_table.len() >= at + 4,
            LengthSnafu {
                format: FORMAT,
                field: "map_crc",
                expected: (at + 4) as u64,
                actual: crc_table.len() as u64,
            }
        );
        let stored = u32_at(crc_table, at);
        let computed = crc32c::crc32c(bytes);
        ensure!(
            stored == computed,
            ChecksumSnafu {
                format: FORMAT,
                field: "map_crc",
                stored,
                computed,
            }
        );
        let start = page as usize * PAGE;
        self.check_page_bytes(start, bytes)?;
        self.bytes[start..start + PAGE].copy_from_slice(bytes);
        Ok(())
    }

    /// Rebuilds a writer's map, whether the writer closed or died: every recorded byte that is
    /// not `inherit` loads as `zero`, then every written block of the payload becomes `data`.
    ///
    /// `recorded` is the writer's map as it lies on disk (`map_len` bytes, holes read as zero);
    /// `written` holds the block ranges of the payload's written allocation.
    pub fn rebuild_writer(
        size: u64,
        recorded: &[u8],
        written: impl IntoIterator<Item = Range<u64>>,
    ) -> Result<Self> {
        let mut map = Self::new(size)?;
        ensure!(
            recorded.len() == map.bytes.len(),
            LengthSnafu {
                format: FORMAT,
                field: "map",
                expected: map.layout.map_len,
                actual: recorded.len() as u64,
            }
        );
        for (start, page) in recorded.chunks_exact(PAGE).enumerate() {
            map.check_page_bytes(start * PAGE, page)?;
        }
        for (byte, recorded) in map.bytes.iter_mut().zip(recorded) {
            if *recorded != 0 {
                *byte = Ownership::Zero.as_byte();
            }
        }
        for range in written {
            ensure!(
                range.start <= range.end && range.end <= map.layout.blocks,
                ValueSnafu {
                    format: FORMAT,
                    field: "payload",
                    value: range.end,
                    reason: "a written range ends past the last block",
                }
            );
            // Bounded by `blocks`, which indexes `bytes`.
            let range = range.start as usize..range.end as usize;
            map.bytes[range].fill(Ownership::Data.as_byte());
        }
        Ok(map)
    }

    /// The logical size in bytes.
    pub const fn size(&self) -> u64 {
        self.layout.size
    }

    /// Where each part of the file lies.
    pub const fn layout(&self) -> DeltaLayout {
        self.layout
    }

    /// The number of blocks.
    pub const fn blocks(&self) -> u64 {
        self.layout.blocks
    }

    /// The ownership of `block`; `None` past the last block.
    pub fn get(&self, block: u64) -> Option<Ownership> {
        if block >= self.layout.blocks {
            return None;
        }
        // Every byte is 0, 1 or 2: each constructor and `set` refuse anything else.
        Some(match self.bytes[block as usize] {
            1 => Ownership::Data,
            2 => Ownership::Zero,
            _ => Ownership::Inherit,
        })
    }

    /// Sets the ownership of `block`.
    pub fn set(&mut self, block: u64, ownership: Ownership) -> Result<()> {
        self.set_range(block..block.saturating_add(1), ownership)
    }

    /// Sets the ownership of every block of `blocks`.
    pub fn set_range(&mut self, blocks: Range<u64>, ownership: Ownership) -> Result<()> {
        ensure!(
            blocks.start <= blocks.end && blocks.end <= self.layout.blocks,
            ValueSnafu {
                format: FORMAT,
                field: "block",
                value: blocks.end,
                reason: "the block is past the last block",
            }
        );
        self.bytes[blocks.start as usize..blocks.end as usize].fill(ownership.as_byte());
        Ok(())
    }

    /// The map's bytes as they lie in the file: `map_len` bytes at offset 4096.
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The bytes of map page `page`.
    pub fn page(&self, page: u64) -> Option<&[u8]> {
        let start = usize::try_from(page).ok()?.checked_mul(PAGE)?;
        self.bytes.get(start..start + PAGE)
    }

    /// Whether map page `page` holds only `inherit` bytes, so a seal may leave it a hole.
    pub fn page_is_inherit(&self, page: u64) -> bool {
        self.page(page).is_some_and(|p| p.iter().all(|b| *b == 0))
    }

    /// The CRC table a seal writes: the CRC32C of every map page as it reads, a hole's included,
    /// then zero up to `crc_len` bytes.
    pub fn encode_crc_table(&self) -> Vec<u8> {
        let mut table = vec![0u8; self.layout.crc_len as usize];
        for (page, bytes) in self.bytes.chunks_exact(PAGE).enumerate() {
            put(&mut table, page * 4, &crc32c::crc32c(bytes).to_le_bytes());
        }
        table
    }

    /// Every block that does not inherit, in block order.
    pub fn owned(&self) -> impl Iterator<Item = (u64, Ownership)> + '_ {
        self.bytes
            .iter()
            .enumerate()
            .filter(|(_, byte)| **byte != 0)
            .map(|(block, byte)| {
                let ownership = if *byte == 1 {
                    Ownership::Data
                } else {
                    Ownership::Zero
                };
                (block as u64, ownership)
            })
    }

    /// Refuses a CRC table of the wrong length or with a non-zero byte past its last entry.
    fn check_crc_table(layout: &DeltaLayout, crc_table: &[u8]) -> Result<()> {
        ensure!(
            crc_table.len() as u64 == layout.crc_len,
            LengthSnafu {
                format: FORMAT,
                field: "map_crc",
                expected: layout.crc_len,
                actual: crc_table.len() as u64,
            }
        );
        let used = layout.map_pages() as usize * 4;
        check_zero(FORMAT, "reserved", &crc_table[used..], used as u64)
    }

    /// Refuses a map byte above 2, and a byte past the last block that is not zero. `start` is
    /// the page's offset in the map.
    fn check_page_bytes(&self, start: usize, page: &[u8]) -> Result<()> {
        let blocks = self.layout.blocks as usize;
        let owned = blocks.saturating_sub(start).min(page.len());
        if page[..owned].iter().all(|b| *b <= 2) && page[owned..].iter().all(|b| *b == 0) {
            return Ok(());
        }
        for (i, byte) in page.iter().enumerate() {
            let block = start + i;
            let refused = if block < blocks {
                *byte > 2
            } else {
                *byte != 0
            };
            ensure!(
                !refused,
                ValueSnafu {
                    format: FORMAT,
                    field: "map_byte",
                    value: block as u64,
                    reason: if block < blocks {
                        "the map byte of this block is above 2"
                    } else {
                        "a map byte past the last block is not zero"
                    },
                }
            );
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "map.test.rs"]
mod tests;
