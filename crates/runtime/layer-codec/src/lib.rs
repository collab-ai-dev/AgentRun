//! Encoders and decoders of layer bytes: LSMT layer files, ZFile, memory generations.
//!
//! Disk layers keep upstream OverlayBD's Native v1 representation: an LSMT layer file
//! ([`LsmtLayer`], written by [`LayerEncoder`]), optionally stored as a ZFile ([`ZFile`],
//! written by [`ZFileEncoder`]). A chain of layers is read through [`ChainReader`], which
//! merges their indexes in memory and fetches only the bytes a read needs. Every read goes
//! through a [`ByteSource`] its caller implements; this crate owns no transport, cache or
//! choice of source.

#![forbid(unsafe_code)]

mod buffers;
mod chain;
mod crc;
mod decoded;
mod error;
mod frames;
mod lsmt;
mod source;
mod tar;
mod zfile;

#[cfg(test)]
#[path = "fuzz.test.rs"]
mod fuzz;

pub use buffers::{BufferPool, DECODE_POOL_BYTES, Decoded, Encoded};
pub use chain::{ChainReader, OpenLayer, open_bytes};
pub use crc::{BLOCK_SALT, crc32c_raw};
pub use decoded::{BlockKey, CHECKSUMMED, DecodedBlocks, KeptBlocks, PassBlocks};
pub use error::{LayerError, Refusal, Result};
pub use frames::FramePool;
pub use lsmt::{
    FLAG_DATA, FLAG_HEADER, FLAG_SEALED, LSMT_RECORD_SIZE, LSMT_SLOT, LayerEncoder, LayerSummary,
    LsmtLayer, LsmtRecord, MAPPING_BYTES, MAX_MAPPING_SECTORS, SECTOR, SegmentMapping,
};
pub use source::{ByteSource, HeldDisk, SliceError, Window, WindowError};
pub use tar::{PAX_SIZE_FROM, TAR_BLOCK, tar_headers, tar_trailer};
pub use zfile::{
    BlockCompressor, CODEC_LZ4, CODEC_ZSTD, FLAG_DIGEST, FLAG_HEADER_AUTHORITATIVE,
    FLAG_INDEX_COMPRESSED, Lz4Compressor, MAX_BLOCK_SIZE, MAX_BLOCKS, MIN_BLOCK_SIZE, ReadScratch,
    ZFILE_RECORD_BYTES, ZFILE_RECORD_SIZE, ZFile, ZFileEncoder, ZFileRecord, ZFileSummary,
    ZstdCompressor, lz4_literals, max_frame,
};
