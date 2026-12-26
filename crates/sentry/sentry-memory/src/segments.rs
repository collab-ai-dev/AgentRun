//! The read-ahead of a program's loadable segments: their page cache pages are charged to the
//! cgroup that first reads them, so a launcher reads them before the program's cgroup holds it,
//! and the workload's reclaim at its limit cannot take the code that must act there.

use std::path::Path;

use crate::error::Error;

/// The bytes of a file's head the plan reads.
pub const HEAD_BYTES: usize = 4096;
/// The smallest program header that holds a segment's file size.
const MIN_PHENTSIZE: usize = 40;
/// `PT_LOAD`.
const PT_LOAD: u32 = 1;

/// What a read-ahead advises.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadAheadPlan<'a> {
    /// The whole file: it is no little-endian ELF64 file, or its headers lie past its head.
    Whole,
    /// The file range of each loadable segment.
    Segments(LoadSegments<'a>),
}

/// The `(offset, length)` file ranges of the loadable segments named in a file's head; a segment
/// with no file bytes is skipped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadSegments<'a> {
    headers: &'a [u8],
    entry_size: usize,
}

impl Iterator for LoadSegments<'_> {
    type Item = (u64, u64);

    fn next(&mut self) -> Option<(u64, u64)> {
        while self.headers.len() >= self.entry_size {
            let (entry, rest) = self.headers.split_at(self.entry_size);
            self.headers = rest;
            let kind = u32_at(entry, 0)?;
            let offset = u64_at(entry, 8)?;
            let length = u64_at(entry, 32)?;
            if kind == PT_LOAD && length > 0 {
                return Some((offset, length));
            }
        }
        None
    }
}

/// Plans the read-ahead of a file from its first [`HEAD_BYTES`] bytes.
pub fn read_ahead_plan(head: &[u8]) -> ReadAheadPlan<'_> {
    segments(head).map_or(ReadAheadPlan::Whole, ReadAheadPlan::Segments)
}

fn segments(head: &[u8]) -> Option<LoadSegments<'_>> {
    let ident = head.get(..6)?;
    if ident[..4] != [0x7f, b'E', b'L', b'F'] || ident[4] != 2 || ident[5] != 1 {
        return None;
    }
    let table = usize::try_from(u64_at(head, 0x20)?).ok()?;
    let entry_size = usize::from(u16_at(head, 0x36)?);
    let count = usize::from(u16_at(head, 0x38)?);
    if entry_size < MIN_PHENTSIZE {
        return None;
    }
    let end = table.checked_add(entry_size.checked_mul(count)?)?;
    let headers = head.get(table..end)?;
    Some(LoadSegments {
        headers,
        entry_size,
    })
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(*bytes.get(at..)?.first_chunk()?))
}

/// The bytes of one advice: the kernel cuts a longer one to its read-ahead window, this long by
/// default, and drops the rest without an error.
#[cfg(any(target_os = "linux", test))]
const PIECE_BYTES: u64 = 128 << 10;

/// The pieces of `length` bytes from `offset`, in order: the offset and the length of each advice.
#[cfg(any(target_os = "linux", test))]
fn pieces(offset: u64, length: u64) -> impl Iterator<Item = (u64, u64)> {
    let end = offset.saturating_add(length);
    std::iter::successors(Some(offset), |at| at.checked_add(PIECE_BYTES))
        .take_while(move |at| *at < end)
        .map(move |at| (at, (end - at).min(PIECE_BYTES)))
}

/// Reads a program's loadable segments into the page cache with `POSIX_FADV_WILLNEED`, piece by
/// piece, or the whole file where it is no ELF64 program. It starts the reads and waits for none.
/// Nothing is copied into the caller, and a cached page keeps its charge.
#[cfg(target_os = "linux")]
pub fn read_ahead(path: &Path) -> Result<(), Error> {
    use std::io::{Error as IoError, Read};
    use std::num::NonZeroU64;

    use rustix::fs::{Advice, fadvise};
    use snafu::ResultExt;

    use crate::error::ReadAheadSnafu;

    let mut file = std::fs::File::open(path).context(ReadAheadSnafu)?;
    let mut head = [0u8; HEAD_BYTES];
    let mut filled = 0;
    while filled < head.len() {
        let read = file.read(&mut head[filled..]).context(ReadAheadSnafu)?;
        if read == 0 {
            break;
        }
        filled += read;
    }
    let advise = |offset: u64, length: u64| {
        pieces(offset, length).try_for_each(|(offset, length)| {
            fadvise(&file, offset, NonZeroU64::new(length), Advice::WillNeed)
                .map_err(IoError::from)
                .context(ReadAheadSnafu)
        })
    };
    match read_ahead_plan(&head[..filled]) {
        ReadAheadPlan::Whole => advise(0, file.metadata().context(ReadAheadSnafu)?.len()),
        ReadAheadPlan::Segments(mut segments) => {
            segments.try_for_each(|(offset, length)| advise(offset, length))
        }
    }
}

/// Reads a program ahead: this system has no read-ahead advice.
#[cfg(not(target_os = "linux"))]
pub fn read_ahead(_path: &Path) -> Result<(), Error> {
    crate::error::UnsupportedSnafu.fail()
}

#[cfg(test)]
#[path = "segments.test.rs"]
mod tests;
