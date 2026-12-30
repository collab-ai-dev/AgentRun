//! The LSMT layer file (OverlayBD Native v1): header, data, index, trailer.

use std::fmt;
use std::io::Write;

use agentrun_artifact_format::{Extent, MAX_INDEX_ENTRIES};
use snafu::ResultExt;

use crate::error::{Refusal, Result, SinkFullSnafu, SinkSnafu, bad_input, refuse};

/// The slot of the header and of the trailer.
pub const LSMT_SLOT: u64 = 4096;
/// The `size` of an LSMT record.
pub const LSMT_RECORD_SIZE: u32 = 390;
/// A sector: the unit of a segment mapping.
pub const SECTOR: u64 = 512;
/// The most sectors of one segment mapping.
pub const MAX_MAPPING_SECTORS: u64 = 16_383;
/// The bytes of one segment mapping.
pub const MAPPING_BYTES: u64 = 16;
/// The record flag of a header.
pub const FLAG_HEADER: u32 = 1;
/// The record flag of a data file.
pub const FLAG_DATA: u32 = 2;
/// The record flag of a sealed file.
pub const FLAG_SEALED: u32 = 4;

const MAGIC0: u64 = 0x0002_0100_544d_534c;
const MAGIC1: [u8; 16] = [
    0x65, 0x7e, 0x63, 0xd2, 0x94, 0x44, 0x08, 0x4c, 0xa2, 0xd2, 0xc8, 0xec, 0x4f, 0xcf, 0xae, 0x8a,
];
const OFFSET_BITS: u32 = 50;
const MEDIA_BITS: u32 = 55;
const OFFSET_MASK: u64 = (1 << OFFSET_BITS) - 1;
const MEDIA_MASK: u64 = (1 << MEDIA_BITS) - 1;
/// The offset upstream writes in the mappings that pad its index; a reader skips them.
const PADDING_OFFSET: u64 = OFFSET_MASK;

/// A segment mapping: a run of the virtual disk, in sectors, that a layer holds at an offset in
/// its file, or that reads as zero. Its 16 bytes are two little-endian u64: `offset` (bits
/// 0..50) and `length` (50..64); `media_offset` (0..55), `zeroed` (55) and `tag` (56..64).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct SegmentMapping {
    lo: u64,
    hi: u64,
}

impl SegmentMapping {
    /// A mapping of `length` sectors (1 to 16,383) at sector `offset`, held at sector
    /// `media_offset` of the layer file, or reading as zero.
    pub fn new(offset: u64, length: u64, media_offset: u64, zeroed: bool) -> Option<Self> {
        if offset > OFFSET_MASK
            || length == 0
            || length > MAX_MAPPING_SECTORS
            || media_offset > MEDIA_MASK
        {
            return None;
        }
        Some(SegmentMapping {
            lo: offset | (length << OFFSET_BITS),
            hi: media_offset | (u64::from(zeroed) << MEDIA_BITS),
        })
    }

    /// The mapping of 16 bytes.
    pub fn from_bytes(bytes: &[u8; 16]) -> Self {
        let (lo, hi) = bytes.split_at(8);
        let mut a = [0u8; 8];
        let mut b = [0u8; 8];
        a.copy_from_slice(lo);
        b.copy_from_slice(hi);
        SegmentMapping {
            lo: u64::from_le_bytes(a),
            hi: u64::from_le_bytes(b),
        }
    }

    /// The mapping's 16 bytes.
    pub fn to_bytes(&self) -> [u8; 16] {
        let mut out = [0u8; 16];
        out[..8].copy_from_slice(&self.lo.to_le_bytes());
        out[8..].copy_from_slice(&self.hi.to_le_bytes());
        out
    }

    /// The first sector of the virtual disk.
    pub fn offset(&self) -> u64 {
        self.lo & OFFSET_MASK
    }

    /// The number of sectors.
    pub fn length(&self) -> u64 {
        self.lo >> OFFSET_BITS
    }

    /// The sector after the last.
    pub fn end(&self) -> u64 {
        self.offset() + self.length()
    }

    /// The first sector inside the layer file.
    pub fn media_offset(&self) -> u64 {
        self.hi & MEDIA_MASK
    }

    /// Whether the run reads as zero.
    pub fn zeroed(&self) -> bool {
        (self.hi >> MEDIA_BITS) & 1 == 1
    }

