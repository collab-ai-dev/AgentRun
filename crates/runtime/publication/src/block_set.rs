//! A set of a disk's blocks, as runs in ascending order: which blocks a layer has, for the node
//! that joins it with others later without reading it back.

use std::ops::Range;

use agentrun_cow::delta::BLOCK;

use crate::error::{Result, refused};

/// The bytes of one run as a file holds it: its first block and its end, both 64-bit little
/// endian.
const RUN_BYTES: usize = 16;

/// A set of blocks of 4 KiB. No two runs of it touch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockSet {
    runs: Vec<Range<u64>>,
}

impl BlockSet {
    /// The empty set.
    pub fn new() -> Self {
        BlockSet::default()
    }

    /// Adds `blocks`, which begin no earlier than the last run does.
    pub fn push(&mut self, blocks: Range<u64>) {
        if blocks.is_empty() {
            return;
        }
        match self.runs.last_mut() {
            Some(last) if last.end >= blocks.start => last.end = last.end.max(blocks.end),
            _ => self.runs.push(blocks),
        }
    }

    /// The runs, in order.
    pub fn runs(&self) -> &[Range<u64>] {
        &self.runs
    }

    /// Whether it has no block.
    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    /// How many blocks it has.
    pub fn blocks(&self) -> u64 {
        self.runs.iter().map(|run| run.end - run.start).sum()
    }

    /// The bytes of its blocks.
    pub fn bytes(&self) -> u64 {
        self.blocks() * BLOCK
    }

    /// Every block of this set and of `other`.
    pub fn union(&self, other: &BlockSet) -> BlockSet {
        let mut out = BlockSet::new();
        let (mut a, mut b) = (self.runs.iter().peekable(), other.runs.iter().peekable());
        loop {
            let next = match (a.peek(), b.peek()) {
                (Some(x), Some(y)) if x.start <= y.start => a.next(),
                (Some(_), None) => a.next(),
                (_, Some(_)) => b.next(),
                (None, None) => break,
            };
            if let Some(run) = next {
                out.push(run.clone());
            }
        }
        out
    }

    /// Its bytes in a file: the runs one after the other, with no header.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.runs.len() * RUN_BYTES);
        for run in &self.runs {
            out.extend_from_slice(&run.start.to_le_bytes());
            out.extend_from_slice(&run.end.to_le_bytes());
        }
        out
    }

    /// The set that the bytes of a file are. A length that is no whole number of runs, an empty
    /// run and runs out of order are refused.
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        if !bytes.len().is_multiple_of(RUN_BYTES) {
            return refused(format!(
                "a block set of {} bytes, no whole number of runs",
                bytes.len()
            ));
        }
        let mut runs: Vec<Range<u64>> = Vec::with_capacity(bytes.len() / RUN_BYTES);
        for run in bytes.chunks_exact(RUN_BYTES) {
            let word = |at: usize| {
                let mut word = [0u8; 8];
                word.copy_from_slice(&run[at..at + 8]);
                u64::from_le_bytes(word)
            };
            let run = word(0)..word(8);
            if run.is_empty() || runs.last().is_some_and(|last| last.end >= run.start) {
                return refused(format!(
                    "a block set whose run {}..{} is empty or out of order",
                    run.start, run.end
                ));
            }
            runs.push(run);
        }
        Ok(BlockSet { runs })
    }
}

impl FromIterator<u64> for BlockSet {
    /// The set of blocks given in ascending order.
    fn from_iter<I: IntoIterator<Item = u64>>(blocks: I) -> Self {
        let mut set = BlockSet::new();
        for block in blocks {
            set.push(block..block + 1);
        }
        set
    }
}

#[cfg(test)]
#[path = "block_set.test.rs"]
mod tests;
