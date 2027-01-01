//! ZFile: a byte stream as fixed-size blocks, each compressed alone, with a jump table.

use std::cell::RefCell;
use std::io::{self, Write};

use std::sync::Arc;

use crate::buffers::{Decoded, Encoded};
use crate::crc::{BLOCK_SALT, crc32c_raw};
use crate::decoded::{BlockKey, CHECKSUMMED, KeptBlocks};
use crate::error::{Refusal, Result, SinkFullSnafu, SinkSnafu, bad_input, refuse};
use crate::frames::{FramePool, Frames};
use crate::lsmt::{le_u32, le_u64};
use crate::source::{ByteSource, read_again_at, read_at, read_held_at, withdraw_at};
use snafu::ResultExt;

/// The bytes of a ZFile record.
pub const ZFILE_RECORD_BYTES: u64 = 512;
/// The `size` of a ZFile record: its body.
pub const ZFILE_RECORD_SIZE: u32 = 96;
/// The most blocks of a ZFile.
pub const MAX_BLOCKS: u64 = 16_777_216;
/// The largest block.
pub const MAX_BLOCK_SIZE: u32 = 65_536;
/// The smallest block a reader reads.
pub const MIN_BLOCK_SIZE: u32 = 512;
/// The codec number of LZ4.
pub const CODEC_LZ4: u8 = 1;
/// The codec number of zstd.
pub const CODEC_ZSTD: u8 = 2;

/// Record flag: a header.
pub const FLAG_HEADER: u64 = 1;
/// Record flag: a data file.
pub const FLAG_DATA: u64 = 2;
/// Record flag: sealed.
pub const FLAG_SEALED: u64 = 4;
/// Record flag: the header holds the final geometry.
pub const FLAG_HEADER_AUTHORITATIVE: u64 = 8;
/// Record flag: the record's CRC32C (and the jump table's) is computed.
pub const FLAG_DIGEST: u64 = 16;
/// Record flag: the jump table is compressed, which no reader here reads.
pub const FLAG_INDEX_COMPRESSED: u64 = 32;

const MAGIC0: [u8; 8] = *b"ZFile\0\x01\0";
const MAGIC1: [u8; 16] = [
    0x74, 0x75, 0x6a, 0x69, 0x2e, 0x79, 0x79, 0x66, 0x40, 0x41, 0x6c, 0x69, 0x62, 0x61, 0x62, 0x61,
];

/// The longest frame of a block of `block` bytes: the LZ4 bound, a margin and the checksum.
pub fn max_frame(block: u32) -> u32 {
    block + block / 255 + 128 + 4
}

/// A ZFile record: the header's or the trailer's.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ZFileRecord {
    pub flags: u64,
    /// The byte offset of the jump table.
    pub index_offset: u64,
    /// The number of blocks.
    pub index_entries: u64,
    /// The decoded length.
    pub original_size: u64,
    /// The CRC32C (raw, seed 0) of the jump table.
    pub index_crc: u32,
    pub block_size: u32,
    pub codec: u8,
    /// Written, never read.
    pub level: u8,
    /// Upstream's dictionary switch; 0.
    pub use_dictionary: u8,
    /// Where the first block starts after the header; 0.
    pub dictionary_bytes: u32,
    /// Whether each block carries a CRC32C.
    pub block_checksums: bool,
}

impl ZFileRecord {
    /// The record's 512 bytes, with its CRC32C where the digest flag is set.
    pub fn encode(&self) -> [u8; ZFILE_RECORD_BYTES as usize] {
        let mut r = [0u8; ZFILE_RECORD_BYTES as usize];
        r[0..8].copy_from_slice(&MAGIC0);
        r[8..24].copy_from_slice(&MAGIC1);
        r[24..28].copy_from_slice(&ZFILE_RECORD_SIZE.to_le_bytes());
        r[32..40].copy_from_slice(&self.flags.to_le_bytes());
        r[40..48].copy_from_slice(&self.index_offset.to_le_bytes());
        r[48..56].copy_from_slice(&self.index_entries.to_le_bytes());
        r[56..64].copy_from_slice(&self.original_size.to_le_bytes());
        r[64..68].copy_from_slice(&self.index_crc.to_le_bytes());
        r[72..76].copy_from_slice(&self.block_size.to_le_bytes());
        r[76] = self.codec;
        r[77] = self.level;
        r[78] = self.use_dictionary;
        r[84..88].copy_from_slice(&self.dictionary_bytes.to_le_bytes());
        r[88] = u8::from(self.block_checksums);
        if self.flags & FLAG_DIGEST != 0 {
            let crc = crc32c_raw(0, &r);
            r[28..32].copy_from_slice(&crc.to_le_bytes());
        }
        r
    }

    /// Decodes a record, checking its magic and, where its digest flag is set, its CRC32C
    /// over all 512 bytes with the CRC field read as zero.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let Some(r) = bytes.get(..ZFILE_RECORD_BYTES as usize) else {
            return refuse("a ZFile record", Refusal::Layout, "shorter than 512 bytes");
        };
        if r.get(0..8) != Some(&MAGIC0[..]) || r.get(8..24) != Some(&MAGIC1[..]) {
            return refuse("a ZFile record", Refusal::Magic, "not a ZFile record");
        }
        let flags = le_u64(r, 32);
        if flags & FLAG_DIGEST != 0 {
            let mut copy = [0u8; ZFILE_RECORD_BYTES as usize];
            copy.copy_from_slice(r);
            copy[28..32].fill(0);
            if crc32c_raw(0, &copy) != le_u32(r, 28) {
                return refuse(
                    "a ZFile record",
                    Refusal::RecordCrc,
                    "its CRC32C does not match",
                );
            }
        }
        let size = le_u32(r, 24);
        if size != ZFILE_RECORD_SIZE {
            return refuse(
                "a ZFile record",
                Refusal::Size,
                format!("a size of {size}, not 96"),
            );
        }
        Ok(ZFileRecord {
            flags,
            index_offset: le_u64(r, 40),
            index_entries: le_u64(r, 48),
            original_size: le_u64(r, 56),
            index_crc: le_u32(r, 64),
            block_size: le_u32(r, 72),
            codec: r[76],
            level: r[77],
            use_dictionary: r[78],
            dictionary_bytes: le_u32(r, 84),
            block_checksums: r[88] != 0,
        })
    }
}

