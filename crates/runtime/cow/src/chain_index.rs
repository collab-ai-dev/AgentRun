//! The chain index `<name>.index`: the owner of each block of the chain that the sealed delta
//! `<name>` heads, so a writer attaches over a chain by mapping one file instead of merging the
//! map of every file of the chain.
//!
//! ```text
//! offset 0      index header, 4096 bytes
//! offset 4096   page CRCs: one CRC32C per owner page, rounded up to 4096
//! offset O      owners: one owner byte per block, rounded up to 4096-byte pages, sparse
//! ```
//!
//! An attach reads the header and the CRC table, never an owner page; an owner page's CRC is
//! checked the first time a lookup touches it, and a mismatch fails only the lookups that reach
//! that page.

use std::sync::atomic::{AtomicU64, Ordering};

use snafu::ensure;

use crate::codec::{
    array, check_len, check_magic, check_size, check_zero, crc_without, put, round_up, to_usize,
    u32_at, u64_at,
};
use crate::delta::{BLOCK, MAX_LAYERS};
use crate::error::{ChecksumSnafu, Format, LengthSnafu, Result, ValueSnafu};

/// The magic of a chain index.
pub const INDEX_MAGIC: [u8; 8] = *b"ARCIX001";
/// The owner byte of an owned zero.
pub const OWNER_ZERO: u8 = 255;
/// The size of the index header and of one owner page.
pub const INDEX_PAGE: u64 = 4096;

const FORMAT: Format = Format::ChainIndex;
const PAGE: usize = INDEX_PAGE as usize;
const COUNT_AT: usize = 16;
const CRC_AT: usize = 20;
const INODES_AT: usize = 64;
const PAGE_BITS_AT: usize = 320;
const PAGE_BITS_LEN: usize = 2048;
const RESERVED_AT: usize = PAGE_BITS_AT + PAGE_BITS_LEN;

/// The owner of one block of a chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Owner {
    /// The raw base.
    Base,
    /// The k-th sealed file of the chain, newest first, k in 1..=`count`.
    Layer(u8),
    /// An owned zero.
    Zero,
}

impl Owner {
    /// The owner of `byte` in a chain of `count` sealed files; `None` for a byte past the chain.
    pub const fn from_byte(byte: u8, count: u8) -> Option<Self> {
        match byte {
            0 => Some(Owner::Base),
            OWNER_ZERO => Some(Owner::Zero),
            k if k <= count => Some(Owner::Layer(k)),
            _ => None,
        }
    }

    /// The owner byte.
    pub const fn as_byte(self) -> u8 {
        match self {
            Owner::Base => 0,
            Owner::Layer(k) => k,
            Owner::Zero => OWNER_ZERO,
        }
    }
}

/// Where each part of a chain index of a given size lies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IndexLayout {
    /// The number of blocks.
    pub blocks: u64,
    /// The number of owner pages, `ceil(blocks / 4096)`.
    pub owner_pages: u64,
    /// The CRC table's length: four bytes per owner page, rounded up to 4096.
    pub crc_len: u64,
    /// The owner pages' offset, `4096 + crc_len`.
    pub owners_offset: u64,
    /// The file's exact length: the end of the last owner page.
    pub file_length: u64,
}

impl IndexLayout {
    /// The layout of the index of a chain of `size` bytes.
    pub const fn new(size: u64) -> Self {
        let blocks = size.div_ceil(BLOCK);
        let owner_pages = blocks.div_ceil(INDEX_PAGE);
        let crc_len = round_up(4 * owner_pages, INDEX_PAGE);
        let owners_offset = INDEX_PAGE + crc_len;
        IndexLayout {
            blocks,
            owner_pages,
            crc_len,
            owners_offset,
            file_length: owners_offset + owner_pages * INDEX_PAGE,
        }
    }
}

/// The fixed part of a chain index: its 4096-byte header and its page CRC table, validated and
/// held in memory. A reader that loads owner pages on demand (from a mapping or a file) checks
/// each page against it the first time it touches the page.
#[derive(Clone, PartialEq, Eq)]
pub struct IndexHeader {
    size: u64,
    inodes: Vec<u64>,
    layout: IndexLayout,
    page_bits: Box<[u8]>,
    crcs: Box<[u8]>,
}

