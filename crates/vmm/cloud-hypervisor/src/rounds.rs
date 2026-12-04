//! Memory rounds: the guest's written pages taken while its vCPUs run.
//!
//! `PUT vm.memory-round {"verb": "take"}` lends one descriptor, the set file. The VMM takes and
//! clears its dirty log and its device bitmaps (it starts the log on the first round), writes the
//! runs written since the last round into the set as pairs of (u64 LE offset in the memory file,
//! u64 LE length), and answers each saved range with its guest address, its length and the VMM's
//! virtual address of it. The VMM copies no page: the node reads each run from the VMM's memory at
//! the run's host address and writes it into the checkpoint's memory file at its offset.
//!
//! The saved ranges lie one after another in the memory file, in the order the answer gives them,
//! so a file offset falls in exactly one range. Once a set is written it is the only record of
//! what the round took: the node gives it back (`{"verb": "give_back"}`, the set lent again) on a
//! later failure.

use std::path::PathBuf;

use agentrun_vmm_driver::{DriverError, Result};

use crate::api::model::SavedRange;

const OPERATION: &str = "take_round";

/// The size of one pair of a set file.
pub const SET_ENTRY_BYTES: usize = 16;
/// The page size the guest's memory is written in.
pub const PAGE_BYTES: u64 = 4096;

fn refuse<T>(reason: impl Into<String>) -> Result<T> {
    Err(DriverError::failed(
        OPERATION,
        agentrun_error::Disposition::Indeterminate,
        reason,
    ))
}

/// A run of the memory file a round took.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SetRun {
    pub offset: u64,
    pub length: u64,
}

/// Decodes a set file: pairs of (offset, length), each length a whole number of pages, in order,
/// apart.
pub fn decode_set(bytes: &[u8]) -> Result<Vec<SetRun>> {
    if !bytes.len().is_multiple_of(SET_ENTRY_BYTES) {
        return refuse(format!(
            "a set of {} bytes is not whole pairs of {SET_ENTRY_BYTES}",
            bytes.len()
        ));
    }
    let mut runs = Vec::with_capacity(bytes.len() / SET_ENTRY_BYTES);
    let mut end = 0u64;
    for pair in bytes.chunks_exact(SET_ENTRY_BYTES) {
        let mut offset = [0u8; 8];
        let mut length = [0u8; 8];
        offset.copy_from_slice(&pair[..8]);
        length.copy_from_slice(&pair[8..]);
        let run = SetRun {
            offset: u64::from_le_bytes(offset),
            length: u64::from_le_bytes(length),
        };
        if run.length == 0 || run.offset < end {
            return refuse("a set run that is empty, out of order or overlapping");
        }
        end = match run.offset.checked_add(run.length) {
            Some(end) => end,
            None => return refuse("a set run past the largest offset"),
        };
        runs.push(run);
    }
    Ok(runs)
}

/// Encodes a set file.
pub fn encode_set(runs: &[SetRun]) -> Vec<u8> {
    let mut out = Vec::with_capacity(runs.len() * SET_ENTRY_BYTES);
    for run in runs {
        out.extend_from_slice(&run.offset.to_le_bytes());
        out.extend_from_slice(&run.length.to_le_bytes());
    }
    out
}

/// One piece of a round's copy: `length` bytes from the VMM's address `host` to the memory file
/// at `offset`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CopyPiece {
    pub offset: u64,
    pub host: u64,
    pub length: u64,
}

/// Plans the copy of a set's runs from the saved ranges: each run split where it crosses from one
/// range to the next. A run outside every range fails the round.
pub fn plan_copy(ranges: &[SavedRange], runs: &[SetRun]) -> Result<Vec<CopyPiece>> {
    let mut starts = Vec::with_capacity(ranges.len());
    let mut file_offset = 0u64;
    for range in ranges {
        starts.push(file_offset);
        file_offset = match file_offset.checked_add(range.length) {
            Some(end) => end,
            None => return refuse("saved ranges past the largest offset"),
        };
    }
    let mut pieces = Vec::new();
    for run in runs {
        let mut at = run.offset;
        let end = run.offset + run.length;
        while at < end {
            let index = match starts.partition_point(|start| *start <= at) {
                0 => return refuse("a set run before the first saved range"),
                n => n - 1,
            };
            let range = ranges[index];
            let range_end = starts[index] + range.length;
            if at >= range_end {
                return refuse("a set run outside the saved ranges");
            }
            let length = end.min(range_end) - at;
            let Some(host) = range.host.checked_add(at - starts[index]) else {
                return refuse("a host address past the largest");
            };
            pieces.push(CopyPiece {
                offset: at,
                host,
                length,
            });
            at += length;
        }
    }
    Ok(pieces)
}

/// The pages of a set.
pub fn pages(runs: &[SetRun]) -> u64 {
    runs.iter().map(|run| run.length.div_ceil(PAGE_BYTES)).sum()
}

/// What a VM's rounds hold: how many it took, and each set the VMM wrote and has not taken back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryRounds {
    taken: u32,
    held: Vec<PathBuf>,
}

impl MemoryRounds {
    /// The rounds taken so far.
    pub fn taken(&self) -> u32 {
        self.taken
    }

    /// Whether the next round is the first: it starts the dirty log.
    pub fn first(&self) -> bool {
        self.taken == 0
    }

    /// Records a round whose set the VMM wrote.
    pub fn took(&mut self, set: PathBuf) -> u32 {
        self.taken = self.taken.saturating_add(1);
        self.held.push(set);
        self.taken
    }

    /// The sets the VMM must take back, oldest first.
    pub fn held(&self) -> &[PathBuf] {
        &self.held
    }

    /// Every set was given back.
    pub fn given_back(&mut self) {
        self.held.clear();
    }

    /// The sets up to `count` were given back.
    pub fn given_back_first(&mut self, count: usize) {
        self.held.drain(..count.min(self.held.len()));
    }
}

/// The set file of round `number` in a round's directory.
pub fn set_name(number: u32) -> String {
    format!("round-{number}.set")
}

#[cfg(test)]
#[path = "rounds.test.rs"]
mod tests;
