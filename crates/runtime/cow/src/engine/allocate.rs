//! Allocate-ahead: a writer created with `allocate_ahead = k` allocates chunks of 2^k blocks as
//! unwritten extents at its first write into them, so the first writes of several queues into
//! one region run together and the region's extents stay contiguous.

use std::ops::Range;

use crate::delta::{BLOCK, MAX_ALLOCATE_AHEAD};

/// The chunks an engine allocated last, which it does not allocate again.
pub const RECENT_CHUNKS: usize = 32;

/// The allocate-ahead policy of one engine.
#[derive(Clone, Debug)]
pub struct AllocateAhead {
    chunk_blocks: u64,
    blocks: u64,
    recent: [u64; RECENT_CHUNKS],
    filled: usize,
    next: usize,
}

impl AllocateAhead {
    /// The policy of a writer of `blocks` blocks with `allocate_ahead = shift`; `None` for 0, or
    /// for a shift above the format's largest.
    pub fn new(shift: u8, blocks: u64) -> Option<Self> {
        (1..=MAX_ALLOCATE_AHEAD)
            .contains(&shift)
            .then(|| AllocateAhead {
                chunk_blocks: 1 << shift,
                blocks,
                recent: [0; RECENT_CHUNKS],
                filled: 0,
                next: 0,
            })
    }

    /// The chunk's size in bytes.
    pub fn chunk_bytes(&self) -> u64 {
        self.chunk_blocks * BLOCK
    }

    /// The block ranges a write of `len` bytes at `offset` allocates ahead, at most the two
    /// chunks it touches: none for a write of one chunk or more; else each chunk that holds no
    /// `data` block (`holds_data`) and is not among the chunks allocated last. The chunks
    /// returned count as allocated, whether the allocation succeeds or not: a failed allocation
    /// is ignored and the write allocates its own blocks.
    pub fn plan(
        &mut self,
        offset: u64,
        len: u64,
        mut holds_data: impl FnMut(Range<u64>) -> bool,
    ) -> [Option<Range<u64>>; 2] {
        let mut out = [None, None];
        if len == 0 || len >= self.chunk_bytes() {
            return out;
        }
        let first = offset / self.chunk_bytes();
        let last = (offset + len - 1) / self.chunk_bytes();
        for (slot, chunk) in out.iter_mut().zip(first..=last) {
            if self.recent[..self.filled].contains(&chunk) {
                continue;
            }
            let start = chunk * self.chunk_blocks;
            let blocks = start..(start + self.chunk_blocks).min(self.blocks);
            if blocks.is_empty() || holds_data(blocks.clone()) {
                continue;
            }
            self.remember(chunk);
            *slot = Some(blocks);
        }
        out
    }

    fn remember(&mut self, chunk: u64) {
        self.recent[self.next] = chunk;
        self.next = (self.next + 1) % RECENT_CHUNKS;
        self.filled = (self.filled + 1).min(RECENT_CHUNKS);
    }
}

#[cfg(test)]
#[path = "allocate.test.rs"]
mod tests;
