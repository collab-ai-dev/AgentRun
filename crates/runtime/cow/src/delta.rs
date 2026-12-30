//! The local delta: a file on one node that holds a disk's writes or a guest's memory layer over a
//! parent, block by block.
//!
//! ```text
//! offset 0                  header, 4096 bytes
//! offset 4096               ownership map: one byte per block, rounded up to 4096
//! offset 4096 + map_len     map CRCs: one CRC32C per map page, rounded up to 4096
//! offset payload_offset     payload: sparse, `size` bytes; block b at payload_offset + b * 4096
//! ```
//!
//! Integers are little-endian. Reserved bytes are zero, and a reader refuses a file whose
//! reserved bytes are not.

mod header;
mod map;
mod packing;
mod reader;

pub use header::{DeltaHeader, FlushPolicy, ParentKind, PartKind, PayloadCache, RemotePart};
pub(crate) use map::check_map_bytes;
pub use map::{Ownership, OwnershipMap};
pub use packing::{Packing, part_device_name};
pub use reader::{
    BlockSource, Chain, RawFile, Resolved, SealedDelta, check_chain_depth, check_sealed_depth,
};

use crate::codec::round_up;

/// The copy-on-write block. The filesystem's fragment size must divide it.
pub const BLOCK: u64 = 4096;
/// The header's size.
pub const HEADER: u64 = 4096;
/// One page of the ownership map: 4096 blocks, 16 MiB of payload.
pub const MAP_PAGE: u64 = 4096;
/// The largest logical size: a disk, or a memory file whose growth maximum is counted whole.
pub const MAX_SIZE: u64 = 256 << 30;
/// The most layers over a base, the writer counted: a writer stands on at most 31 sealed deltas.
pub const MAX_LAYERS: usize = 32;
/// The largest allocate-ahead shift: 2^8 blocks, 1 MiB.
pub const MAX_ALLOCATE_AHEAD: u8 = 8;
/// The magic of a local delta.
pub const MAGIC: [u8; 8] = *b"ARCOW001";
/// The longest parent name: the name ends before the remote part fields at byte 4056.
pub const MAX_PARENT_NAME: usize = 4024;
/// The CRC32C of a map page of 4096 zero bytes: the CRC of a map page that is a hole.
pub const ZERO_MAP_PAGE_CRC: u32 = 0x98F9_4189;

/// The bytes of one block.
pub type Block = [u8; BLOCK as usize];

/// Where each part of a delta of a given size lies. The offsets are a function of the size alone,
/// so a VMM that writes a memory layer and a reader that maps it compute the same ones.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DeltaLayout {
    /// The logical size in bytes.
    pub size: u64,
    /// The number of blocks, `ceil(size / 4096)`.
    pub blocks: u64,
    /// The map's length: one byte per block, rounded up to a multiple of 4096.
    pub map_len: u64,
    /// The map CRC table's length: four bytes per map page, rounded up to a multiple of 4096.
    pub crc_len: u64,
    /// The payload's offset: `4096 + map_len + crc_len`.
    pub payload_offset: u64,
}

impl DeltaLayout {
    /// The layout of a delta of `size` bytes.
    pub const fn new(size: u64) -> Self {
        let blocks = size.div_ceil(BLOCK);
        let map_len = round_up(blocks, MAP_PAGE);
        let crc_len = round_up(4 * (map_len / MAP_PAGE), 4096);
        DeltaLayout {
            size,
            blocks,
            map_len,
            crc_len,
            payload_offset: HEADER.saturating_add(map_len).saturating_add(crc_len),
        }
    }

    /// The map's offset in the file.
    pub const fn map_offset(&self) -> u64 {
        HEADER
    }

    /// The map CRC table's offset in the file.
    pub const fn crc_offset(&self) -> u64 {
        HEADER + self.map_len
    }

    /// The number of map pages.
    pub const fn map_pages(&self) -> u64 {
        self.map_len / MAP_PAGE
    }

    /// The file offset of block `block`'s payload.
    pub const fn block_offset(&self, block: u64) -> u64 {
        self.payload_offset
            .saturating_add(block.saturating_mul(BLOCK))
    }

    /// The exact length of a file that holds its payload.
    pub const fn file_length(&self) -> u64 {
        self.payload_offset.saturating_add(self.size)
    }

    /// The exact length of a remote part's descriptor, which ends after its map.
    pub const fn descriptor_length(&self) -> u64 {
        self.payload_offset
    }
}

/// The payload's offset in a delta of `size` bytes.
pub const fn payload_offset(size: u64) -> u64 {
    DeltaLayout::new(size).payload_offset
}

#[cfg(test)]
#[path = "delta.test.rs"]
mod tests;
