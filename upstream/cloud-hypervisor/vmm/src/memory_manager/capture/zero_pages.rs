// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A capture into a new image leaves a hole for each page that reads as
//! zero.
//!
//! A cold private guest's first capture writes every page present or
//! swapped but the host's shared zero page. A page the guest wrote zeros to
//! (a zeroed allocation, an emptied page table, a cleared buffer) is present
//! and still reads as zero: only its content tells. With `memory_skip_zero`
//! the manager says the layer is a new image at offset 0, whose holes read
//! as zero. The capture refuses a layer that holds data where the memory
//! goes, reads each page it would write up to its first byte that is not
//! zero, and writes only the runs of pages that hold data, each from
//! page-aligned guest memory and at most 16 MiB a write; a page that reads
//! as zero stays a hole. A page the guest never touched maps the host's zero
//! page on that read and allocates nothing. A layer whose holes mean the
//! page beneath must never ask for it.

use std::fs::File;
use std::io;
use std::ops::Range;
use std::os::fd::AsFd;

use vm_allocator::page_size::get_page_size;
use vm_memory::{GuestAddress, GuestMemoryBackend};

use super::{MAX_WRITE, pwrite_all};
use crate::GuestMemory;
use crate::sparse::next_data_extent;

/// The bytes the zero check reads at a time: a page that holds data most
/// often shows it in its first chunk.
const CHUNK: usize = 512;

/// Refuses a layer that holds data in `[offset, offset + len)`, or cannot
/// tell its holes there: only where it holds none does a page left
/// unwritten read as zero.
pub(super) fn check_new(file: &File, offset: u64, len: u64) -> io::Result<()> {
    let end = offset
        .checked_add(len)
        .ok_or_else(|| io::Error::other("the layer's offset overflows"))?;
    match next_data_extent(file.as_fd(), offset, end) {
        Ok(None) => Ok(()),
        Ok(Some((at, _))) => Err(io::Error::other(format!(
            "the layer holds data at {at:#x}, where a zero page left a hole would not read as zero"
        ))),
        Err(e) => Err(io::Error::other(format!(
            "the layer cannot tell its holes, so a zero page left a hole might not read as zero: {e}"
        ))),
    }
}

/// Writes the pages of the `len` bytes of guest memory at `gpa` that do not
/// read as zero into `file` at `offset` plus their place in the run; a page
/// that reads as zero is left unwritten.
pub(super) fn write_data(
    memory: &GuestMemory,
    file: &File,
    offset: u64,
    gpa: u64,
    len: u64,
) -> io::Result<()> {
    let page = get_page_size();
    if !offset.is_multiple_of(page) || !gpa.is_multiple_of(page) {
        return Err(io::Error::other(format!(
            "the run of guest memory at {gpa:#x} to {offset:#x} is not page-aligned"
        )));
    }
    data_runs(
        len,
        page,
        MAX_WRITE,
        |at| reads_zero(memory, gpa + at, page),
        |run| {
            let host = memory
                .get_host_address(GuestAddress(gpa + run.start))
                .map_err(io::Error::other)?;
            pwrite_all(file, host, run.end - run.start, offset + run.start)
        },
    )
}

/// Calls `write` with each run of `[0, len)` whose pages do not read as
/// zero, in order, cut so that none is longer than `max`; `zero` says
/// whether the page at an offset reads as zero. A run starts and ends on a
/// page boundary; `len` and `max` must be whole pages.
fn data_runs(
    len: u64,
    page: u64,
    max: u64,
    mut zero: impl FnMut(u64) -> io::Result<bool>,
    mut write: impl FnMut(Range<u64>) -> io::Result<()>,
) -> io::Result<()> {
    if page == 0 || !len.is_multiple_of(page) || max < page || !max.is_multiple_of(page) {
        return Err(io::Error::other(format!(
            "a run of {len:#x} bytes cut at {max:#x} is not whole pages of {page:#x}"
        )));
    }
    let mut start = None;
    let mut at = 0;
    while at < len {
        match (zero(at)?, start) {
            (true, Some(from)) => {
                write(from..at)?;
                start = None;
            }
            (false, Some(from)) if at - from == max => {
                write(from..at)?;
                start = Some(at);
            }
            (false, None) => start = Some(at),
            (true, None) | (false, Some(_)) => {}
        }
        at += page;
    }
    if let Some(from) = start {
        write(from..len)?;
    }
    Ok(())
}

