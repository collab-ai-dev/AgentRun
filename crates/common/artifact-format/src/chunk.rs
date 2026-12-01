//! The publication chunk and the sparse chunk record.

use crate::error::{CrcSnafu, RecordKindSnafu, Result};

/// The publication chunk: every range cache key, coalescing limit and fetch is counted in it.
pub const PUBLICATION_CHUNK_BYTES: usize = 16_384;
/// The bytes of one sparse chunk record.
pub const CHUNK_RECORD_BYTES: usize = 8;

const CHNK: [u8; 4] = *b"CHNK";
const FMTC: [u8; 4] = *b"FMTC";

/// What a sparse cache's `records` file says of one chunk: 8 bytes, the chunk's CRC32C
/// (standard, little-endian) and a kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChunkRecord {
    /// An all-zero record: the chunk is a hole.
    Absent,
    /// `CHNK`: present, checked against its CRC32C.
    Checked { crc: u32 },
    /// `FMTC`: present in a format that checks every byte itself (a ZFile with block
    /// checksums); the record carries no checksum.
    FormatChecked,
}

impl ChunkRecord {
    /// The record of a present chunk checked by its CRC32C.
    pub fn of_chunk(chunk: &[u8]) -> Self {
        ChunkRecord::Checked {
            crc: crc32c::crc32c(chunk),
        }
    }

    /// The record's 8 bytes.
    pub fn encode(&self) -> [u8; CHUNK_RECORD_BYTES] {
        let mut out = [0u8; CHUNK_RECORD_BYTES];
        match self {
            ChunkRecord::Absent => {}
            ChunkRecord::Checked { crc } => {
                out[..4].copy_from_slice(&crc.to_le_bytes());
                out[4..].copy_from_slice(&CHNK);
            }
            ChunkRecord::FormatChecked => out[4..].copy_from_slice(&FMTC),
        }
        out
    }

    /// Decodes a record; a kind other than `CHNK` or `FMTC` is refused.
    pub fn decode(record: &[u8; CHUNK_RECORD_BYTES]) -> Result<Self> {
        if *record == [0u8; CHUNK_RECORD_BYTES] {
            return Ok(ChunkRecord::Absent);
        }
        let kind = [record[4], record[5], record[6], record[7]];
        match kind {
            CHNK => Ok(ChunkRecord::Checked {
                crc: u32::from_le_bytes([record[0], record[1], record[2], record[3]]),
            }),
            FMTC => Ok(ChunkRecord::FormatChecked),
            _ => RecordKindSnafu { kind }.fail(),
        }
    }

    /// Whether the chunk is present.
    pub fn is_present(&self) -> bool {
        !matches!(self, ChunkRecord::Absent)
    }

    /// Checks a present chunk's bytes against a `CHNK` record. An `FMTC` chunk's decoder checks
    /// it; an absent chunk has no bytes to check.
    pub fn check(&self, chunk: &[u8]) -> Result<()> {
        if let ChunkRecord::Checked { crc } = self
            && crc32c::crc32c(chunk) != *crc
        {
            return CrcSnafu { what: "a chunk" }.fail();
        }
        Ok(())
    }
}
