//! Decoded blocks a reader may keep: the key of a block and the interface of a cache of them.
//! A device's owner chooses its cache (a generation's own frames, a process-wide cache) and readers
//! read through it. A pass that reads a whole chain once has one of its own, [`PassBlocks`].

use std::collections::VecDeque;
use std::fmt;
use std::sync::Arc;

use agentrun_artifact_format::ObjectName;

use crate::buffers::Decoded;

/// The representation bit of a block whose frame carries its own CRC32C.
pub const CHECKSUMMED: u8 = 0x80;

/// A decoded block's key: the object, where its frame lies in the object, the frame's encoded
/// length and the block's decoded length, and its representation (the codec, with
/// [`CHECKSUMMED`] where the frame checks itself). Two readers of one object's one frame share
/// a key whatever chain, layer or device reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct BlockKey {
    pub object: ObjectName,
    /// The frame's first byte in the object.
    pub offset: u64,
    pub encoded: u32,
    pub decoded: u32,
    pub representation: u8,
}

/// Decoded blocks kept for readers. A lookup or an insert holds whatever lock the cache takes
/// for that alone, never across a fetch or a decode.
pub trait DecodedBlocks: Send + Sync {
    /// The block `key` names, if kept.
    fn get(&self, key: &BlockKey) -> Option<Arc<Decoded>>;

    /// Keeps `block` under `key`; a block already kept under it stays.
    fn insert(&self, key: &BlockKey, block: &Arc<Decoded>);

    /// Whether the block `key` names is kept. A check counts nothing: it is no read, and marks
    /// no block as read. A cache that does not answer holds nothing as far as a check knows.
    fn contains(&self, key: &BlockKey) -> bool {
        let _ = key;
        false
    }
}

/// A cache bound to one object and to where a reader's bytes start in it (a layer file inside
/// its object).
#[derive(Clone)]
pub struct KeptBlocks {
    cache: Arc<dyn DecodedBlocks>,
    object: ObjectName,
    base: u64,
}

impl fmt::Debug for KeptBlocks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeptBlocks")
            .field("object", &self.object)
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl KeptBlocks {
    /// `cache` for the reader of `object` whose byte 0 is the object's byte `base`.
    pub fn new(cache: Arc<dyn DecodedBlocks>, object: ObjectName, base: u64) -> Self {
        KeptBlocks {
            cache,
            object,
            base,
        }
    }

    /// The key of the block whose frame lies at the reader's `offset`.
    pub fn key(&self, offset: u64, encoded: u32, decoded: u32, representation: u8) -> BlockKey {
        BlockKey {
            object: self.object,
            offset: self.base.saturating_add(offset),
            encoded,
            decoded,
            representation,
        }
    }

    /// The cache.
    pub fn cache(&self) -> &Arc<dyn DecodedBlocks> {
        &self.cache
    }
}

/// What [`PassBlocks`] keeps at most for each thread of the pass.
const PASS_BYTES: usize = 1 << 20;

/// The blocks that one pass over a whole chain decoded last, at most 1 MiB for each of its threads. A
/// layer's data lies packed in the order it was written: one block holds parts of runs that lie apart
/// on the disk, and without this a pass decodes it once for each of them.
#[derive(Debug)]
pub struct PassBlocks {
    last: parking_lot::Mutex<Last>,
    most: usize,
}

#[derive(Debug, Default)]
struct Last {
    blocks: VecDeque<(BlockKey, Arc<Decoded>)>,
    bytes: usize,
}

impl PassBlocks {
    /// An empty one, for one pass of one thread.
    pub fn for_a_pass() -> Arc<dyn DecodedBlocks> {
        Self::for_a_pass_of(1)
    }

    /// An empty one, for one pass that `threads` threads share.
    pub fn for_a_pass_of(threads: usize) -> Arc<dyn DecodedBlocks> {
        Arc::new(PassBlocks {
            last: parking_lot::Mutex::default(),
            most: PASS_BYTES.saturating_mul(threads.max(1)),
        })
    }
}

impl DecodedBlocks for PassBlocks {
    fn get(&self, key: &BlockKey) -> Option<Arc<Decoded>> {
        let last = self.last.lock();
        // The newest first: a pass comes back to a block soon or not at all.
        let mut blocks = last.blocks.iter().rev();
        let found = blocks.find(|(known, _)| known.offset == key.offset && known == key);
        found.map(|(_, block)| Arc::clone(block))
    }

    fn insert(&self, key: &BlockKey, block: &Arc<Decoded>) {
        let mut last = self.last.lock();
        last.bytes = last.bytes.saturating_add(block.len());
        last.blocks.push_back((*key, Arc::clone(block)));
        while last.bytes > self.most
            && let Some((_, gone)) = last.blocks.pop_front()
        {
            last.bytes = last.bytes.saturating_sub(gone.len());
        }
    }
}

#[cfg(test)]
#[path = "decoded.test.rs"]
mod tests;