impl std::fmt::Debug for IndexHeader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("IndexHeader")
            .field("size", &self.size)
            .field("inodes", &self.inodes)
            .field("layout", &self.layout)
            .finish_non_exhaustive()
    }
}

impl IndexHeader {
    /// Decodes and validates the 4096 header bytes. The CRC table is not read yet:
    /// [`IndexHeader::layout`] says how long it is, and [`IndexHeader::attach_crcs`] checks it.
    pub fn decode(header: &[u8]) -> Result<Self> {
        check_len(FORMAT, "header", header.len(), PAGE)?;
        let header = &header[..PAGE];
        check_magic(FORMAT, array(header, 0), &INDEX_MAGIC, 3)?;
        let stored = u32_at(header, CRC_AT);
        let computed = crc_without(header, CRC_AT);
        ensure!(
            stored == computed,
            ChecksumSnafu {
                format: FORMAT,
                field: "header_crc",
                stored,
                computed,
            }
        );
        let size = u64_at(header, 8);
        check_size(FORMAT, size)?;
        let count = header[COUNT_AT];
        check_count(usize::from(count))?;
        check_zero(FORMAT, "reserved", &header[COUNT_AT + 1..CRC_AT], 17)?;
        check_zero(FORMAT, "reserved", &header[CRC_AT + 4..INODES_AT], 24)?;
        check_zero(
            FORMAT,
            "reserved",
            &header[RESERVED_AT..],
            RESERVED_AT as u64,
        )?;
        let mut inodes = Vec::with_capacity(usize::from(count));
        for i in 0..MAX_LAYERS {
            let inode = u64_at(header, INODES_AT + 8 * i);
            let used = i < usize::from(count);
            ensure!(
                used == (inode != 0),
                ValueSnafu {
                    format: FORMAT,
                    field: "inodes",
                    value: i as u64,
                    reason: if used {
                        "the inode of a sealed file of the chain is zero"
                    } else {
                        "an inode past the chain's count is not zero"
                    },
                }
            );
            if used {
                inodes.push(inode);
            }
        }
        let layout = IndexLayout::new(size);
        let page_bits = &header[PAGE_BITS_AT..RESERVED_AT];
        // A valid size has at most 16,384 owner pages, one bit each in 2,048 bytes.
        let pages = layout.owner_pages as usize;
        for (i, byte) in page_bits.iter().enumerate().skip(pages / 8) {
            let used = pages.saturating_sub(i * 8).min(8);
            let mask = if used == 8 { 0 } else { 0xFFu8 << used };
            ensure!(
                byte & mask == 0,
                ValueSnafu {
                    format: FORMAT,
                    field: "page_bits",
                    value: (PAGE_BITS_AT + i) as u64,
                    reason: "a bit past the last owner page is set",
                }
            );
        }
        Ok(IndexHeader {
            size,
            inodes,
            layout,
            page_bits: page_bits.into(),
            crcs: Box::default(),
        })
    }

    /// Checks the file's length and its page CRC table (`layout().crc_len` bytes at offset
    /// 4096), and keeps the table: a page whose bit is clear has a zero CRC, and the bytes past
    /// the last entry are zero.
    pub fn attach_crcs(&mut self, crcs: &[u8], file_length: u64) -> Result<()> {
        let layout = self.layout;
        ensure!(
            file_length == layout.file_length,
            ValueSnafu {
                format: FORMAT,
                field: "file_length",
                value: file_length,
                reason: "the file's length is not the one its size makes it",
            }
        );
        ensure!(
            crcs.len() as u64 == layout.crc_len,
            LengthSnafu {
                format: FORMAT,
                field: "page_crc",
                expected: layout.crc_len,
                actual: crcs.len() as u64,
            }
        );
        let pages = layout.owner_pages as usize;
        for page in 0..pages {
            if page_bit(&self.page_bits, page) {
                continue;
            }
            let stored = u32_at(crcs, 4 * page);
            ensure!(
                stored == 0,
                ChecksumSnafu {
                    format: FORMAT,
                    field: "page_crc",
                    stored,
                    computed: 0u32,
                }
            );
        }
        check_zero(
            FORMAT,
            "reserved",
            &crcs[4 * pages..],
            (PAGE + 4 * pages) as u64,
        )?;
        self.crcs = crcs.into();
        Ok(())
    }