/// The offsets of a ZFile's frames, compact: a base per group of blocks and a small delta per
/// block. Groups are as long as keep a 16-bit delta whole; where that saves nothing, 32-bit
/// deltas over groups of 64.
#[derive(Clone, Debug, PartialEq, Eq)]
struct JumpTable {
    shift: u32,
    bases: Vec<u64>,
    deltas: Deltas,
    end: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Deltas {
    U16(Vec<u16>),
    U32(Vec<u32>),
}

/// The smallest block that a plan of a chain's memory counts with: an image tool has to be asked
/// for a smaller one.
const PLANNED_BLOCK: u32 = 4_096;

/// The most bytes that a ZFile of `original` decoded bytes in blocks of 4 KiB or larger takes for
/// its jump table: what it holds open, and what its open reads beside that.
pub(crate) fn table_bytes(original: u64) -> (u64, u64) {
    let read = original
        .div_ceil(u64::from(PLANNED_BLOCK))
        .saturating_mul(4);
    (JumpTable::most_bytes(original), read)
}

impl JumpTable {
    fn build(table: &[u8], data_start: u64, block: u32, min_frame: u32) -> Result<Self> {
        let frame_max = max_frame(block);
        // A power-of-two group whose largest delta fits 16 bits.
        let g16 = prev_power_of_two(u32::from(u16::MAX) / frame_max);
        let use_u16 = g16 >= 4;
        let shift = if use_u16 { g16.trailing_zeros() } else { 6 };
        let n = table.len() / 4;
        let mut bases = Vec::with_capacity(n.div_ceil(1 << shift));
        let mut d16 = Vec::new();
        let mut d32 = Vec::new();
        if use_u16 {
            d16.reserve_exact(n);
        } else {
            d32.reserve_exact(n);
        }
        let mut offset = data_start;
        let mut base = data_start;
        for (i, raw) in table.chunks_exact(4).enumerate() {
            let length = le_u32(raw, 0);
            if length <= min_frame || length > frame_max {
                return refuse(
                    "a ZFile",
                    Refusal::FrameLength,
                    format!("frame {i} of {length} bytes"),
                );
            }
            if i & ((1 << shift) - 1) == 0 {
                base = offset;
                bases.push(base);
            }
            let delta = offset - base;
            if use_u16 {
                d16.push(u16::try_from(delta).unwrap_or(u16::MAX));
            } else {
                d32.push(u32::try_from(delta).unwrap_or(u32::MAX));
            }
            offset += u64::from(length);
        }
        Ok(JumpTable {
            shift,
            bases,
            deltas: if use_u16 {
                Deltas::U16(d16)
            } else {
                Deltas::U32(d32)
            },
            end: offset,
        })
    }

    fn len(&self) -> u64 {
        match &self.deltas {
            Deltas::U16(d) => d.len() as u64,
            Deltas::U32(d) => d.len() as u64,
        }
    }

    /// The most bytes of the table of a file of `original` decoded bytes in blocks of
    /// [`PLANNED_BLOCK`] or larger, held open: two for a block and an eight-byte base for each
    /// eight blocks. Larger blocks take less, with the wider deltas that they need as well.
    fn most_bytes(original: u64) -> u64 {
        let blocks = original.div_ceil(u64::from(PLANNED_BLOCK));
        blocks.saturating_mul(3).saturating_add(8)
    }

    fn heap_bytes(&self) -> usize {
        let deltas = match &self.deltas {
            Deltas::U16(d) => std::mem::size_of_val(d.as_slice()),
            Deltas::U32(d) => std::mem::size_of_val(d.as_slice()),
        };
        deltas + std::mem::size_of_val(self.bases.as_slice())
    }

    fn offset(&self, block: u64) -> u64 {
        if block >= self.len() {
            return self.end;
        }
        let i = block as usize;
        let base = self.bases.get(i >> self.shift).copied().unwrap_or(self.end);
        let delta = match &self.deltas {
            Deltas::U16(d) => d.get(i).copied().map(u64::from),
            Deltas::U32(d) => d.get(i).copied().map(u64::from),
        };
        base + delta.unwrap_or(0)
    }
}

fn prev_power_of_two(x: u32) -> u32 {
    if x == 0 {
        0
    } else {
        1 << (31 - x.leading_zeros())
    }
}

/// Buffers a reader reuses across reads, so that a read allocates nothing once they have grown.
#[derive(Debug, Default)]
pub struct ReadScratch {
    frame: Vec<u8>,
    block: Vec<u8>,
}

impl ReadScratch {
    /// Empty buffers.
    pub fn new() -> Self {
        ReadScratch::default()
    }
}

/// An open ZFile: its geometry and jump table. Blocks are read through a [`ByteSource`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ZFile {
    record: ZFileRecord,
    data_start: u64,
    encoded_len: u64,
    jump: JumpTable,
    /// Whether both of its records carry a CRC32C.
    records_checked: bool,
}

/// The encoded bytes of touching frames that one read asks for at most.
const RUN_BYTES: u64 = 4 << 20;

/// The bytes a check of a whole file reads at once, where one frame is not longer.
const CHECK_BYTES: u64 = 1 << 20;

/// Touching frames that one read of the source brings: the blocks, the frames' range, and where
/// the first block starts in what is read.
#[derive(Clone, Copy, Debug)]
struct Run {
    first: u64,
    last: u64,
    from: u64,
    to: u64,
}

impl ZFile {
    /// Opens the ZFile `source` holds: its header, its trailer (unless the header says it holds
    /// the geometry) and its jump table. Records or a table that are refused are read again
    /// ([`ByteSource::read_again`]): the source may keep damaged bytes that nothing else checks.
    pub fn open<S: ByteSource + ?Sized>(source: &S) -> Result<Self> {
        let len = source.len();
        if len < 2 * ZFILE_RECORD_BYTES {
            return refuse("a ZFile", Refusal::Layout, "shorter than its two records");
        }
        let last = len - ZFILE_RECORD_BYTES;
        let mut header = [0u8; ZFILE_RECORD_BYTES as usize];
        read_at(source, 0, &mut header)?;
        let mut trailer = [0u8; ZFILE_RECORD_BYTES as usize];
        read_at(source, last, &mut trailer)?;
        let record = match ZFile::geometry(&header, &trailer, len) {
            Err(error) if error.refusal().is_some() => {
                let mut is_record = |bytes: &[u8]| ZFileRecord::decode(bytes).is_ok();
                read_again_at(source, 0, &mut header, &mut is_record)?;
                read_again_at(source, last, &mut trailer, &mut is_record)?;
                ZFile::geometry(&header, &trailer, len)
            }
            other => other,
        }?;
        let checked = ZFile::records_checked(&header, &trailer);
        let with_table = |table: &[u8]| ZFile::with_table(record, checked, table, len);
        let mut table = vec![0u8; (record.index_entries * 4) as usize];
        read_at(source, record.index_offset, &mut table)?;
        match with_table(&table) {
            Err(error) if error.refusal().is_some() => {
                let mut is_table = |bytes: &[u8]| with_table(bytes).is_ok();
                read_again_at(source, record.index_offset, &mut table, &mut is_table)?;
                with_table(&table)
            }
            other => other,
        }
    }

    /// Whether both records carry a CRC32C that holds.
    fn records_checked(header: &[u8], trailer: &[u8]) -> bool {
        [header, trailer].iter().all(|bytes| {
            ZFileRecord::decode(bytes).is_ok_and(|record| record.flags & FLAG_DIGEST != 0)
        })
    }

    /// Whether every byte of the file carries a checksum that this reader checks: both records,
    /// the jump table and each block, with nothing between them.
    pub fn checks_itself(&self) -> bool {
        self.records_checked
            && self.record.flags & FLAG_DIGEST != 0
            && self.record.block_checksums
            && self.record.index_offset + self.record.index_entries * 4 + ZFILE_RECORD_BYTES
                == self.encoded_len
    }