    /// The tag: zero on disk; a merged view's layer position.
    pub fn tag(&self) -> u8 {
        (self.hi >> 56) as u8
    }

    /// The mapping with tag `tag`.
    pub fn with_tag(self, tag: u8) -> Self {
        SegmentMapping {
            lo: self.lo,
            hi: (self.hi & !(0xff << 56)) | (u64::from(tag) << 56),
        }
    }

    /// The part before sector `at` (inside the run).
    pub(crate) fn front(self, at: u64) -> Self {
        let length = at - self.offset();
        SegmentMapping {
            lo: self.offset() | (length << OFFSET_BITS),
            hi: self.hi,
        }
    }

    /// The part from sector `at` (inside the run).
    pub(crate) fn tail_from(self, at: u64) -> Self {
        let delta = at - self.offset();
        let media = if self.zeroed() {
            self.media_offset()
        } else {
            self.media_offset() + delta
        };
        SegmentMapping {
            lo: at | ((self.length() - delta) << OFFSET_BITS),
            hi: (self.hi & !MEDIA_MASK) | media,
        }
    }
}

impl fmt::Debug for SegmentMapping {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SegmentMapping")
            .field("offset", &self.offset())
            .field("length", &self.length())
            .field("media_offset", &self.media_offset())
            .field("zeroed", &self.zeroed())
            .field("tag", &self.tag())
            .finish()
    }
}

/// An LSMT record: the header's or the trailer's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LsmtRecord {
    /// Bit 0 header, bit 1 data file, bit 2 sealed.
    pub flags: u32,
    /// The byte offset of the index.
    pub index_offset: u64,
    /// The number of mappings.
    pub index_entries: u64,
    /// The assembled disk's size.
    pub virtual_size: u64,
}

impl LsmtRecord {
    /// The record's 4 KiB slot: the 390-byte record (UUIDs zero, upstream's version bytes 1)
    /// and zeros.
    pub fn encode(&self) -> [u8; LSMT_SLOT as usize] {
        let mut out = [0u8; LSMT_SLOT as usize];
        out[0..8].copy_from_slice(&MAGIC0.to_le_bytes());
        out[8..24].copy_from_slice(&MAGIC1);
        out[24..28].copy_from_slice(&LSMT_RECORD_SIZE.to_le_bytes());
        out[28..32].copy_from_slice(&self.flags.to_le_bytes());
        out[32..40].copy_from_slice(&self.index_offset.to_le_bytes());
        out[40..48].copy_from_slice(&self.index_entries.to_le_bytes());
        out[48..56].copy_from_slice(&self.virtual_size.to_le_bytes());
        out[132] = 1;
        out[133] = 1;
        out
    }

    /// Decodes a record from the first 56 bytes of a slot; its magic and size are checked.
    pub fn decode(slot: &[u8]) -> Result<Self> {
        let Some(r) = slot.get(..56) else {
            return refuse("an LSMT record", Refusal::Layout, "shorter than 56 bytes");
        };
        if le_u64(r, 0) != MAGIC0 || r.get(8..24) != Some(&MAGIC1[..]) {
            return refuse("an LSMT record", Refusal::Magic, "not an LSMT record");
        }
        let size = le_u32(r, 24);
        if size != LSMT_RECORD_SIZE {
            return refuse(
                "an LSMT record",
                Refusal::Size,
                format!("a size of {size}, not 390"),
            );
        }
        Ok(LsmtRecord {
            flags: le_u32(r, 28),
            index_offset: le_u64(r, 32),
            index_entries: le_u64(r, 40),
            virtual_size: le_u64(r, 48),
        })
    }
}

pub(crate) fn le_u64(bytes: &[u8], at: usize) -> u64 {
    let mut b = [0u8; 8];
    if let Some(s) = bytes.get(at..at + 8) {
        b.copy_from_slice(s);
    }
    u64::from_le_bytes(b)
}

pub(crate) fn le_u32(bytes: &[u8], at: usize) -> u32 {
    let mut b = [0u8; 4];
    if let Some(s) = bytes.get(at..at + 4) {
        b.copy_from_slice(s);
    }
    u32::from_le_bytes(b)
}

/// One sealed LSMT layer: its virtual size and its segment mappings, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LsmtLayer {
    virtual_size: u64,
    index_offset: u64,
    index_entries: u64,
    mappings: Vec<SegmentMapping>,
}

