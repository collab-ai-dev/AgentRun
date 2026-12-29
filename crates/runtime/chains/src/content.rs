//! What a chain of sealed deltas holds, read through one byte for each block of its disk. The
//! maps of the chain's files are folded into those bytes one after the other, so a deep chain of
//! a large disk costs the memory of one map and not of all.

use std::fs::File;
use std::ops::Range;
use std::path::{Path, PathBuf};

use agentrun_cow::chain_index::OWNER_ZERO;
use agentrun_cow::delta::{BLOCK, PartKind};
use snafu::{ResultExt, ensure};

use crate::chain::{DiskChain, data_blocks, read_exact};
use crate::error::{IoSnafu, RefusedSnafu, Result};
use crate::index::{Owners, index_fits, read_index, sealed_map};

/// Who has a block of a chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// The base: no file of the chain owns the block.
    Base,
    /// The file at this position, newest first, holds its data.
    Data(usize),
    /// A file whose map says that the block reads as zero.
    Zero,
}

#[derive(Debug)]
struct Payload {
    path: PathBuf,
    file: File,
    offset: u64,
}

/// The content of the disk that a chain of sealed deltas makes over its base.
#[derive(Debug)]
pub struct ChainContent {
    files: Vec<Payload>,
    base: File,
    base_path: PathBuf,
    owners: Owners,
    size: u64,
}

impl ChainContent {
    /// The content of `chain` over the raw file at `base`. The chain's index is read where one
    /// beside its head names it.
    pub fn open(chain: &DiskChain, base: &Path) -> Result<Self> {
        ensure!(
            chain.writer().is_none(),
            RefusedSnafu {
                reason: "the content of a chain is read when nothing writes to it any more",
            }
        );
        let mut files = Vec::with_capacity(chain.sealed().len());
        for delta in chain.sealed() {
            ensure!(
                delta.header.part_kind == PartKind::Payload,
                RefusedSnafu {
                    reason: "a remote part's descriptor holds no payload: its device serves it",
                }
            );
            let path = chain.dir().join(&delta.name);
            let file = File::open(&path).context(IoSnafu {
                op: "open a sealed delta",
                path: &path,
            })?;
            files.push(Payload {
                path,
                file,
                offset: delta.header.payload_offset(),
            });
        }
        let indexed = chain
            .head()
            .filter(|_| index_fits(chain))
            .and_then(|head| read_index(chain.dir(), &head.name).ok());
        let owners = match indexed {
            Some((_, owners)) => owners,
            None => Owners::of_chain(chain)?,
        };
        ensure!(
            owners.bytes().len() as u64 == chain.size().div_ceil(BLOCK),
            RefusedSnafu {
                reason: "the owners of a chain are not those of a disk of its size",
            }
        );
        Ok(ChainContent {
            files,
            base: File::open(base).context(IoSnafu {
                op: "open the base",
                path: base,
            })?,
            base_path: base.to_path_buf(),
            owners,
            size: chain.size(),
        })
    }

    /// The disk's size.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The disk's blocks.
    pub fn blocks(&self) -> u64 {
        self.owners.bytes().len() as u64
    }

    /// Who has `block`; `None` past the disk's end.
    pub fn owner(&self, block: u64) -> Option<Owner> {
        let byte = *self.owners.bytes().get(usize::try_from(block).ok()?)?;
        Some(match byte {
            0 => Owner::Base,
            OWNER_ZERO => Owner::Zero,
            position => Owner::Data(usize::from(position) - 1),
        })
    }

    /// Every block that may hold anything but zeros: those whose newest owner has data, and the
    /// data of `base` that no file covers. Runs in ascending order that do not touch.
    pub fn held_blocks(&self, base: &Path) -> Result<Vec<Range<u64>>> {
        let based = data_blocks(base, self.size)?;
        let mut based = based.iter().peekable();
        let mut held: Vec<Range<u64>> = Vec::new();
        for block in 0..self.blocks() {
            while based.peek().is_some_and(|run| run.end <= block) {
                based.next();
            }
            let has = match self.owner(block) {
                Some(Owner::Data(_)) => true,
                Some(Owner::Base) => based.peek().is_some_and(|run| run.start <= block),
                _ => false,
            };
            if !has {
                continue;
            }
            match held.last_mut() {
                Some(last) if last.end == block => last.end += 1,
                _ => held.push(block..block + 1),
            }
        }
        Ok(held)
    }

    /// Fills `buf` with whole blocks from `offset` on: one read for each run that one file has.
    pub fn read(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        let end = offset.saturating_add(buf.len() as u64);
        ensure!(
            offset.is_multiple_of(BLOCK)
                && end.is_multiple_of(BLOCK)
                && end <= self.blocks() * BLOCK,
            RefusedSnafu {
                reason: "a read of a chain is of whole blocks of its disk",
            }
        );
        let (mut at, end) = (offset / BLOCK, end / BLOCK);
        let mut rest = buf;
        while at < end {
            let owner = self.owner(at);
            let blocks = (at + 1..end)
                .take_while(|block| self.owner(*block) == owner)
                .count() as u64
                + 1;
            let (run, after) = rest.split_at_mut((blocks * BLOCK) as usize);
            match owner {
                Some(Owner::Data(position)) if position < self.files.len() => {
                    let from = &self.files[position];
                    read_exact(&from.file, run, from.offset + at * BLOCK).context(IoSnafu {
                        op: "read a sealed delta",
                        path: &from.path,
                    })?;
                }
                Some(Owner::Base) => {
                    read_exact(&self.base, run, at * BLOCK).context(IoSnafu {
                        op: "read the base",
                        path: &self.base_path,
                    })?;
                }
                Some(Owner::Zero) => run.fill(0),
                _ => {
                    return RefusedSnafu {
                        reason: "an owner past the chain's files",
                    }
                    .fail();
                }
            }
            rest = after;
            at += blocks;
        }
        Ok(())
    }
}

/// The blocks that the map of the sealed delta at `path` owns, as data or as zeros: runs in
/// ascending order that do not touch.
pub fn owned_blocks(path: &Path) -> Result<Vec<Range<u64>>> {
    let map = sealed_map(path)?;
    let mut runs: Vec<Range<u64>> = Vec::new();
    for (block, _) in map.owned() {
        match runs.last_mut() {
            Some(last) if last.end == block => last.end += 1,
            _ => runs.push(block..block + 1),
        }
    }
    Ok(runs)
}

#[cfg(test)]
#[path = "content.test.rs"]
mod tests;