/// Whether the `len` bytes of guest memory at `gpa` read as zero.
fn reads_zero(memory: &GuestMemory, gpa: u64, len: u64) -> io::Result<bool> {
    let slice = memory
        .get_slice(GuestAddress(gpa), len as usize)
        .map_err(io::Error::other)?;
    let mut chunk = [0u8; CHUNK];
    let mut at = 0;
    while at < slice.len() {
        let take = (slice.len() - at).min(CHUNK);
        let read = slice
            .subslice(at, take)
            .map_err(io::Error::other)?
            .copy_to(&mut chunk[..take]);
        if chunk[..read].iter().fold(0, |any, byte| any | byte) != 0 {
            return Ok(false);
        }
        at += take;
    }
    Ok(true)
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use std::os::unix::fs::FileExt;

    use vm_memory::Bytes;

    use super::*;

    /// The smallest unit a direct write aligns to.
    const PAGE: u64 = 4096;

    /// The runs written of `len` bytes, cut at `max`, where the pages of
    /// the indexes in `zero` read as zero.
    fn runs(len: u64, max: u64, zero: &[u64]) -> Vec<Range<u64>> {
        let mut out = Vec::new();
        data_runs(
            len,
            PAGE,
            max,
            |at| Ok(zero.contains(&(at / PAGE))),
            |run| {
                out.push(run);
                Ok(())
            },
        )
        .unwrap();
        out
    }

    /// The data extents of a file, by `SEEK_DATA` and `SEEK_HOLE`.
    fn data(file: &File) -> Vec<Range<u64>> {
        let end = file.metadata().unwrap().len();
        let mut out = Vec::new();
        let mut at = 0;
        while let Some((start, len)) = next_data_extent(file.as_fd(), at, end).unwrap() {
            out.push(start..start + len);
            at = start + len;
        }
        out
    }

    #[test]
    fn an_all_zero_run_writes_nothing() {
        let zero: Vec<u64> = (0..16).collect();
        assert_eq!(runs(16 * PAGE, MAX_WRITE, &zero), Vec::<Range<u64>>::new());
    }

    #[test]
    fn a_mixed_run_writes_the_pages_between_its_zero_pages() {
        assert_eq!(
            runs(8 * PAGE, MAX_WRITE, &[1, 4, 5, 7]),
            vec![0..PAGE, 2 * PAGE..4 * PAGE, 6 * PAGE..7 * PAGE]
        );
        assert_eq!(runs(3 * PAGE, MAX_WRITE, &[0]), vec![PAGE..3 * PAGE]);
        assert_eq!(runs(8 * PAGE, MAX_WRITE, &[]), vec![0..8 * PAGE]);
    }

    #[test]
    fn every_write_is_whole_aligned_pages_and_covers_the_data_once() {
        let zero: Vec<u64> = (0..64).filter(|p| p % 3 == 0 || p % 7 == 0).collect();
        let written = runs(64 * PAGE, 4 * PAGE, &zero);
        let mut pages = Vec::new();
        for run in &written {
            assert!(run.start.is_multiple_of(PAGE) && run.end.is_multiple_of(PAGE));
            assert!(run.start < run.end && run.end - run.start <= 4 * PAGE);
            pages.extend(run.start / PAGE..run.end / PAGE);
        }
        let want: Vec<u64> = (0..64).filter(|p| !zero.contains(p)).collect();
        assert_eq!(pages, want);
        // A run or a cut that is not whole pages is refused.
        let ok = |_| Ok(false);
        let keep = |_| Ok(());
        data_runs(PAGE + 512, PAGE, MAX_WRITE, ok, keep).unwrap_err();
        data_runs(PAGE, PAGE, PAGE + 512, ok, keep).unwrap_err();
        data_runs(PAGE, PAGE, 0, ok, keep).unwrap_err();
    }

    #[test]
    fn no_write_is_longer_than_16_mib() {
        let len = 2 * MAX_WRITE + 2 * PAGE;
        assert_eq!(
            runs(len, MAX_WRITE, &[]),
            vec![0..MAX_WRITE, MAX_WRITE..2 * MAX_WRITE, 2 * MAX_WRITE..len]
        );
        // A zero page ends a run, and the next counts its 16 MiB anew.
        assert_eq!(
            runs(len, MAX_WRITE, &[1]),
            vec![
                0..PAGE,
                2 * PAGE..2 * PAGE + MAX_WRITE,
                2 * PAGE + MAX_WRITE..len
            ]
        );
    }

    #[test]
    fn a_page_reads_zero_up_to_its_last_byte() {
        let page = get_page_size();
        let memory = GuestMemory::from_ranges(&[(GuestAddress(0), 3 * page as usize)]).unwrap();
        memory.write_slice(&[1], GuestAddress(page - 1)).unwrap();
        memory
            .write_slice(&vec![0; page as usize], GuestAddress(2 * page))
            .unwrap();
        assert!(!reads_zero(&memory, 0, page).unwrap());
        // Never touched, and written with zeros.
        assert!(reads_zero(&memory, page, page).unwrap());
        assert!(reads_zero(&memory, 2 * page, page).unwrap());
    }

    #[test]
    fn a_capture_leaves_zero_pages_holes_of_a_new_file() {
        let page = get_page_size();
        let memory = GuestMemory::from_ranges(&[(GuestAddress(0), 8 * page as usize)]).unwrap();
        // Pages 1, 3 and 4 hold data; page 2 was written with zeros; the
        // others were never touched.
        for p in [1, 3, 4] {
            memory
                .write_slice(&[0xab; 16], GuestAddress(p * page + 8))
                .unwrap();
        }
        memory
            .write_slice(&vec![0; page as usize], GuestAddress(2 * page))
            .unwrap();
        let file = tempfile::tempfile().unwrap();
        file.set_len(16 * page).unwrap();
        check_new(&file, 0, 16 * page).unwrap();

        write_data(&memory, &file, 4 * page, 0, 8 * page).unwrap();
        assert_eq!(data(&file), vec![5 * page..6 * page, 7 * page..9 * page]);
        let mut back = vec![0u8; 16 * page as usize];
        file.read_exact_at(&mut back, 0).unwrap();
        let mut want = vec![0u8; 16 * page as usize];
        for p in [5, 7, 8] {
            let at = (p * page + 8) as usize;
            want[at..at + 16].fill(0xab);
        }
        assert_eq!(back, want);

        // Now the file holds data: a capture that leaves holes refuses it
        // where the data lies.
        check_new(&file, 0, 16 * page).unwrap_err();
        check_new(&file, 9 * page, 7 * page).unwrap();
        // An unaligned run is refused.
        write_data(&memory, &file, 512, 0, page).unwrap_err();
    }
}
