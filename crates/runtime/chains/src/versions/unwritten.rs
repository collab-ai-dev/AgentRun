//! What a sealed file has on the disk and never wrote. A writer allocates a whole chunk at its
//! first write into it, so a version of small scattered writes takes several times what it
//! holds. A sealed file gets no write any more: the blocks of its chunks that its map does not
//! own go back to the filesystem, and every chain that links the file gains by it.
//!
//! The map decides and never what a block reads as: an owned zero and a block that nobody owns
//! are two things.

use std::fs::{File, FileTimes, OpenOptions};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use agentrun_cow::delta::{BLOCK, MAP_PAGE, Ownership, OwnershipMap};
use snafu::ResultExt;

use crate::chain::header_of;
use crate::error::{IoSnafu, Result};
use crate::index::sealed_map;

/// How a look at one file ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GivenBack {
    /// Nothing is left to give back: `bytes` went now.
    Done {
        /// What the file takes less than before.
        bytes: u64,
    },
    /// The holes that the caller allowed are made: go on from the block `from`.
    GoOn {
        /// The first block that was not looked at.
        from: u64,
        /// What the file takes less than before.
        bytes: u64,
    },
}

/// Gives back what the sealed file at `path`, whose inode is `inode`, has and never wrote, from
/// the block `from` on, with at most `holes` holes. A file that takes less than a quarter more
/// than its map says is left as it is, and so is one that a fold wrote, which has no gaps. The
/// time of its last change stays: with another one the file would count as changed and be
/// encoded once more.
///
/// Call it with no lock held. A fold may take the name meanwhile: another inode is left alone.
pub fn give_back_unwritten(path: &Path, inode: u64, from: u64, holes: usize) -> Result<GivenBack> {
    let nothing = GivenBack::Done { bytes: 0 };
    let header = header_of(path)?;
    let chunk = 1u64 << header.allocate_ahead;
    if !cfg!(target_os = "linux") || !header.sealed || header.level > 0 || chunk == 1 {
        return Ok(nothing);
    }
    let map = sealed_map(path)?;
    let io = |op: &'static str| IoSnafu { op, path };
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .context(io("open a sealed file for its holes"))?;
    let before = file.metadata().context(io("stat a sealed file"))?;
    // The map was read by the name. The same inode before and after it is the same file: a name
    // that a fold took never reads the old one again.
    if before.ino() != inode || file_inode(path) != Some(inode) {
        return Ok(nothing);
    }
    if from == 0 && takes_little_more(&map, before.blocks() * 512) {
        return Ok(nothing);
    }
    let modified = before.modified().context(io("read the time of a file"))?;
    let mut punched = Ok(());
    let mut made = 0;
    let mut next = from;
    for hole in Unwritten::new(&map, chunk, from) {
        if made == holes {
            break;
        }
        punched = punch(
            &file,
            header.payload_offset() + hole.start * BLOCK,
            hole.blocks * BLOCK,
        )
        .context(io("give back what a sealed file never wrote"));
        if punched.is_err() {
            break;
        }
        made += 1;
        next = hole.start + hole.blocks;
    }
    // Also after a failure: some holes may have moved it.
    file.set_times(FileTimes::new().set_modified(modified))
        .context(io("put the time of a file back"))?;
    punched?;
    let after = file.metadata().context(io("stat a sealed file"))?;
    let bytes = before.blocks().saturating_sub(after.blocks()) * 512;
    Ok(if made == holes {
        GivenBack::GoOn { from: next, bytes }
    } else {
        GivenBack::Done { bytes }
    })
}

fn file_inode(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|meta| meta.ino())
}

/// Whether a file of `allocated` bytes takes less than a quarter more than what `map` owns as
/// data, with the pages of the map that it has and its header.
fn takes_little_more(map: &OwnershipMap, allocated: u64) -> bool {
    let layout = map.layout();
    let pages = (0..layout.map_pages())
        .filter(|page| !map.page_is_inherit(*page))
        .count() as u64;
    let data = (map.owned())
        .filter(|(_, ownership)| *ownership == Ownership::Data)
        .count() as u64;
    let holds = (data + pages + 1) * BLOCK + layout.crc_len;
    allocated < holds + holds / 4
}

/// A run of blocks that nobody owns, in chunks that have a data block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hole {
    start: u64,
    blocks: u64,
}

/// The holes of a file in the order of its blocks.
struct Unwritten<'a> {
    map: &'a OwnershipMap,
    chunk: u64,
    /// The first block that was not looked at.
    next: u64,
}

impl<'a> Unwritten<'a> {
    fn new(map: &'a OwnershipMap, chunk: u64, from: u64) -> Self {
        Unwritten {
            map,
            chunk,
            next: from,
        }
    }

    fn is_unowned(&self, block: u64) -> bool {
        self.map.get(block) == Some(Ownership::Inherit)
    }

    /// Whether the chunk of `block` has a data block: only such a chunk was allocated.
    fn is_allocated(&self, block: u64) -> bool {
        let start = block - block % self.chunk;
        (start..start + self.chunk).any(|block| self.map.get(block) == Some(Ownership::Data))
    }
}

impl Iterator for Unwritten<'_> {
    type Item = Hole;

    fn next(&mut self) -> Option<Hole> {
        while self.next < self.map.blocks() {
            let block = self.next;
            if block.is_multiple_of(MAP_PAGE) && self.map.page_is_inherit(block / MAP_PAGE) {
                self.next += MAP_PAGE;
                continue;
            }
            if !self.is_allocated(block) {
                self.next = block - block % self.chunk + self.chunk;
                continue;
            }
            if !self.is_unowned(block) {
                self.next += 1;
                continue;
            }
            let end_of_chunk = block - block % self.chunk + self.chunk;
            let end = (block..end_of_chunk)
                .find(|block| !self.is_unowned(*block))
                .unwrap_or(end_of_chunk);
            self.next = end;
            return Some(Hole {
                start: block,
                blocks: end - block,
            });
        }
        None
    }
}

#[cfg(target_os = "linux")]
fn punch(file: &File, offset: u64, len: u64) -> std::io::Result<()> {
    use rustix::fs::{FallocateFlags, fallocate};
    let mode = FallocateFlags::PUNCH_HOLE | FallocateFlags::KEEP_SIZE;
    fallocate(file, mode, offset, len).map_err(Into::into)
}

/// Only Linux gives blocks of a file back: the caller has returned before this.
#[cfg(not(target_os = "linux"))]
fn punch(_file: &File, _offset: u64, _len: u64) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
#[path = "unwritten.test.rs"]
mod tests;
