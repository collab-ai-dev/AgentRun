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
//!
//! Every set lives in the VM's journal, `<run dir>/rounds/NNNNNNNN.set` (the directory `0700`,
//! each set made new, `0600`), never in a round's own directory: the node removes those once a
//! handoff's held capture stands, and a rollback, a failed stop or an adoption must still find
//! every set to give it back. A journal that cannot be read is never an empty one.

use std::fs::{self, File};
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};

use agentrun_block_sys::DataExtents;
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

/// The set of the data runs of the memory that `file` holds in `image` (its range of the file),
/// each widened to whole pages: what a capture wrote into it. A filesystem that shows no holes
/// names the whole image, a superset.
pub fn runs_of_file(
    file: &File,
    image: std::ops::Range<u64>,
    operation: &'static str,
) -> Result<Vec<SetRun>> {
    let end = file
        .metadata()
        .map_err(|error| {
            DriverError::io(operation, agentrun_error::Disposition::NotApplied, error)
        })?
        .len()
        .min(image.end)
        .max(image.start);
    let found = DataExtents::collect(file, image.start..end).map_err(|error| {
        crate::error::backend_error(operation, agentrun_error::Disposition::NotApplied, error)
    })?;
    let size = end - image.start;
    let pages_end = size.div_ceil(PAGE_BYTES).saturating_mul(PAGE_BYTES);
    let mut runs: Vec<SetRun> = Vec::with_capacity(found.len());
    for run in found {
        let (start, end) = (
            run.start.saturating_sub(image.start),
            run.end.saturating_sub(image.start),
        );
        let start = start - start % PAGE_BYTES;
        let end = end
            .div_ceil(PAGE_BYTES)
            .saturating_mul(PAGE_BYTES)
            .min(pages_end);
        if end <= start {
            continue;
        }
        match runs.last_mut() {
            Some(last) if start <= last.offset + last.length => {
                last.length = end.max(last.offset + last.length) - last.offset;
            }
            _ => runs.push(SetRun {
                offset: start,
                length: end - start,
            }),
        }
    }
    Ok(runs)
}

/// The journal of sets, in a VM's run directory.
pub const JOURNAL_DIR: &str = "rounds";

/// The journal of the run directory `run_dir`, made where it is missing.
pub fn journal(run_dir: &Path) -> io::Result<PathBuf> {
    let dir = run_dir.join(JOURNAL_DIR);
    match fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => Ok(dir),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(dir),
        Err(error) => Err(error),
    }
}

/// The sets in the journal of `run_dir`, oldest first: what an adoption finds.
pub fn read_journal(run_dir: &Path) -> io::Result<Vec<PathBuf>> {
    let listing = match fs::read_dir(run_dir.join(JOURNAL_DIR)) {
        Ok(listing) => listing,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut sets: Vec<(u32, PathBuf)> = Vec::new();
    for entry in listing {
        let path = entry?.path();
        if let Some(number) = set_number(&path) {
            sets.push((number, path));
        }
    }
    sets.sort();
    Ok(sets.into_iter().map(|(_, path)| path).collect())
}

/// The number a set's name in the journal carries.
fn set_number(path: &Path) -> Option<u32> {
    path.file_name()?
        .to_str()?
        .strip_suffix(".set")?
        .parse()
        .ok()
}

/// What a VM's rounds hold: how many it took, and each set the VMM wrote and has not taken back.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MemoryRounds {
    taken: u32,
    held: Vec<PathBuf>,
    /// The number of the journal's newest set name.
    named: u32,
}

impl MemoryRounds {
    /// The rounds of a journal holding `sets`, oldest first: each a round not given back.
    pub fn of_journal(sets: Vec<PathBuf>) -> Self {
        let named = sets
            .iter()
            .filter_map(|path| set_number(path))
            .max()
            .unwrap_or(0);
        MemoryRounds {
            taken: u32::try_from(sets.len()).unwrap_or(u32::MAX),
            held: sets,
            named,
        }
    }

    /// The rounds taken so far.
    pub fn taken(&self) -> u32 {
        self.taken
    }

    /// Whether the next round is the first: it starts the dirty log.
    pub fn first(&self) -> bool {
        self.taken == 0
    }

    /// The name of the next set in a journal: never one named before.
    pub fn next_set_name(&mut self) -> String {
        self.named = self.named.saturating_add(1);
        set_name(self.named)
    }

    /// Records a round whose set the VMM wrote.
    pub fn took(&mut self, set: PathBuf) -> u32 {
        self.taken = self.taken.saturating_add(1);
        self.held.push(set);
        self.taken
    }

    /// Records a set that is no round, given back with the rounds: the pages a capture's own diff
    /// took out of the dirty log.
    pub fn hold(&mut self, set: PathBuf) {
        self.held.push(set);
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

/// The name of set `number` in the journal.
pub fn set_name(number: u32) -> String {
    format!("{number:08}.set")
}

#[cfg(test)]
#[path = "rounds.test.rs"]
mod tests;
