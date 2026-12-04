//! A reader of sealed deltas over byte slices: each block resolves through the newest file that
//! owns it, else through the parent.

use snafu::ensure;

use super::{
    BLOCK, Block, DeltaHeader, HEADER, MAX_LAYERS, Ownership, OwnershipMap, ParentKind, PartKind,
};
use crate::codec::{check_len, check_size, to_usize};
use crate::error::{Format, FormatError, Result, ValueSnafu};

const BLOCK_LEN: usize = BLOCK as usize;

/// Where a block of a sealed delta reads from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Resolved {
    /// The parent's block.
    Parent,
    /// Zero, whatever the parent holds.
    Zero,
    /// The file's payload at this file offset; a hole there reads as zero.
    Payload { offset: u64 },
    /// The remote part a descriptor names: its device serves the block.
    Part,
}

/// Anything a delta reads its inherited blocks from: a raw base, a device, a chain.
pub trait BlockSource {
    /// The logical size in bytes.
    fn size(&self) -> u64;

    /// Fills `out` with block `block`.
    fn read_block(&self, block: u64, out: &mut Block) -> Result<()>;
}

/// A raw file of `size` bytes held in memory. Bytes past the slice's end read as zero, as a
/// sparse file's tail does.
#[derive(Clone, Copy)]
pub struct RawFile<'a> {
    bytes: &'a [u8],
    size: u64,
}

impl<'a> RawFile<'a> {
    /// A raw file of `size` bytes whose first bytes are `bytes`.
    pub fn new(bytes: &'a [u8], size: u64) -> Result<Self> {
        check_size(Format::Chain, size)?;
        ensure!(
            bytes.len() as u64 <= size,
            ValueSnafu {
                format: Format::Chain,
                field: "size",
                value: bytes.len() as u64,
                reason: "the raw file holds more bytes than its size",
            }
        );
        Ok(RawFile { bytes, size })
    }
}

impl std::fmt::Debug for RawFile<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RawFile")
            .field("size", &self.size)
            .field("held", &self.bytes.len())
            .finish()
    }
}

impl BlockSource for RawFile<'_> {
    fn size(&self) -> u64 {
        self.size
    }

    fn read_block(&self, block: u64, out: &mut Block) -> Result<()> {
        check_block(block, self.size)?;
        out.fill(0);
        let start = to_usize(Format::Chain, "block", block * BLOCK)?;
        if let Some(rest) = self.bytes.get(start..) {
            let n = rest.len().min(BLOCK_LEN);
            out[..n].copy_from_slice(&rest[..n]);
        }
        Ok(())
    }
}

/// A sealed delta decoded over the bytes of the whole file.
#[derive(Clone)]
pub struct SealedDelta<'a> {
    header: DeltaHeader,
    map: OwnershipMap,
    file: &'a [u8],
}

impl std::fmt::Debug for SealedDelta<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SealedDelta")
            .field("header", &self.header)
            .field("map", &self.map)
            .finish_non_exhaustive()
    }
}

impl<'a> SealedDelta<'a> {
    /// Opens a sealed delta: validates its header, its exact length, every map page's CRC and
    /// every map byte. A hole of the file reads as zero bytes in `file`.
    pub fn decode(file: &'a [u8]) -> Result<Self> {
        check_len(Format::Delta, "header", file.len(), HEADER as usize)?;
        let header = DeltaHeader::decode(&file[..HEADER as usize])?;
        ensure!(
            header.sealed,
            ValueSnafu {
                format: Format::Delta,
                field: "sealed",
                value: 0u64,
                reason: "the file is a writer, not a sealed delta",
            }
        );
        header.check_file_length(file.len() as u64)?;
        let layout = header.layout();
        // The length check bounds every offset below by the slice's length.
        let map_at = layout.map_offset() as usize;
        let crc_at = layout.crc_offset() as usize;
        let payload_at = layout.payload_offset as usize;
        let map = OwnershipMap::decode_sealed(
            header.size,
            &file[map_at..crc_at],
            &file[crc_at..payload_at],
        )?;
        Ok(SealedDelta { header, map, file })
    }

    /// The file's header.
    pub fn header(&self) -> &DeltaHeader {
        &self.header
    }

    /// The file's complete ownership map.
    pub fn map(&self) -> &OwnershipMap {
        &self.map
    }

    /// The logical size in bytes.
    pub fn size(&self) -> u64 {
        self.header.size
    }

    /// Where block `block` reads from.
    pub fn resolve(&self, block: u64) -> Result<Resolved> {
        let ownership = self.map.get(block).ok_or_else(|| past_end(block))?;
        Ok(match ownership {
            Ownership::Inherit => Resolved::Parent,
            Ownership::Zero => Resolved::Zero,
            Ownership::Data => match self.header.part_kind {
                PartKind::Payload => Resolved::Payload {
                    offset: self.header.layout().block_offset(block),
                },
                PartKind::RemoteDescriptor => Resolved::Part,
            },
        })
    }