    /// The chain's logical size.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The number of sealed files of the chain.
    pub fn count(&self) -> u8 {
        // At most 32: `decode` refuses more.
        self.inodes.len() as u8
    }

    /// The inode of each sealed file, newest first.
    pub fn inodes(&self) -> &[u64] {
        &self.inodes
    }

    /// Where each part of the file lies.
    pub fn layout(&self) -> IndexLayout {
        self.layout
    }

    /// Whether owner page `page` holds an owner other than the base; a page whose bit is clear
    /// is a hole and every block of it is the base's.
    pub fn page_holds_owners(&self, page: u64) -> bool {
        page < self.layout.owner_pages && page_bit(&self.page_bits, page as usize)
    }

    /// The file offset of owner page `page`.
    pub fn page_offset(&self, page: u64) -> u64 {
        self.layout.owners_offset + page * INDEX_PAGE
    }

    /// Checks the CRC of owner page `page` against the table.
    pub fn check_page(&self, page: u64, owners: &[u8]) -> Result<()> {
        ensure!(
            owners.len() == PAGE && page < self.layout.owner_pages,
            LengthSnafu {
                format: FORMAT,
                field: "owner_page",
                expected: INDEX_PAGE,
                actual: owners.len() as u64,
            }
        );
        let at = 4 * page as usize;
        ensure!(
            self.crcs.len() >= at + 4,
            LengthSnafu {
                format: FORMAT,
                field: "page_crc",
                expected: (at + 4) as u64,
                actual: self.crcs.len() as u64,
            }
        );
        let stored = u32_at(&self.crcs, at);
        let computed = crc32c::crc32c(owners);
        ensure!(
            stored == computed,
            ChecksumSnafu {
                format: FORMAT,
                field: "page_crc",
                stored,
                computed,
            }
        );
        Ok(())
    }

    /// Checks owner page `page`, which is marked as holding an owner other than the base: its
    /// CRC, each owner byte, and that it holds one.
    pub fn check_owners(&self, page: u64, owners: &[u8]) -> Result<()> {
        self.check_page(page, owners)?;
        self.check_owner_bytes(page, owners)
    }

    fn check_owner_bytes(&self, page: u64, owners: &[u8]) -> Result<()> {
        for (block, byte) in (page * INDEX_PAGE..).zip(owners) {
            let valid = if block < self.layout.blocks {
                Owner::from_byte(*byte, self.count()).is_some()
            } else {
                *byte == 0
            };
            ensure!(
                valid,
                ValueSnafu {
                    format: FORMAT,
                    field: "owner",
                    value: block,
                    reason: "the owner byte is past the chain",
                }
            );
        }
        ensure!(
            owners.iter().any(|b| *b != 0),
            ValueSnafu {
                format: FORMAT,
                field: "page_bits",
                value: page,
                reason: "a page marked as holding an owner holds only the base",
            }
        );
        Ok(())
    }

    /// The owner of `block` read from its owner page `owners`, which the caller checked.
    pub fn owner_in_page(&self, block: u64, owners: &[u8]) -> Result<Owner> {
        let byte = owners
            .get((block % INDEX_PAGE) as usize)
            .copied()
            .unwrap_or(u8::MAX - 1);
        self.owner_of(block, byte)
    }

    /// The owner of `block`, whose owner byte is `byte`.
    pub fn owner_of(&self, block: u64, byte: u8) -> Result<Owner> {
        Owner::from_byte(byte, self.count()).ok_or_else(|| {
            ValueSnafu {
                format: FORMAT,
                field: "owner",
                value: block,
                reason: "the owner byte is past the chain",
            }
            .build()
        })
    }

    /// Refuses a block past the chain's end.
    pub fn check_block(&self, block: u64) -> Result<()> {
        ensure!(
            block < self.layout.blocks,
            ValueSnafu {
                format: FORMAT,
                field: "block",
                value: block,
                reason: "the block is past the chain's end",
            }
        );
        Ok(())
    }
}