    /// Checks the CRC32C of every frame of `source`, decoding none, and withdraws each that does
    /// not hold; answers how many those were. Refused where the frames carry none.
    pub fn check_frames<S: ByteSource + ?Sized>(&self, source: &S) -> Result<u64> {
        if !self.record.block_checksums {
            return refuse("a ZFile", Refusal::Flags, "frames without a CRC32C");
        }
        let mut frames = Vec::new();
        let mut damaged = 0;
        let mut first = 0;
        while let Some((from, length)) = self.frame_extent(first) {
            let mut run = Run {
                first,
                last: first,
                from,
                to: from + u64::from(length),
            };
            while let Some((at, length)) = self.frame_extent(run.last + 1)
                && at + u64::from(length) - from <= CHECK_BYTES
            {
                run.last += 1;
                run.to = at + u64::from(length);
            }
            let read = room_for(&mut frames, run.to - run.from);
            read_at(source, run.from, read)?;
            for block in run.first..=run.last {
                let (at, length, frame) = self.frame_of(&run, read, block)?;
                match self.payload(block, frame) {
                    Ok(_) => {}
                    Err(error) if error.refusal() == Some(Refusal::BlockCrc) => {
                        withdraw_at(source, at, u64::from(length))?;
                        damaged += 1;
                    }
                    Err(error) => return Err(error),
                }
            }
            first = run.last + 1;
        }
        Ok(damaged)
    }