    /// Fills `out` with block `block`, read through `parent` where the file inherits it.
    pub fn read_block<P: BlockSource + ?Sized>(
        &self,
        block: u64,
        parent: &P,
        out: &mut Block,
    ) -> Result<()> {
        match self.resolve(block)? {
            Resolved::Parent => parent.read_block(block, out),
            resolved => self.read_owned(resolved, out),
        }
    }

    /// Fills `out` with a block the file owns.
    fn read_owned(&self, resolved: Resolved, out: &mut Block) -> Result<()> {
        match resolved {
            Resolved::Zero => {
                out.fill(0);
                Ok(())
            }
            Resolved::Payload { offset } => {
                // `decode` checked the file's exact length, so the payload block is in the slice.
                let at = offset as usize;
                out.copy_from_slice(&self.file[at..at + BLOCK_LEN]);
                Ok(())
            }
            Resolved::Part => ValueSnafu {
                format: Format::Delta,
                field: "part_kind",
                value: 1u64,
                reason: "a remote part's descriptor holds no payload: the part's device serves the block",
            }
            .fail(),
            Resolved::Parent => ValueSnafu {
                format: Format::Delta,
                field: "block",
                value: 0u64,
                reason: "the file does not own the block",
            }
            .fail(),
        }
    }
}

/// Sealed deltas over a base, newest first: the view a restore or a writer reads through.
#[derive(Debug)]
pub struct Chain<'a, B: ?Sized> {
    layers: Vec<SealedDelta<'a>>,
    base: &'a B,
}

impl<'a, B: BlockSource + ?Sized> Chain<'a, B> {
    /// Stacks `layers` (newest first) over `base`. Refuses a chain deeper than `MAX_LAYERS`
    /// sealed files (a full chain once its writer is sealed), a parent whose size differs from
    /// its child's, and a parent kind that does not match what lies below.
    pub fn new(layers: Vec<SealedDelta<'a>>, base: &'a B) -> Result<Self> {
        check_sealed_depth(layers.len())?;
        for (i, layer) in layers.iter().enumerate() {
            let header = layer.header();
            let (parent_size, parent_is_delta) = match layers.get(i + 1) {
                Some(parent) => (parent.size(), true),
                None => (base.size(), false),
            };
            header.check_parent_size(parent_size)?;
            ensure!(
                (header.parent_kind == ParentKind::SealedDelta) == parent_is_delta,
                ValueSnafu {
                    format: Format::Chain,
                    field: "parent_kind",
                    value: i as u64,
                    reason: "the layer's parent kind does not match what lies below it",
                }
            );
        }
        Ok(Chain { layers, base })
    }

    /// The sealed deltas, newest first.
    pub fn layers(&self) -> &[SealedDelta<'a>] {
        &self.layers
    }

    /// The base under the oldest delta.
    pub fn base(&self) -> &B {
        self.base
    }

    /// The newest file that owns block `block`: its index among the layers and where it reads
    /// from; `None` where every layer inherits it from the base.
    pub fn owner(&self, block: u64) -> Result<Option<(usize, Resolved)>> {
        check_block(block, self.size())?;
        for (i, layer) in self.layers.iter().enumerate() {
            match layer.resolve(block)? {
                Resolved::Parent => continue,
                resolved => return Ok(Some((i, resolved))),
            }
        }
        Ok(None)
    }
}

impl<B: BlockSource + ?Sized> BlockSource for Chain<'_, B> {
    fn size(&self) -> u64 {
        self.layers
            .first()
            .map_or_else(|| self.base.size(), SealedDelta::size)
    }

    fn read_block(&self, block: u64, out: &mut Block) -> Result<()> {
        match self.owner(block)? {
            Some((i, resolved)) => self.layers[i].read_owned(resolved, out),
            None => self.base.read_block(block, out),
        }
    }
}

/// Refuses a chain headed by a sealed file that holds more than `MAX_LAYERS` sealed files: a
/// writer that stood on `MAX_LAYERS - 1` sealed deltas is the 32nd once it is sealed.
pub fn check_sealed_depth(sealed: usize) -> Result<()> {
    ensure!(
        sealed <= MAX_LAYERS,
        ValueSnafu {
            format: Format::Chain,
            field: "depth",
            value: sealed as u64,
            reason: "the chain holds more than 32 sealed files above its base",
        }
    );
    Ok(())
}

/// Refuses a chain of more than `MAX_LAYERS - 1` sealed files above its base.
pub fn check_chain_depth(sealed: usize) -> Result<()> {
    ensure!(
        sealed < MAX_LAYERS,
        ValueSnafu {
            format: Format::Chain,
            field: "depth",
            value: sealed as u64,
            reason: "the chain holds more than 31 sealed files above its base",
        }
    );
    Ok(())
}

/// Refuses a block past the end of a source of `size` bytes.
fn check_block(block: u64, size: u64) -> Result<()> {
    if block < size.div_ceil(BLOCK) {
        Ok(())
    } else {
        Err(past_end(block))
    }
}

fn past_end(block: u64) -> FormatError {
    ValueSnafu {
        format: Format::Chain,
        field: "block",
        value: block,
        reason: "the block is past the end",
    }
    .build()
}

#[cfg(test)]
#[path = "reader.test.rs"]
mod tests;