/// A chain index attached over the bytes of its file (a read-only shared mapping).
pub struct ChainIndex<'a> {
    header: IndexHeader,
    owners: &'a [u8],
    /// One bit per owner page whose CRC a lookup has checked.
    checked: Box<[AtomicU64]>,
}

impl std::fmt::Debug for ChainIndex<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChainIndex")
            .field("header", &self.header)
            .finish_non_exhaustive()
    }
}

impl<'a> ChainIndex<'a> {
    /// Attaches an index: validates the header, the file's exact length and the CRC table, and
    /// reads no owner page.
    pub fn attach(file: &'a [u8]) -> Result<Self> {
        let mut header = IndexHeader::decode(file)?;
        let layout = header.layout;
        ensure!(
            file.len() as u64 == layout.file_length,
            ValueSnafu {
                format: FORMAT,
                field: "file_length",
                value: file.len() as u64,
                reason: "the file's length is not the one its size makes it",
            }
        );
        let owners_at = to_usize(FORMAT, "file_length", layout.owners_offset)?;
        header.attach_crcs(&file[PAGE..owners_at], file.len() as u64)?;
        let pages = layout.owner_pages as usize;
        let checked = (0..pages.div_ceil(64)).map(|_| AtomicU64::new(0)).collect();
        Ok(ChainIndex {
            header,
            owners: &file[owners_at..],
            checked,
        })
    }

    /// The fixed part of the index.
    pub fn header(&self) -> &IndexHeader {
        &self.header
    }

    /// Attaches an index and checks every owner page: its CRC, each owner byte, and that a page
    /// marked as holding an owner other than the base does.
    pub fn decode(file: &'a [u8]) -> Result<Self> {
        let index = Self::attach(file)?;
        for page in 0..index.header.layout.owner_pages as usize {
            if page_bit(&index.header.page_bits, page) {
                let owners = index.checked_page(page)?;
                index.header.check_owner_bytes(page as u64, owners)?;
            }
        }
        Ok(index)
    }

    /// Encodes the index of a chain of `size` bytes: `inodes` names its sealed files newest
    /// first, `owners` holds one owner byte per block.
    pub fn encode(size: u64, inodes: &[u64], owners: &[u8]) -> Result<Vec<u8>> {
        Self::encode_pages(size, inodes, owners, 0..IndexLayout::new(size).owner_pages)
    }

    /// Encodes the index that [`ChainIndex::encode`] encodes, where only the pages `pages` of
    /// `owners` hold an owner other than the base: no other is looked at.
    pub fn encode_pages(
        size: u64,
        inodes: &[u64],
        owners: &[u8],
        pages: impl Iterator<Item = u64>,
    ) -> Result<Vec<u8>> {
        check_size(FORMAT, size)?;
        check_count(inodes.len())?;
        if let Some(i) = inodes.iter().position(|inode| *inode == 0) {
            return ValueSnafu {
                format: FORMAT,
                field: "inodes",
                value: i as u64,
                reason: "the inode of a sealed file of the chain is zero",
            }
            .fail();
        }
        let layout = IndexLayout::new(size);
        ensure!(
            owners.len() as u64 == layout.blocks,
            LengthSnafu {
                format: FORMAT,
                field: "owners",
                expected: layout.blocks,
                actual: owners.len() as u64,
            }
        );
        // `count` is at most 32 after `check_count`.
        let count = inodes.len() as u8;
        let mut file = vec![0u8; to_usize(FORMAT, "file_length", layout.file_length)?];
        let owners_at = layout.owners_offset as usize;
        for page in pages.take_while(|page| *page < layout.owner_pages) {
            let page = page as usize;
            let chunk = &owners[page * PAGE..owners.len().min((page + 1) * PAGE)];
            if chunk.iter().all(|b| *b == 0) {
                continue;
            }
            let past = |b: &u8| Owner::from_byte(*b, count).is_none();
            if let Some(at) = chunk.iter().position(past) {
                return ValueSnafu {
                    format: FORMAT,
                    field: "owner",
                    value: (page * PAGE + at) as u64,
                    reason: "the owner byte is past the chain",
                }
                .fail();
            }
            let at = owners_at + page * PAGE;
            file[at..at + chunk.len()].copy_from_slice(chunk);
            let crc = crc32c::crc32c(&file[at..at + PAGE]);
            put(&mut file, PAGE + 4 * page, &crc.to_le_bytes());
            file[PAGE_BITS_AT + page / 8] |= 1 << (page % 8);
        }
        put(&mut file, 0, &INDEX_MAGIC);
        put(&mut file, 8, &size.to_le_bytes());
        file[COUNT_AT] = count;
        for (i, inode) in inodes.iter().enumerate() {
            put(&mut file, INODES_AT + 8 * i, &inode.to_le_bytes());
        }
        let crc = crc_without(&file[..PAGE], CRC_AT);
        put(&mut file, CRC_AT, &crc.to_le_bytes());
        Ok(file)
    }