    /// The extent and the bytes of block `block`'s frame, in `read`, the bytes of `run`.
    fn frame_of<'a>(&self, run: &Run, read: &'a [u8], block: u64) -> Result<(u64, u32, &'a [u8])> {
        let extent = self.frame_extent(block).and_then(|(at, length)| {
            let start = usize::try_from(at.checked_sub(run.from)?).ok()?;
            let frame = read.get(start..start.checked_add(length as usize)?)?;
            Some((at, length, frame))
        });
        match extent {
            Some(extent) => Ok(extent),
            None => refuse("a ZFile", Refusal::Range, "a frame outside its run"),
        }
    }

    /// Opens a ZFile from its header, trailer and jump table, held apart from its blocks (a
    /// memory generation's frame index: the three back to back), for an encoded file of
    /// `encoded_len` bytes.
    pub fn from_frame_index(index: &[u8], encoded_len: u64) -> Result<Self> {
        let r = ZFILE_RECORD_BYTES as usize;
        if index.len() < 2 * r {
            return refuse(
                "a frame index",
                Refusal::Layout,
                "shorter than its two records",
            );
        }
        let (header, rest) = index.split_at(r);
        let (table, trailer) = rest.split_at(rest.len() - r);
        let record = ZFile::geometry(header, trailer, encoded_len)?;
        if table.len() as u64 != record.index_entries * 4 {
            return refuse(
                "a frame index",
                Refusal::Layout,
                "not 1,024 bytes and 4 per frame",
            );
        }
        let checked = ZFile::records_checked(header, trailer);
        ZFile::with_table(record, checked, table, encoded_len)
    }

    /// Decodes a whole ZFile in memory.
    pub fn decode_all(file: &[u8]) -> Result<Vec<u8>> {
        let zfile = ZFile::open(file)?;
        let mut out = vec![0u8; zfile.original_size() as usize];
        let mut scratch = ReadScratch::new();
        zfile.read_at(file, 0, &mut out, &mut scratch)?;
        Ok(out)
    }

    fn geometry(header: &[u8], trailer: &[u8], len: u64) -> Result<ZFileRecord> {
        let h = ZFileRecord::decode(header)?;
        if h.flags & FLAG_HEADER == 0 || h.flags & FLAG_DATA == 0 {
            return refuse(
                "a ZFile",
                Refusal::Flags,
                format!("header flags {:#x}", h.flags),
            );
        }
        let record = if h.flags & FLAG_HEADER_AUTHORITATIVE != 0 {
            h
        } else {
            let t = ZFileRecord::decode(trailer)?;
            if t.flags & FLAG_HEADER != 0
                || t.flags & (FLAG_DATA | FLAG_SEALED) != FLAG_DATA | FLAG_SEALED
            {
                return refuse(
                    "a ZFile",
                    Refusal::Flags,
                    format!("trailer flags {:#x}", t.flags),
                );
            }
            t
        };
        if record.flags & FLAG_INDEX_COMPRESSED != 0 {
            return refuse("a ZFile", Refusal::Flags, "a compressed jump table");
        }
        let block = record.block_size;
        if !block.is_power_of_two()
            || !(MIN_BLOCK_SIZE..=MAX_BLOCK_SIZE).contains(&block)
            || !(1..=MAX_BLOCKS).contains(&record.index_entries)
            || record.use_dictionary != 0
            || record.dictionary_bytes != 0
        {
            return refuse(
                "a ZFile",
                Refusal::Geometry,
                format!(
                    "{} blocks of {block} bytes, dictionary {}",
                    record.index_entries, record.dictionary_bytes
                ),
            );
        }
        if record.codec != CODEC_LZ4 && record.codec != CODEC_ZSTD {
            return refuse(
                "a ZFile",
                Refusal::Codec,
                format!("codec {} (LZ4 and zstd are decoded here)", record.codec),
            );
        }
        if record.original_size.div_ceil(u64::from(block)) != record.index_entries {
            return refuse(
                "a ZFile",
                Refusal::OriginalSize,
                format!(
                    "{} bytes are not {} blocks of {block}",
                    record.original_size, record.index_entries
                ),
            );
        }
        let table_end = record.index_offset.checked_add(record.index_entries * 4);
        let trailer_at = len.checked_sub(ZFILE_RECORD_BYTES);
        if record.index_offset < ZFILE_RECORD_BYTES
            || table_end.is_none_or(|end| trailer_at.is_none_or(|at| end > at))
        {
            return refuse("a ZFile", Refusal::Layout, "a jump table outside the file");
        }
        Ok(record)
    }

    fn with_table(record: ZFileRecord, checked: bool, table: &[u8], len: u64) -> Result<Self> {
        if record.flags & FLAG_DIGEST != 0 && crc32c_raw(0, table) != record.index_crc {
            return refuse(
                "a ZFile",
                Refusal::IndexCrc,
                "the jump table's CRC32C does not match",
            );
        }
        let data_start = ZFILE_RECORD_BYTES + u64::from(record.dictionary_bytes);
        let min_frame = if record.block_checksums { 4 } else { 0 };
        let jump = JumpTable::build(table, data_start, record.block_size, min_frame)?;
        if jump.end != record.index_offset {
            return refuse(
                "a ZFile",
                Refusal::Layout,
                "frames that do not end where the jump table starts",
            );
        }
        Ok(ZFile {
            record,
            data_start,
            encoded_len: len,
            jump,
            records_checked: checked,
        })
    }

    /// The geometry the reader took.
    pub fn record(&self) -> &ZFileRecord {
        &self.record
    }

    /// The block size.
    pub fn block_size(&self) -> u32 {
        self.record.block_size
    }

    /// The number of blocks.
    pub fn blocks(&self) -> u64 {
        self.record.index_entries
    }

    /// The bytes that its jump table takes.
    pub fn index_bytes(&self) -> usize {
        self.jump.heap_bytes()
    }

    /// The decoded length.
    pub fn original_size(&self) -> u64 {
        self.record.original_size
    }

    /// The encoded length.
    pub fn encoded_len(&self) -> u64 {
        self.encoded_len
    }

    /// The first byte of the first frame.
    pub fn data_start(&self) -> u64 {
        self.data_start
    }

    /// The encoded extent of block `block`'s frame: its offset and length.
    pub fn frame_extent(&self, block: u64) -> Option<(u64, u32)> {
        if block >= self.blocks() {
            return None;
        }
        let start = self.jump.offset(block);
        let end = self.jump.offset(block + 1);
        Some((start, u32::try_from(end - start).ok()?))
    }

    /// The decoded length of block `block`.
    pub fn block_len(&self, block: u64) -> u64 {
        let size = u64::from(self.block_size());
        self.original_size().saturating_sub(block * size).min(size)
    }

    /// The payload of block `block`'s frame, its CRC32C checked where frames carry one.
    fn payload<'a>(&self, block: u64, frame: &'a [u8]) -> Result<&'a [u8]> {
        if !self.record.block_checksums {
            return Ok(frame);
        }
        let Some((payload, crc)) = frame.split_last_chunk::<4>() else {
            return refuse(
                "a ZFile",
                Refusal::FrameLength,
                "a frame without its CRC32C",
            );
        };
        if crc32c_raw(BLOCK_SALT, payload) != u32::from_le_bytes(*crc) {
            return refuse(
                "a ZFile",
                Refusal::BlockCrc,
                format!("block {block}'s CRC32C does not match"),
            );
        }
        Ok(payload)
    }

    /// Decodes block `block` from its frame into `out`, checking the frame's CRC32C; the block
    /// must decode to exactly its length.
    pub fn decode_frame(&self, block: u64, frame: &[u8], out: &mut [u8]) -> Result<usize> {
        let payload = self.payload(block, frame)?;
        let want = self.block_len(block) as usize;
        let Some(target) = out.get_mut(..want) else {
            return bad_input("an output shorter than the block");
        };
        let decoded = if self.record.codec == CODEC_ZSTD {
            zstd_into(payload, target).or_else(|error| {
                refuse("a ZFile", Refusal::Zstd, format!("block {block}: {error}"))
            })?
        } else {
            lz4_flex::block::decompress_into(payload, target).or_else(|error| {
                refuse("a ZFile", Refusal::Lz4, format!("block {block}: {error}"))
            })?
        };
        if decoded != want {
            return refuse(
                "a ZFile",
                Refusal::OriginalSize,
                format!("block {block} decodes to {decoded} bytes, not {want}"),
            );
        }
        Ok(decoded)
    }

    fn read_block<S: ByteSource + ?Sized>(
        &self,
        source: &S,
        block: u64,
        frame: &mut Vec<u8>,
        out: &mut [u8],
    ) -> Result<()> {
        let Some((offset, length)) = self.frame_extent(block) else {
            return refuse("a ZFile", Refusal::Range, format!("no block {block}"));
        };
        frame.resize(length as usize, 0);
        read_at(source, offset, frame)?;
        match self.decode_frame(block, frame, out) {
            Err(error) if error.refusal() == Some(Refusal::BlockCrc) => {
                // A block that fails its checksum: the source lets go of the run it came in and
                // the block is fetched again alone.
                self.frame_again(source, block, offset, frame)?;
                self.decode_frame(block, frame, out).map(drop)
            }
            other => other.map(drop),
        }
    }

    /// Reads the frame of block `block` again into `frame`, whose bytes failed their CRC32C.
    fn frame_again<S: ByteSource + ?Sized>(
        &self,
        source: &S,
        block: u64,
        offset: u64,
        frame: &mut [u8],
    ) -> Result<()> {
        let mut holds = |bytes: &[u8]| self.payload(block, bytes).is_ok();
        read_again_at(source, offset, frame, &mut holds).map(drop)
    }

    /// Whether the CRC32C of each block of `first..=last` holds, whose frames start at `from` in
    /// `frames`.
    pub fn frames_hold(&self, frames: &[u8], from: u64, first: u64, last: u64) -> bool {
        let to = from + frames.len() as u64;
        let run = Run {
            first,
            last,
            from,
            to,
        };
        (first..=last).all(|block| {
            self.frame_of(&run, frames, block)
                .is_ok_and(|(_, _, frame)| self.payload(block, frame).is_ok())
        })
    }

    /// The representation of this file's blocks: its codec, with [`CHECKSUMMED`] where each
    /// frame carries its own CRC32C.
    pub fn representation(&self) -> u8 {
        let checked = if self.record.block_checksums {
            CHECKSUMMED
        } else {
            0
        };
        self.record.codec | checked
    }

    /// Decodes block `block` from its frame into a buffer of the process's pool, which is not
    /// zeroed first: zstd writes into the buffer's spare room.
    pub fn decode_block(&self, block: u64, frame: &[u8]) -> Result<Decoded> {
        let want = self.block_len(block) as usize;
        if self.record.codec != CODEC_ZSTD {
            // LZ4 decodes into initialized bytes.
            let mut out = Decoded::buffer(want);
            self.decode_frame(block, frame, &mut out)?;
            return Ok(Decoded::from(out));
        }
        let payload = self.payload(block, frame)?;
        let mut out = Decoded::empty_buffer(want);
        let decoded = zstd_into(payload, &mut out)
            .or_else(|error| refuse("a ZFile", Refusal::Zstd, format!("block {block}: {error}")))?;
        if decoded != want || out.len() != want {
            return refuse(
                "a ZFile",
                Refusal::OriginalSize,
                format!("block {block} decodes to {decoded} bytes, not {want}"),
            );
        }
        Ok(Decoded::from(out))
    }

    /// Whether `source` holds every frame behind `length` decoded bytes at `offset`: a read of
    /// them would wait on nothing. Reads no byte. A range past the decoded end is held: its read
    /// fails at once.
    pub fn holds<S: ByteSource + ?Sized>(&self, source: &S, offset: u64, length: u64) -> bool {
        self.holds_kept(source, offset, length, None)
    }

    /// [`ZFile::holds`], also counting the blocks `kept` keeps as held.
    pub fn holds_kept<S: ByteSource + ?Sized>(
        &self,
        source: &S,
        offset: u64,
        length: u64,
        kept: Option<&KeptBlocks>,
    ) -> bool {
        let Some(end) = offset
            .checked_add(length)
            .filter(|&end| end <= self.original_size())
        else {
            return true;
        };
        if length == 0 {
            return true;
        }
        let size = u64::from(self.block_size());
        let (first, last) = (offset / size, (end - 1) / size);
        let mut run: Option<(u64, u64)> = None;
        for block in first..=last {
            let Some((at, len)) = self.frame_extent(block) else {
                return true;
            };
            if let Some(kept) = kept {
                let key = kept.key(at, len, self.block_len(block) as u32, self.representation());
                if kept.cache().contains(&key) {
                    if let Some((from, to)) = run.take()
                        && !source.holds(from, to - from)
                    {
                        return false;
                    }
                    continue;
                }
            }
            // Frames that touch are asked as one run.
            run = match run {
                Some((from, to)) if to == at => Some((from, at + u64::from(len))),
                Some((from, to)) => {
                    if !source.holds(from, to - from) {
                        return false;
                    }
                    Some((at, at + u64::from(len)))
                }
                None => Some((at, at + u64::from(len))),
            };
        }
        run.is_none_or(|(from, to)| source.holds(from, to - from))
    }

    /// The frames a read of `length` decoded bytes at `offset` lacks, as ranges of `source`:
    /// each frame whose block `kept` does not keep and whose bytes `source` does not hold,
    /// touching frames joined. Reads no byte. A range past the decoded end lacks nothing: its
    /// read fails at once.
    pub fn lacking_kept<S: ByteSource + ?Sized>(
        &self,
        source: &S,
        offset: u64,
        length: u64,
        kept: Option<&KeptBlocks>,
    ) -> Vec<std::ops::Range<u64>> {
        self.lacking_frames(offset, length, kept, |at, len| source.holds(at, len))
    }

    /// [`ZFile::lacking_kept`] from a thread that may not wait: a frame `source` cannot tell it
    /// holds without waiting ([`ByteSource::holds_now`]) is lacking.
    pub fn lacking_kept_now<S: ByteSource + ?Sized>(
        &self,
        source: &S,
        offset: u64,
        length: u64,
        kept: Option<&KeptBlocks>,
    ) -> Vec<std::ops::Range<u64>> {
        self.lacking_frames(offset, length, kept, |at, len| source.holds_now(at, len))
    }

    /// The frames of `length` decoded bytes at `offset` no kept block holds and `holds` does
    /// not, touching frames joined.
    fn lacking_frames(
        &self,
        offset: u64,
        length: u64,
        kept: Option<&KeptBlocks>,
        holds: impl Fn(u64, u64) -> bool,
    ) -> Vec<std::ops::Range<u64>> {
        let mut lacking: Vec<std::ops::Range<u64>> = Vec::new();
        let Some(end) = offset
            .checked_add(length)
            .filter(|&end| end <= self.original_size())
        else {
            return lacking;
        };
        if length == 0 {
            return lacking;
        }
        let size = u64::from(self.block_size());
        for block in offset / size..=(end - 1) / size {
            let Some((at, len)) = self.frame_extent(block) else {
                break;
            };
            let is_kept = kept.is_some_and(|kept| {
                let key = kept.key(at, len, self.block_len(block) as u32, self.representation());
                kept.cache().contains(&key)
            });
            if is_kept || holds(at, u64::from(len)) {
                continue;
            }
            let to = at + u64::from(len);
            match lacking.last_mut() {
                Some(run) if run.end == at => run.end = to,
                _ => lacking.push(at..to),
            }
        }
        lacking
    }

    /// Reads decoded bytes at `offset` into `buf` only from frames `source` holds, waiting on
    /// nothing; answers whether it did. A frame that fails its CRC32C declines too: the read that
    /// may wait withdraws it. On `false` the bytes of `buf` are unspecified.
    pub fn read_held<S: ByteSource + ?Sized>(
        &self,
        source: &S,
        offset: u64,
        buf: &mut [u8],
        scratch: &mut ReadScratch,
    ) -> Result<bool> {
        self.read_held_kept(source, offset, buf, scratch, None)
    }

    /// [`ZFile::read_held`], copying the blocks `kept` keeps and keeping those it decodes. The
    /// frames of the other blocks that touch are one read of the source.
    pub fn read_held_kept<S: ByteSource + ?Sized>(
        &self,
        source: &S,
        offset: u64,
        buf: &mut [u8],
        scratch: &mut ReadScratch,
        kept: Option<&KeptBlocks>,
    ) -> Result<bool> {
        self.read_runs(offset, buf, kept, |run, buf| {
            let read = room_for(&mut scratch.frame, run.to - run.from);
            if !read_held_at(source, run.from, read)? {
                return Ok(false);
            }
            for block in run.first..=run.last {
                if self.copied_since(offset, buf, block, kept)? {
                    continue;
                }
                let (_, _, frame) = self.frame_of(run, read, block)?;
                let decoded = match self.decode_block(block, frame) {
                    Ok(decoded) => decoded,
                    Err(error) if error.refusal() == Some(Refusal::BlockCrc) => return Ok(false),
                    Err(error) => return Err(error),
                };
                self.answer_block(offset, buf, block, decoded, kept)?;
            }
            Ok(true)
        })
    }

    /// [`ZFile::read_at`] through `kept`: each block it keeps is copied out with no fetch, the
    /// frames of the others that touch are one read of the source, and each block decoded is
    /// kept, in a buffer of the block's length. A block that fails its CRC32C is never kept: the
    /// source lets go of its frame, and it is fetched again alone.
    pub fn read_at_kept<S: ByteSource + ?Sized>(
        &self,
        source: &S,
        offset: u64,
        buf: &mut [u8],
        scratch: &mut ReadScratch,
        kept: &KeptBlocks,
    ) -> Result<()> {
        self.read_runs(offset, buf, Some(kept), |run, buf| {
            let read = room_for(&mut scratch.frame, run.to - run.from);
            read_at(source, run.from, read)?;
            for block in run.first..=run.last {
                if self.copied_since(offset, buf, block, Some(kept))? {
                    continue;
                }
                let (at, length, frame) = self.frame_of(run, read, block)?;
                let decoded = match self.decode_block(block, frame) {
                    Err(error) if error.refusal() == Some(Refusal::BlockCrc) => {
                        let mut frame = vec![0u8; length as usize];
                        self.frame_again(source, block, at, &mut frame)?;
                        self.decode_block(block, &frame)
                    }
                    other => other,
                }?;
                self.answer_block(offset, buf, block, decoded, Some(kept))?;
            }
            Ok(true)
        })
        .map(drop)
    }

    /// Walks the blocks behind `buf`, the decoded bytes at `offset`: copies each that `kept`
    /// keeps, and hands `read` the others as runs of touching frames, each to be copied into
    /// `buf`. Ends at the first run that `read` declines, and answers whether none was.
    fn read_runs(
        &self,
        offset: u64,
        buf: &mut [u8],
        kept: Option<&KeptBlocks>,
        mut read: impl FnMut(&Run, &mut [u8]) -> Result<bool>,
    ) -> Result<bool> {
        self.check_range(offset, buf.len())?;
        if buf.is_empty() {
            return Ok(true);
        }
        let size = u64::from(self.block_size());
        let last = (offset + buf.len() as u64 - 1) / size;
        let mut run: Option<Run> = None;
        for block in offset / size..=last {
            let Some((at, length)) = self.frame_extent(block) else {
                return refuse("a ZFile", Refusal::Range, format!("no block {block}"));
            };
            let kept_block =
                kept.and_then(|kept| kept.cache().get(&self.kept_key(kept, block, at, length)));
            if let Some(kept_block) = kept_block {
                if let Some(run) = run.take()
                    && !read(&run, buf)?
                {
                    return Ok(false);
                }
                self.copy_out(offset, buf, block, &kept_block)?;
                continue;
            }
            let to = at + u64::from(length);
            match &mut run {
                Some(run) if run.to == at && to - run.from <= RUN_BYTES => {
                    run.last = block;
                    run.to = to;
                }
                other => {
                    let next = Run {
                        first: block,
                        last: block,
                        from: at,
                        to,
                    };
                    if let Some(run) = other.replace(next)
                        && !read(&run, buf)?
                    {
                        return Ok(false);
                    }
                }
            }
        }
        match run {
            Some(run) => read(&run, buf),
            None => Ok(true),
        }
    }

    /// Copies block `block` out of `kept` where another reader has decoded it since this read
    /// looked there: many readers wait for one frame together, and those that go on a little
    /// later than the first need no decode of their own. Nobody waits for another's decode: that
    /// takes longer than a decode.
    fn copied_since(
        &self,
        offset: u64,
        buf: &mut [u8],
        block: u64,
        kept: Option<&KeptBlocks>,
    ) -> Result<bool> {
        let (Some(kept), Some((at, length))) = (kept, self.frame_extent(block)) else {
            return Ok(false);
        };
        let key = self.kept_key(kept, block, at, length);
        // Asked first: a look that finds nothing would count this read's miss twice.
        let found = kept.cache().contains(&key);
        let Some(decoded) = found.then(|| kept.cache().get(&key)).flatten() else {
            return Ok(false);
        };
        self.copy_out(offset, buf, block, &decoded)?;
        Ok(true)
    }

    /// Copies `decoded`, block `block`, into `buf`, the decoded bytes at `offset`, and keeps it.
    fn answer_block(
        &self,
        offset: u64,
        buf: &mut [u8],
        block: u64,
        decoded: Decoded,
        kept: Option<&KeptBlocks>,
    ) -> Result<()> {
        self.copy_out(offset, buf, block, &decoded)?;
        if let Some(kept) = kept
            && let Some((at, length)) = self.frame_extent(block)
        {
            let key = self.kept_key(kept, block, at, length);
            kept.cache().insert(&key, &Arc::new(decoded));
        }
        Ok(())
    }

    /// Copies what `buf`, the decoded bytes at `offset`, has of block `block`.
    fn copy_out(&self, offset: u64, buf: &mut [u8], block: u64, decoded: &[u8]) -> Result<()> {
        let start = block * u64::from(self.block_size());
        let end = (start + self.block_len(block)).min(offset + buf.len() as u64);
        let from = start.max(offset);
        let out = (from - offset) as usize..(end.max(from) - offset) as usize;
        let Some(out) = buf.get_mut(out) else {
            return refuse("a ZFile", Refusal::Range, "a read past its buffer");
        };
        copy_block(decoded, (from - start) as usize, out)
    }

    /// The key of block `block`, whose frame is `length` bytes at `at`, among `kept`'s.
    fn kept_key(&self, kept: &KeptBlocks, block: u64, at: u64, length: u32) -> BlockKey {
        let block_len = self.block_len(block) as u32;
        kept.key(at, length, block_len, self.representation())
    }

    /// Fetches the frames of blocks `first..=last` as one run of `source` into a buffer of the
    /// pool, and decodes each into the process's pool; where a block fails its CRC32C the source
    /// lets go of the run and the run is fetched again.
    pub fn read_frames<S: ByteSource + ?Sized>(
        &self,
        source: &S,
        first: u64,
        last: u64,
    ) -> Result<Vec<Decoded>> {
        let (Some((from, _)), Some((at, len))) =
            (self.frame_extent(first), self.frame_extent(last))
        else {
            return refuse("a ZFile", Refusal::Range, format!("no block {last}"));
        };
        let span = at + u64::from(len) - from;
        let mut frames = Encoded::with_len(span as usize);
        read_at(source, from, &mut frames)?;
        match self.decode_run(&frames, from, first, last) {
            Err(error) if error.refusal() == Some(Refusal::BlockCrc) => {
                let mut hold = |bytes: &[u8]| self.frames_hold(bytes, from, first, last);
                read_again_at(source, from, &mut frames, &mut hold)?;
                self.decode_run(&frames, from, first, last)
            }
            other => other,
        }
    }

    /// Decodes blocks `first..=last` from their frames, which start at `from` in `frames`.
    pub fn decode_run(
        &self,
        frames: &[u8],
        from: u64,
        first: u64,
        last: u64,
    ) -> Result<Vec<Decoded>> {
        (first..=last)
            .map(|block| self.decode_in_run(frames, from, block))
            .collect()
    }

    /// Decodes block `block` from its frame in `frames`, which start at `from`.
    pub fn decode_in_run(&self, frames: &[u8], from: u64, block: u64) -> Result<Decoded> {
        let Some((offset, len)) = self.frame_extent(block) else {
            return refuse("a ZFile", Refusal::Range, format!("no block {block}"));
        };
        let at = offset.checked_sub(from).map(|a| a as usize);
        let Some(frame) = at.and_then(|at| frames.get(at..at + len as usize)) else {
            return refuse("a ZFile", Refusal::Range, "a frame outside its run");
        };
        self.decode_block(block, frame)
    }

    fn check_range(&self, offset: u64, len: usize) -> Result<()> {
        if offset
            .checked_add(len as u64)
            .is_none_or(|end| end > self.original_size())
        {
            return refuse("a ZFile", Refusal::Range, "a read past the decoded end");
        }
        Ok(())
    }

    /// Reads decoded bytes at `offset` into `buf`, fetching and decoding only the blocks that
    /// back them.
    pub fn read_at<S: ByteSource + ?Sized>(
        &self,
        source: &S,
        offset: u64,
        buf: &mut [u8],
        scratch: &mut ReadScratch,
    ) -> Result<()> {
        self.check_range(offset, buf.len())?;
        let size = u64::from(self.block_size());
        let mut pos = offset;
        let mut done = 0usize;
        while done < buf.len() {
            let block = pos / size;
            let within = (pos - block * size) as usize;
            let block_len = self.block_len(block) as usize;
            let n = (block_len - within).min(buf.len() - done);
            let ReadScratch {
                frame,
                block: decoded,
            } = scratch;
            if within == 0 && n == block_len {
                let out = buf.get_mut(done..done + n).unwrap_or_default();
                self.read_block(source, block, frame, out)?;
            } else {
                decoded.resize(size as usize, 0);
                self.read_block(source, block, frame, decoded)?;
                if let (Some(out), Some(src)) =
                    (buf.get_mut(done..done + n), decoded.get(within..within + n))
                {
                    out.copy_from_slice(src);
                }
            }
            done += n;
            pos += n as u64;
        }
        Ok(())
    }
}