impl LsmtLayer {
    /// Checks a layer file's header and trailer slots for a file of `file_len` bytes; answers
    /// the trailer, which locates the index.
    pub fn check_records(header: &[u8], trailer: &[u8], file_len: u64) -> Result<LsmtRecord> {
        let h = LsmtRecord::decode(header)?;
        let t = LsmtRecord::decode(trailer)?;
        if h.flags & FLAG_HEADER == 0
            || t.flags & FLAG_HEADER != 0
            || t.flags & (FLAG_DATA | FLAG_SEALED) != FLAG_DATA | FLAG_SEALED
        {
            return refuse(
                "an LSMT layer",
                Refusal::Flags,
                format!("header flags {:#x}, trailer flags {:#x}", h.flags, t.flags),
            );
        }
        if h.virtual_size != t.virtual_size || !t.virtual_size.is_multiple_of(SECTOR) {
            return refuse(
                "an LSMT layer",
                Refusal::VirtualSize,
                "records that disagree, or not whole sectors",
            );
        }
        let index_end = t
            .index_entries
            .checked_mul(MAPPING_BYTES)
            .and_then(|n| n.checked_add(t.index_offset));
        if t.index_entries > MAX_INDEX_ENTRIES {
            return refuse(
                "an LSMT layer",
                Refusal::Index,
                format!("{} mappings, above {MAX_INDEX_ENTRIES}", t.index_entries),
            );
        }
        if t.index_offset < LSMT_SLOT
            || file_len < 2 * LSMT_SLOT
            || index_end.is_none_or(|end| end > file_len - LSMT_SLOT)
        {
            return refuse(
                "an LSMT layer",
                Refusal::Index,
                "an index outside the layer's data and trailer",
            );
        }
        Ok(t)
    }

    /// The layer of a checked trailer and the index's bytes. Upstream's padding mappings are
    /// skipped; every other mapping must be untagged, ordered, inside the disk and, holding
    /// data, inside the layer's data.
    pub fn from_index(trailer: &LsmtRecord, index: &[u8]) -> Result<Self> {
        if index.len() as u64 != trailer.index_entries * MAPPING_BYTES {
            return refuse(
                "an LSMT layer",
                Refusal::Index,
                "an index of another length",
            );
        }
        let disk_sectors = trailer.virtual_size / SECTOR;
        let data_end = trailer.index_offset / SECTOR;
        let mut mappings = Vec::with_capacity(index.len() / MAPPING_BYTES as usize);
        let mut previous_end = 0u64;
        for raw in index.chunks_exact(MAPPING_BYTES as usize) {
            let mut bytes = [0u8; 16];
            bytes.copy_from_slice(raw);
            let m = SegmentMapping::from_bytes(&bytes);
            if m.offset() == PADDING_OFFSET {
                continue;
            }
            if m.tag() != 0 {
                return refuse("an LSMT layer", Refusal::Tag, "a mapping tagged on disk");
            }
            if m.length() == 0 || m.offset() < previous_end || m.end() > disk_sectors {
                return refuse(
                    "an LSMT layer",
                    Refusal::Mapping,
                    format!("{m:?} is empty, out of order or past the disk"),
                );
            }
            if !m.zeroed()
                && (m.media_offset() < LSMT_SLOT / SECTOR
                    || m.media_offset() + m.length() > data_end)
            {
                return refuse(
                    "an LSMT layer",
                    Refusal::Mapping,
                    format!("{m:?} maps outside the layer's data"),
                );
            }
            previous_end = m.end();
            mappings.push(m);
        }
        Ok(LsmtLayer {
            virtual_size: trailer.virtual_size,
            index_offset: trailer.index_offset,
            index_entries: trailer.index_entries,
            mappings,
        })
    }

    /// Decodes a whole layer file in memory.
    pub fn decode(file: &[u8]) -> Result<Self> {
        let len = file.len() as u64;
        if len < 2 * LSMT_SLOT {
            return refuse(
                "an LSMT layer",
                Refusal::Layout,
                "shorter than its two records",
            );
        }
        let (header, rest) = file.split_at(LSMT_SLOT as usize);
        let trailer_slot = rest
            .get(rest.len() - LSMT_SLOT as usize..)
            .unwrap_or_default();
        let trailer = LsmtLayer::check_records(header, trailer_slot, len)?;
        let start = trailer.index_offset as usize;
        let index = file
            .get(start..start + (trailer.index_entries * MAPPING_BYTES) as usize)
            .unwrap_or_default();
        LsmtLayer::from_index(&trailer, index)
    }