    /// The chain's logical size.
    pub fn size(&self) -> u64 {
        self.header.size
    }

    /// The number of sealed files of the chain.
    pub fn count(&self) -> u8 {
        self.header.count()
    }

    /// The inode of each sealed file, newest first.
    pub fn inodes(&self) -> &[u64] {
        &self.header.inodes
    }

    /// Where each part of the file lies.
    pub fn layout(&self) -> IndexLayout {
        self.header.layout
    }

    /// The owner of block `block`. Checks the CRC of the block's owner page the first time a
    /// lookup touches it.
    pub fn owner(&self, block: u64) -> Result<Owner> {
        self.header.check_block(block)?;
        // Below `blocks`, so below `owner_pages * 4096`, which fits the file's slice.
        let page = (block / INDEX_PAGE) as usize;
        if !page_bit(&self.header.page_bits, page) {
            return Ok(Owner::Base);
        }
        let owners = self.checked_page(page)?;
        self.header.owner_in_page(block, owners)
    }

    /// Every block whose owner is not the base, in block order. Each page's CRC is checked as
    /// it is reached.
    pub fn owners(&self) -> impl Iterator<Item = Result<(u64, Owner)>> + '_ {
        let layout = self.header.layout;
        (0..layout.owner_pages as usize)
            .filter(|page| page_bit(&self.header.page_bits, *page))
            .flat_map(move |page| {
                let start = page as u64 * INDEX_PAGE;
                let end = (start + INDEX_PAGE).min(layout.blocks);
                (start..end).filter_map(move |block| match self.owner(block) {
                    Ok(Owner::Base) => None,
                    Ok(owner) => Some(Ok((block, owner))),
                    Err(error) => Some(Err(error)),
                })
            })
    }

    /// One byte per block, as [`ChainIndex::encode`] takes them.
    pub fn to_owner_bytes(&self) -> Result<Vec<u8>> {
        let mut bytes = vec![0u8; to_usize(FORMAT, "owners", self.header.layout.blocks)?];
        for entry in self.owners() {
            let (block, owner) = entry?;
            bytes[block as usize] = owner.as_byte();
        }
        Ok(bytes)
    }

    /// The bytes of owner page `page`, its CRC checked once.
    fn checked_page(&self, page: usize) -> Result<&'a [u8]> {
        let owners = &self.owners[page * PAGE..(page + 1) * PAGE];
        let word = &self.checked[page / 64];
        let bit = 1u64 << (page % 64);
        // A race only checks a page twice.
        if word.load(Ordering::Relaxed) & bit != 0 {
            return Ok(owners);
        }
        self.header.check_page(page as u64, owners)?;
        word.fetch_or(bit, Ordering::Relaxed);
        Ok(owners)
    }
}

/// Whether owner page `page` is marked as holding an owner other than the base.
fn page_bit(page_bits: &[u8], page: usize) -> bool {
    page_bits[page / 8] >> (page % 8) & 1 == 1
}

fn check_count(count: usize) -> Result<()> {
    ensure!(
        (1..=MAX_LAYERS).contains(&count),
        ValueSnafu {
            format: FORMAT,
            field: "count",
            value: count as u64,
            reason: "a chain holds 1 to 32 sealed files",
        }
    );
    Ok(())
}

#[cfg(test)]
#[path = "chain_index.test.rs"]
mod tests;