/// The first `length` bytes of `buf`, grown where it is shorter; their content is unspecified.
fn room_for(buf: &mut Vec<u8>, length: u64) -> &mut [u8] {
    let length = length as usize;
    if buf.len() < length {
        buf.resize(length, 0);
    }
    &mut buf[..length]
}

/// Copies the bytes of a decoded `block` from `within` into `out`; a block shorter than that
/// is refused, so a read never answers bytes it did not copy.
fn copy_block(block: &[u8], within: usize, out: &mut [u8]) -> Result<()> {
    let Some(src) = within
        .checked_add(out.len())
        .and_then(|end| block.get(within..end))
    else {
        return refuse(
            "a ZFile",
            Refusal::OriginalSize,
            format!(
                "a kept block of {} bytes, read to byte {}",
                block.len(),
                within.saturating_add(out.len())
            ),
        );
    };
    out.copy_from_slice(src);
    Ok(())
}

/// A block compressor of a ZFile writer.
pub trait BlockCompressor {
    /// The codec number the records carry.
    fn codec(&self) -> u8;

    /// The level the records carry.
    fn level(&self) -> u8;

    /// Compresses `input` (at most one block) into `output`, replacing its contents.
    fn compress(&mut self, input: &[u8], output: &mut Vec<u8>) -> Result<()>;