    /// The assembled disk's size.
    pub fn virtual_size(&self) -> u64 {
        self.virtual_size
    }

    /// The index's extent in the layer file, as the trailer names it.
    pub fn index(&self) -> Extent {
        Extent {
            offset: self.index_offset,
            length: self.index_entries * MAPPING_BYTES,
        }
    }

    /// The number of mappings the trailer names, padding included.
    pub fn index_entries(&self) -> u64 {
        self.index_entries
    }

    /// The mappings, in disk order, padding left out. A layer of an open chain has none: the
    /// chain keeps those that show in its merged view.
    pub fn mappings(&self) -> &[SegmentMapping] {
        &self.mappings
    }

    /// Takes the mappings out: what the layer's reads by place in its file do without.
    pub(crate) fn take_mappings(&mut self) -> Vec<SegmentMapping> {
        std::mem::take(&mut self.mappings)
    }

    /// Encodes a layer file of `mappings` (in order) over `data`, the layer's own sectors,
    /// written after the header: header, data, the index padded with zeros to 4 KiB, trailer.
    /// Nothing places the mappings; [`LayerEncoder`] does.
    pub fn encode(virtual_size: u64, mappings: &[SegmentMapping], data: &[u8]) -> Result<Vec<u8>> {
        if !(data.len() as u64).is_multiple_of(SECTOR) {
            return bad_input("layer data that is not whole sectors");
        }
        let index_offset = LSMT_SLOT + data.len() as u64;
        let index_len = mappings.len() as u64 * MAPPING_BYTES;
        let padded = index_len.next_multiple_of(LSMT_SLOT);
        let mut out = Vec::with_capacity((index_offset + padded + LSMT_SLOT) as usize);
        out.extend_from_slice(
            &LsmtRecord {
                flags: FLAG_HEADER | FLAG_DATA,
                index_offset: 0,
                index_entries: 0,
                virtual_size,
            }
            .encode(),
        );
        out.extend_from_slice(data);
        for m in mappings {
            out.extend_from_slice(&m.to_bytes());
        }
        out.resize((index_offset + padded) as usize, 0);
        out.extend_from_slice(
            &LsmtRecord {
                flags: FLAG_DATA | FLAG_SEALED,
                index_offset,
                index_entries: mappings.len() as u64,
                virtual_size,
            }
            .encode(),
        );
        Ok(out)
    }
}

/// What a finished layer is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerSummary {
    /// The assembled disk's size.
    pub virtual_size: u64,
    /// The layer file's size.
    pub layer_size: u64,
    /// The index's extent in the layer file.
    pub index: Extent,
    /// The number of mappings.
    pub index_entries: u64,
}

/// Writes one LSMT layer forward into a bounded sink, in upstream's exact layout.
///
/// Runs are given in ascending, non-overlapping order: each owned data block becomes a mapping
/// into the layer's data, each owned zero a `zeroed` mapping; neighbors merge while a mapping
/// stays within 16,383 sectors. A zeroed mapping's media offset is the data written so far, as
/// upstream's writer places it (upstream's reader refuses one before the data).
#[derive(Debug)]
pub struct LayerEncoder<W: Write> {
    sink: W,
    virtual_size: u64,
    limit: u64,
    written: u64,
    next_sector: u64,
    mappings: Vec<SegmentMapping>,
}

impl<W: Write> LayerEncoder<W> {
    /// Starts a layer of a disk of `virtual_size` bytes (whole sectors), writing its header.
    pub fn new(sink: W, virtual_size: u64) -> Result<Self> {
        LayerEncoder::with_limit(sink, virtual_size, u64::MAX)
    }

    /// Starts a layer that may not pass `limit` bytes.
    pub fn with_limit(sink: W, virtual_size: u64, limit: u64) -> Result<Self> {
        if !virtual_size.is_multiple_of(SECTOR) || virtual_size / SECTOR > OFFSET_MASK {
            return bad_input("a virtual size that is not whole sectors below 2^59 bytes");
        }
        let mut encoder = LayerEncoder {
            sink,
            virtual_size,
            limit,
            written: 0,
            next_sector: 0,
            mappings: Vec::new(),
        };
        let header = LsmtRecord {
            flags: FLAG_HEADER | FLAG_DATA,
            index_offset: 0,
            index_entries: 0,
            virtual_size,
        }
        .encode();
        encoder.write(&header)?;
        Ok(encoder)
    }

