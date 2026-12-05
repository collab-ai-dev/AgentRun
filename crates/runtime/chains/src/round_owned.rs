//! The pages a running handoff's round copied, carried beside the round's file.
//!
//! A round writes each page it copied into `round.memory` at the page's image offset. Which
//! pages it copied is recorded in `round.owned`, the byte runs of the image the copy wrote,
//! sorted and disjoint, so an encode needs no filesystem that shows holes page by page. A page
//! the copy could not read (the guest gave it back) is in no run: it keeps the page beneath.
//!
//! The file is an 8-byte magic, then each run as its start and end, little-endian `u64`s. It is
//! written whole under a temporary name and renamed, so a reader never meets half of it.

use std::fs;
use std::io::{self, Write};
use std::ops::Range;
use std::path::Path;

/// The name of the round's pages, at their image offsets, in the round's directory.
pub const ROUND_MEMORY_FILE: &str = "round.memory";

/// The name of the owned runs, in the round's directory.
pub const ROUND_OWNED_FILE: &str = "round.owned";

/// The file's first bytes.
const MAGIC: &[u8; 8] = b"ARROWN01";

/// The byte runs a round's copy wrote, merged as they come.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnedRuns {
    runs: Vec<Range<u64>>,
}

impl OwnedRuns {
    /// No run.
    pub fn new() -> Self {
        OwnedRuns::default()
    }

    /// Adds `run`: one that touches or overlaps the last is merged into it. Runs come in any
    /// order; [`OwnedRuns::into_runs`] sorts and merges them.
    pub fn push(&mut self, run: Range<u64>) {
        if run.is_empty() {
            return;
        }
        if let Some(last) = self.runs.last_mut()
            && run.start <= last.end
            && run.end >= last.start
        {
            last.start = last.start.min(run.start);
            last.end = last.end.max(run.end);
            return;
        }
        self.runs.push(run);
    }

    /// Whether no run was added.
    pub fn is_empty(&self) -> bool {
        self.runs.is_empty()
    }

    /// The runs, sorted and disjoint.
    pub fn into_runs(mut self) -> Vec<Range<u64>> {
        self.runs.sort_unstable_by_key(|run| run.start);
        let mut merged: Vec<Range<u64>> = Vec::with_capacity(self.runs.len());
        for run in self.runs {
            match merged.last_mut() {
                Some(last) if run.start <= last.end => last.end = last.end.max(run.end),
                _ => merged.push(run),
            }
        }
        merged
    }

    /// Writes the runs into `dir` as [`ROUND_OWNED_FILE`], whole.
    pub fn write(self, dir: &Path) -> io::Result<()> {
        let runs = self.into_runs();
        let mut bytes = Vec::with_capacity(MAGIC.len() + runs.len() * 16);
        bytes.extend_from_slice(MAGIC);
        for run in &runs {
            bytes.extend_from_slice(&run.start.to_le_bytes());
            bytes.extend_from_slice(&run.end.to_le_bytes());
        }
        let staged = dir.join(format!(".{ROUND_OWNED_FILE}.tmp"));
        let mut file = fs::File::create(&staged)?;
        file.write_all(&bytes)?;
        drop(file);
        fs::rename(&staged, dir.join(ROUND_OWNED_FILE))
    }
}

/// The runs a round's directory `dir` names as owned: none where the backend wrote no
/// [`ROUND_OWNED_FILE`]. A file that is not whole, or whose runs are not sorted, disjoint and
/// non-empty, is refused.
pub fn read_owned(dir: &Path) -> io::Result<Option<Vec<Range<u64>>>> {
    let bytes = match fs::read(dir.join(ROUND_OWNED_FILE)) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let invalid = |what: &str| io::Error::new(io::ErrorKind::InvalidData, what.to_owned());
    let Some(body) = bytes.strip_prefix(MAGIC.as_slice()) else {
        return Err(invalid("a round's owned runs without their magic"));
    };
    if body.len() % 16 != 0 {
        return Err(invalid("a round's owned runs cut short"));
    }
    let mut runs: Vec<Range<u64>> = Vec::with_capacity(body.len() / 16);
    for pair in body.chunks_exact(16) {
        let (start, end) = pair.split_at(8);
        let word = |half: &[u8]| {
            let mut bytes = [0u8; 8];
            bytes.copy_from_slice(half);
            u64::from_le_bytes(bytes)
        };
        let run = word(start)..word(end);
        if run.is_empty() || runs.last().is_some_and(|last| run.start < last.end) {
            return Err(invalid("a round's owned runs out of order or empty"));
        }
        runs.push(run);
    }
    Ok(Some(runs))
}

#[cfg(test)]
#[path = "round_owned.test.rs"]
mod tests;