    /// Another compressor of the same codec and level, for another thread: it makes the same
    /// bytes of a block.
    fn another(&self) -> Result<Self>
    where
        Self: Sized;
}

/// Compresses `block` into `frame` as a file of `block_size` blocks has it, with its CRC32C.
pub(crate) fn encode_frame<C: BlockCompressor + ?Sized>(
    compressor: &mut C,
    block_size: u32,
    block: &[u8],
    frame: &mut Vec<u8>,
) -> Result<()> {
    compressor.compress(block, frame)?;
    if frame.len() as u64 + 4 > u64::from(max_frame(block_size)) {
        if compressor.codec() != CODEC_LZ4 {
            return bad_input("a block the codec grew past the reader's frame bound");
        }
        // A block the codec grew past the reader's bound is stored as LZ4 literals, which
        // always fit.
        lz4_literals(block, frame);
    }
    let crc = crc32c_raw(BLOCK_SALT, frame);
    frame.extend_from_slice(&crc.to_le_bytes());
    Ok(())
}

/// LZ4 block compression.
#[derive(Clone, Copy, Debug, Default)]
pub struct Lz4Compressor;

impl BlockCompressor for Lz4Compressor {
    fn codec(&self) -> u8 {
        CODEC_LZ4
    }

    fn level(&self) -> u8 {
        1
    }