    fn write(&mut self, bytes: &[u8]) -> Result<()> {
        let written = self.written.saturating_add(bytes.len() as u64);
        if written > self.limit {
            return SinkFullSnafu { limit: self.limit }.fail();
        }
        self.sink.write_all(bytes).context(SinkSnafu)?;
        self.written = written;
        Ok(())
    }

    fn check_run(&self, offset: u64, length: u64) -> Result<(u64, u64)> {
        if !offset.is_multiple_of(SECTOR) || !length.is_multiple_of(SECTOR) || length == 0 {
            return bad_input("a run that is empty or not whole sectors");
        }
        let first = offset / SECTOR;
        let sectors = length / SECTOR;
        if first < self.next_sector {
            return bad_input("runs out of order or overlapping");
        }
        if offset
            .checked_add(length)
            .is_none_or(|end| end > self.virtual_size)
        {
            return bad_input("a run past the disk");
        }
        Ok((first, sectors))
    }

    fn push(&mut self, mut first: u64, mut sectors: u64, mut media: u64, zeroed: bool) {
        if let Some(last) = self.mappings.last_mut()
            && last.zeroed() == zeroed
            && last.end() == first
            && (zeroed || last.media_offset() + last.length() == media)
        {
            let room = MAX_MAPPING_SECTORS - last.length();
            let take = room.min(sectors);
            if take > 0 {
                let grown = last.length() + take;
                *last = SegmentMapping {
                    lo: last.offset() | (grown << OFFSET_BITS),
                    hi: last.hi,
                };
                first += take;
                sectors -= take;
                if !zeroed {
                    media += take;
                }
            }
        }
        while sectors > 0 {
            let take = sectors.min(MAX_MAPPING_SECTORS);
            if let Some(m) = SegmentMapping::new(first, take, media, zeroed) {
                self.mappings.push(m);
            }
            first += take;
            sectors -= take;
            if !zeroed {
                media += take;
            }
        }
    }

    /// Appends `bytes` (whole sectors) as the data of the disk at byte `offset`.
    pub fn data(&mut self, offset: u64, bytes: &[u8]) -> Result<()> {
        let (first, sectors) = self.check_run(offset, bytes.len() as u64)?;
        let media = self.written / SECTOR;
        if media + sectors > MEDIA_MASK {
            return bad_input("a layer past 2^64 bytes");
        }
        self.write(bytes)?;
        self.push(first, sectors, media, false);
        self.next_sector = first + sectors;
        Ok(())
    }

    /// Marks `length` bytes of the disk at byte `offset` as reading zero.
    pub fn zero(&mut self, offset: u64, length: u64) -> Result<()> {
        let (first, sectors) = self.check_run(offset, length)?;
        let media = self.written / SECTOR;
        self.push(first, sectors, media, true);
        self.next_sector = first + sectors;
        Ok(())
    }

    /// The number of mappings so far.
    pub fn mapping_count(&self) -> usize {
        self.mappings.len()
    }

    /// Writes the index and the trailer; answers the sink and what the layer is.
    pub fn finish(mut self) -> Result<(W, LayerSummary)> {
        let index_offset = self.written;
        let entries = self.mappings.len() as u64;
        let index_len = entries * MAPPING_BYTES;
        let mappings = std::mem::take(&mut self.mappings);
        let mut block = Vec::with_capacity(LSMT_SLOT as usize);
        for m in &mappings {
            block.extend_from_slice(&m.to_bytes());
            if block.len() as u64 == LSMT_SLOT {
                self.write(&block)?;
                block.clear();
            }
        }
        if !block.is_empty() {
            block.resize(LSMT_SLOT as usize, 0);
            self.write(&block)?;
        }
        let trailer = LsmtRecord {
            flags: FLAG_DATA | FLAG_SEALED,
            index_offset,
            index_entries: entries,
            virtual_size: self.virtual_size,
        }
        .encode();
        self.write(&trailer)?;
        self.sink.flush().context(SinkSnafu)?;
        let summary = LayerSummary {
            virtual_size: self.virtual_size,
            layer_size: self.written,
            index: Extent {
                offset: index_offset,
                length: index_len,
            },
            index_entries: entries,
        };
        Ok((self.sink, summary))
    }
}

#[cfg(test)]
#[path = "lsmt.test.rs"]
mod tests;