    fn compress(&mut self, input: &[u8], output: &mut Vec<u8>) -> Result<()> {
        output.resize(lz4_flex::block::get_maximum_output_size(input.len()), 0);
        let n = match lz4_flex::block::compress_into(input, output) {
            Ok(n) => n,
            Err(error) => return bad_input(format!("a block LZ4 cannot compress: {error}")),
        };
        output.truncate(n);
        Ok(())
    }

    fn another(&self) -> Result<Self> {
        Ok(*self)
    }
}

thread_local! {
    /// A zstd decoding context per thread, kept across blocks so a read allocates none.
    static ZSTD_DECODER: RefCell<Option<zstd::bulk::Decompressor<'static>>> =
        const { RefCell::new(None) };
}

/// Decodes one zstd block into `target` (a slice, or a vector's spare room, whose length is
/// then set to the bytes written); a block that decodes past it is refused.
fn zstd_into<C: zstd::stream::raw::WriteBuf + ?Sized>(
    payload: &[u8],
    target: &mut C,
) -> io::Result<usize> {
    ZSTD_DECODER.with(|cell| match cell.try_borrow_mut() {
        Ok(mut slot) => {
            if slot.is_none() {
                *slot = Some(zstd::bulk::Decompressor::new()?);
            }
            match slot.as_mut() {
                Some(decoder) => decoder.decompress_to_buffer(payload, target),
                None => zstd::bulk::Decompressor::new()?.decompress_to_buffer(payload, target),
            }
        }
        Err(_) => zstd::bulk::Decompressor::new()?.decompress_to_buffer(payload, target),
    })
}

/// zstd block compression at a level from 1 to 22, each block a frame of its own.
pub struct ZstdCompressor {
    level: u8,
    context: zstd::bulk::Compressor<'static>,
}

impl ZstdCompressor {
    /// A compressor at `level` (1 to 22).
    pub fn new(level: u8) -> Result<Self> {
        if !(1..=22).contains(&level) {
            return bad_input(format!("zstd level {level}, not 1 to 22"));
        }
        match zstd::bulk::Compressor::new(i32::from(level)) {
            Ok(context) => Ok(ZstdCompressor { level, context }),
            Err(error) => bad_input(format!("a zstd context: {error}")),
        }
    }
}

impl std::fmt::Debug for ZstdCompressor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ZstdCompressor")
            .field("level", &self.level)
            .finish_non_exhaustive()
    }
}

impl BlockCompressor for ZstdCompressor {
    fn codec(&self) -> u8 {
        CODEC_ZSTD
    }

    fn level(&self) -> u8 {
        self.level
    }

    fn compress(&mut self, input: &[u8], output: &mut Vec<u8>) -> Result<()> {
        output.clear();
        output.reserve(zstd::compress_bound(input.len()));
        match self.context.compress_to_buffer(input, output) {
            Ok(_) => Ok(()),
            Err(error) => bad_input(format!("a block zstd cannot compress: {error}")),
        }
    }

    fn another(&self) -> Result<Self> {
        ZstdCompressor::new(self.level)
    }
}

/// What a finished ZFile is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZFileSummary {
    /// The encoded length.
    pub encoded_len: u64,
    /// The decoded length.
    pub original_size: u64,
    /// The number of blocks.
    pub blocks: u64,
    /// The block size.
    pub block_size: u32,
}

/// Writes a ZFile forward into a sink: header, each block compressed alone with its CRC32C,
/// jump table, trailer. The bytes written to it are the decoded stream; [`ZFileEncoder::finish`]
/// ends it. The writer's thread compresses, or the threads of a pool do
/// ([`ZFileEncoder::on_pool`]).
#[derive(Debug)]
pub struct ZFileEncoder<W: Write, C: BlockCompressor = Lz4Compressor> {
    sink: W,
    compressor: C,
    block_size: u32,
    limit: u64,
    pending: Vec<u8>,
    frame: Vec<u8>,
    table: Vec<u8>,
    written: u64,
    original: u64,
    /// The frames on their way through a pool, where one compresses them.
    frames: Option<Box<Frames>>,
    /// A frame of a pool failed: the file has a hole where it would be.
    failed: bool,
}

impl<W: Write> ZFileEncoder<W, Lz4Compressor> {
    /// Starts an LZ4 ZFile of `block_size` blocks (a power of two from 512 to 65,536).
    pub fn new(sink: W, block_size: u32) -> Result<Self> {
        ZFileEncoder::with_compressor(sink, block_size, Lz4Compressor, u64::MAX)
    }
}

impl<W: Write, C: BlockCompressor> ZFileEncoder<W, C> {
    /// Starts a ZFile with `compressor`, bounded to `limit` encoded bytes.
    pub fn with_compressor(sink: W, block_size: u32, compressor: C, limit: u64) -> Result<Self> {
        if !block_size.is_power_of_two() || !(MIN_BLOCK_SIZE..=MAX_BLOCK_SIZE).contains(&block_size)
        {
            return bad_input("a block size that is not a power of two from 512 to 65,536");
        }
        let mut encoder = ZFileEncoder {
            sink,
            compressor,
            block_size,
            limit,
            pending: Vec::with_capacity(block_size as usize),
            frame: Vec::with_capacity(max_frame(block_size) as usize),
            table: Vec::new(),
            written: 0,
            original: 0,
            frames: None,
            failed: false,
        };
        let header = encoder.record(FLAG_HEADER | FLAG_DATA | FLAG_DIGEST, 0, 0, 0, 0);
        encoder.emit(&header)?;
        Ok(encoder)
    }

    fn record(
        &self,
        flags: u64,
        index_offset: u64,
        entries: u64,
        original: u64,
        crc: u32,
    ) -> [u8; 512] {
        ZFileRecord {
            flags,
            index_offset,
            index_entries: entries,
            original_size: original,
            index_crc: crc,
            block_size: self.block_size,
            codec: self.compressor.codec(),
            level: self.compressor.level(),
            use_dictionary: 0,
            dictionary_bytes: 0,
            block_checksums: true,
        }
        .encode()
    }

    fn emit(&mut self, bytes: &[u8]) -> Result<()> {
        let written = self.written.saturating_add(bytes.len() as u64);
        if written > self.limit {
            return SinkFullSnafu { limit: self.limit }.fail();
        }
        self.sink.write_all(bytes).context(SinkSnafu)?;
        self.written = written;
        Ok(())
    }

    fn flush_block(&mut self) -> Result<()> {
        if self.pending.is_empty() {
            return Ok(());
        }
        let blocks = match &self.frames {
            Some(frames) => frames.sent(),
            None => self.table.len() as u64 / 4,
        };
        if blocks >= MAX_BLOCKS {
            return bad_input("a stream of more than 2^24 blocks");
        }
        if self.failed || self.frames.is_some() {
            return self.pooled(|encoder, frames| {
                if frames.is_full() {
                    encoder.take_frame(frames)?;
                }
                frames.send(&mut encoder.pending)
            });
        }
        let mut frame = std::mem::take(&mut self.frame);
        let outcome = encode_frame(
            &mut self.compressor,
            self.block_size,
            &self.pending,
            &mut frame,
        )
        .and_then(|()| self.put_frame(&frame, self.pending.len()));
        self.frame = frame;
        outcome?;
        self.pending.clear();
        Ok(())
    }

    /// Puts the next frame, of `decoded` bytes, into the file.
    fn put_frame(&mut self, frame: &[u8], decoded: usize) -> Result<()> {
        self.emit(frame)?;
        let length = frame.len() as u32;
        self.table.extend_from_slice(&length.to_le_bytes());
        self.original += decoded as u64;
        Ok(())
    }

    /// Runs `step` on the frames of the pool. After an error the file is given up: a later frame
    /// would lie where the missing one belongs.
    fn pooled(&mut self, step: impl FnOnce(&mut Self, &mut Frames) -> Result<()>) -> Result<()> {
        let Some(mut frames) = self.frames.take() else {
            return bad_input("more bytes for a file of which a frame failed");
        };
        self.failed = true;
        step(self, &mut frames)?;
        self.failed = false;
        self.frames = Some(frames);
        Ok(())
    }

    /// Takes the pool's next frame into the file.
    fn take_frame(&mut self, frames: &mut Frames) -> Result<()> {
        let slot = frames.take()?;
        self.put_frame(&slot.frame, slot.block.len())?;
        frames.put_back(slot);
        Ok(())
    }

    /// Appends decoded bytes.
    pub fn push(&mut self, mut bytes: &[u8]) -> Result<()> {
        while !bytes.is_empty() {
            let room = self.block_size as usize - self.pending.len();
            let (head, tail) = bytes.split_at(room.min(bytes.len()));
            self.pending.extend_from_slice(head);
            bytes = tail;
            if self.pending.len() == self.block_size as usize {
                self.flush_block()?;
            }
        }
        Ok(())
    }

    /// Writes the last block, the jump table and the trailer; answers the sink and what the
    /// file is.
    pub fn finish(mut self) -> Result<(W, ZFileSummary)> {
        self.flush_block()?;
        if self.failed || self.frames.is_some() {
            self.pooled(|encoder, frames| {
                while !frames.is_empty() {
                    encoder.take_frame(frames)?;
                }
                Ok(())
            })?;
        }
        if self.table.is_empty() {
            return bad_input("an empty stream: a ZFile holds at least one block");
        }
        let index_offset = self.written;
        let entries = self.table.len() as u64 / 4;
        let crc = crc32c_raw(0, &self.table);
        let table = std::mem::take(&mut self.table);
        self.emit(&table)?;
        let trailer = self.record(
            FLAG_DATA | FLAG_SEALED | FLAG_DIGEST,
            index_offset,
            entries,
            self.original,
            crc,
        );
        self.emit(&trailer)?;
        self.sink.flush().context(SinkSnafu)?;
        let summary = ZFileSummary {
            encoded_len: self.written,
            original_size: self.original,
            blocks: entries,
            block_size: self.block_size,
        };
        Ok((self.sink, summary))
    }
}

impl<W: Write, C: BlockCompressor + Send + 'static> ZFileEncoder<W, C> {
    /// Has the threads of `pool` compress the frames, as many at once as it has threads. The file
    /// is the same bytes. Of an encoder that was given nothing yet.
    pub fn on_pool(mut self, pool: &Arc<FramePool>) -> Result<Self> {
        if !self.table.is_empty() || !self.pending.is_empty() {
            return bad_input("its compression threads after its first bytes");
        }
        self.frames = Some(Box::new(Frames::new(
            pool,
            self.block_size,
            &self.compressor,
        )?));
        Ok(self)
    }
}

impl<W: Write, C: BlockCompressor> Write for ZFileEncoder<W, C> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.push(buf).map_err(io::Error::other)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        // Blocks are whole only at their size or at the end; nothing partial is flushed.
        Ok(())
    }
}

/// An LZ4 block of one literal-only sequence: valid LZ4 that compresses nothing.
pub fn lz4_literals(data: &[u8], out: &mut Vec<u8>) {
    out.clear();
    let n = data.len();
    out.push((n.min(15) as u8) << 4);
    if n >= 15 {
        let mut rest = n - 15;
        while rest >= 255 {
            out.push(255);
            rest -= 255;
        }
        out.push(rest as u8);
    }
    out.extend_from_slice(data);
}

#[cfg(test)]
#[path = "zfile.test.rs"]
mod tests;
