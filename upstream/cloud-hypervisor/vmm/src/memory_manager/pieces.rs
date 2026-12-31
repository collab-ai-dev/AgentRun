// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A copy-on-write restore maps its memory file in pieces.
//!
//! Upstream maps each saved range of the memory file over its guest memory
//! with one private mapping. A first write of the guest to a hole of the file
//! then reads a page of zeros into the file's page cache and copies it, and
//! every restore of one file shares that page cache. Each hole of the file
//! of at least 2 MiB, the 256 largest, stays the guest's private anonymous
//! memory instead (the region is anonymous and untouched when the restore
//! maps it), advised against huge pages unless the VM takes them, and each
//! piece of the file between two such holes maps in place: no mapping of the
//! file is ever split, which would take the file's mapping lock for writing
//! against every other restore of it. A file with no such hole maps as
//! upstream maps it.
//!
//! A restore told the file's data runs (`memory_runs`) takes its holes from
//! them and seeks nothing; one told none seeks the file with `SEEK_DATA` and
//! `SEEK_HOLE`. A block device has no hole and is not sought.

use std::cmp::Reverse;
use std::fs::File;
use std::io;
use std::ops::Range;
use std::os::fd::AsRawFd;

use agentrun_cow::RunSource;
use log::info;
use vm_allocator::page_size::get_page_size;
use vm_memory::{GuestAddress, GuestMemoryBackend};
use vm_migration::protocol::MemoryRangeTable;

use super::{Error, do_mmap_cow_saved_regions};
use crate::GuestMemory;
use crate::restore_options;

/// The smallest hole mapped as anonymous memory.
pub(crate) const MIN_HOLE: u64 = 2 << 20;
/// The most holes mapped as anonymous memory.
pub(crate) const MAX_HOLES: usize = 256;

/// What a piece of a saved range maps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Source {
    /// The memory file, at the piece's own offset.
    Base,
    /// The guest's private anonymous memory: a hole of the file, or a zero
    /// run.
    Anonymous,
    /// Layer `index` (in the order the descriptors were lent), at `offset`.
    Layer { index: usize, offset: u64 },
}

/// A run of the memory file that maps from a layer or as zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LayerRun {
    pub(crate) first: u64,
    pub(crate) length: u64,
    /// The layer, or none for a zero run.
    pub(crate) layer: Option<usize>,
    pub(crate) offset: u64,
}

impl LayerRun {
    fn end(&self) -> u64 {
        self.first + self.length
    }
}

/// One piece of the memory file: its byte range and what it maps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Piece {
    pub(crate) first: u64,
    pub(crate) length: u64,
    pub(crate) source: Source,
}

/// Plans the pieces of the file range `range`: runs first, then holes, the
/// rest from the base. `holes` and `runs` are sorted and apart.
pub(crate) fn plan(range: Range<u64>, holes: &[Range<u64>], runs: &[LayerRun]) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = Vec::new();
    let mut push = |first: u64, end: u64, source: Source| {
        if end <= first {
            return;
        }
        if let Some(last) = pieces.last_mut()
            && last.source == Source::Base
            && source == Source::Base
            && last.first + last.length == first
        {
            last.length += end - first;
            return;
        }
        if let Some(last) = pieces.last_mut()
            && last.source == Source::Anonymous
            && source == Source::Anonymous
            && last.first + last.length == first
        {
            last.length += end - first;
            return;
        }
        pieces.push(Piece {
            first,
            length: end - first,
            source,
        });
    };
    let mut at = range.start;
    let mut run = runs.partition_point(|r| r.end() <= at);
    let mut hole = holes.partition_point(|h| h.end <= at);
    while at < range.end {
        while run < runs.len() && runs[run].end() <= at {
            run += 1;
        }
        while hole < holes.len() && holes[hole].end <= at {
            hole += 1;
        }
        let next_run = runs.get(run).map_or(u64::MAX, |r| r.first);
        let next_hole = holes.get(hole).map_or(u64::MAX, |h| h.start);
        if next_run <= at {
            let r = runs[run];
            let end = r.end().min(range.end);
            let source = match r.layer {
                Some(index) => Source::Layer {
                    index,
                    offset: r.offset + (at - r.first),
                },
                None => Source::Anonymous,
            };
            push(at, end, source);
            at = end;
        } else if next_hole <= at {
            let end = holes[hole].end.min(next_run).min(range.end);
            push(at, end, Source::Anonymous);
            at = end;
        } else {
            let end = next_run.min(next_hole).min(range.end);
            push(at, end, Source::Base);
            at = end;
        }
    }
    pieces
}

/// Refuses a fall back to a copy where the restore named an option that
/// maps its memory file.
pub(crate) fn refuse_copy() -> Result<(), Error> {
    if restore_options::maps_its_file() {
        return Err(Error::SnapshotMmap(io::Error::other(
            "the restore's options need its memory mapped copy-on-write",
        )));
    }
    Ok(())
}

/// Keeps the holes of at least [`MIN_HOLE`], rounded inward to pages, the
/// [`MAX_HOLES`] largest, in file order.
pub(crate) fn large_holes(
    holes: impl IntoIterator<Item = Range<u64>>,
    page: u64,
) -> Vec<Range<u64>> {
    let mut kept: Vec<Range<u64>> = holes
        .into_iter()
        .map(|h| h.start.next_multiple_of(page)..(h.end / page * page))
        .filter(|h| h.end > h.start && h.end - h.start >= MIN_HOLE)
        .collect();
    if kept.len() > MAX_HOLES {
        kept.sort_by_key(|h| Reverse(h.end - h.start));
        kept.truncate(MAX_HOLES);
    }
    kept.sort_by_key(|h| h.start);
    kept
}

/// The holes of a file of `size` bytes outside its data runs, after checking
/// the runs: in order, none empty, none past the file.
pub(crate) fn holes_outside(runs: &[[u64; 2]], size: u64) -> io::Result<Vec<Range<u64>>> {
    let mut holes = Vec::new();
    let mut at = 0u64;
    for [offset, length] in runs.iter().copied() {
        let end = offset
            .checked_add(length)
            .ok_or_else(|| io::Error::other("a memory run overflows"))?;
        if length == 0 {
            return Err(io::Error::other(format!(
                "the memory run at {offset} is empty"
            )));
        }
        if offset < at {
            return Err(io::Error::other(format!(
                "the memory run at {offset} starts before the end of the one before"
            )));
        }
        if end > size {
            return Err(io::Error::other(format!(
                "the memory run at {offset} ends past the file's {size} bytes"
            )));
        }
        if offset > at {
            holes.push(at..offset);
        }
        at = end;
    }
    if at < size {
        holes.push(at..size);
    }
    Ok(holes)
}

fn is_block_device(file: &File) -> io::Result<bool> {
    use std::os::unix::fs::FileTypeExt;
    Ok(file.metadata()?.file_type().is_block_device())
}

/// A file's size: its length, or a block device's size from the device.
pub(crate) fn file_size(file: &File) -> io::Result<u64> {
    if !is_block_device(file)? {
        return Ok(file.metadata()?.len());
    }
    let mut size: u64 = 0;
    // SAFETY: BLKGETSIZE64 writes one u64 to the pointer, which names a
    // live u64 of this frame.
    let ret = unsafe { libc::ioctl(file.as_raw_fd(), BLKGETSIZE64 as _, &mut size) };
    if ret < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(size)
}

const BLKGETSIZE64: u64 = 0x8008_1272;

fn lseek(file: &File, offset: u64, whence: i32) -> io::Result<Option<u64>> {
    // SAFETY: lseek takes no pointer; the descriptor is borrowed live.
    let ret = unsafe { libc::lseek(file.as_raw_fd(), offset as libc::off_t, whence) };
    if ret >= 0 {
        return Ok(Some(ret as u64));
    }
    let e = io::Error::last_os_error();
    if e.raw_os_error() == Some(libc::ENXIO) {
        Ok(None)
    } else {
        Err(e)
    }
}

/// The holes of a regular file, sought with `SEEK_DATA` and `SEEK_HOLE`.
pub(crate) fn seek_holes(file: &File, size: u64) -> io::Result<Vec<Range<u64>>> {
    let mut holes = Vec::new();
    let mut at = 0u64;
    while at < size {
        let Some(data) = lseek(file, at, libc::SEEK_DATA)? else {
            holes.push(at..size);
            break;
        };
        if data > at {
            holes.push(at..data.min(size));
        }
        let Some(hole) = lseek(file, data, libc::SEEK_HOLE)? else {
            break;
        };
        at = hole;
    }
    Ok(holes)
}

/// The holes a restore keeps anonymous: from the runs the request named, or
/// sought; none for a block device.
fn holes_of(file: &File, page: u64) -> io::Result<Vec<Range<u64>>> {
    if is_block_device(file)? {
        return Ok(Vec::new());
    }
    let size = file_size(file)?;
    let holes = match restore_options::with(|o| o.named.memory_runs.clone()).flatten() {
        Some(runs) => holes_outside(&runs, size)?,
        None => seek_holes(file, size)?,
    };
    Ok(large_holes(holes, page))
}

fn mmap_fixed(host: *mut u8, length: u64, file: &File, offset: u64, flags: i32) -> io::Result<()> {
    // SAFETY: the window lies wholly inside a live private anonymous guest
    // RAM region nothing uses yet, so replacing it cannot clobber another
    // mapping; the descriptor stays valid for the call.
    let ret = unsafe {
        libc::mmap(
            host.cast(),
            length as usize,
            libc::PROT_READ | libc::PROT_WRITE,
            libc::MAP_PRIVATE | libc::MAP_FIXED | flags,
            file.as_raw_fd(),
            offset as libc::off_t,
        )
    };
    if ret == libc::MAP_FAILED {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn advise(host: *mut u8, length: u64, advice: i32) -> io::Result<()> {
    // SAFETY: the range lies inside a live guest RAM mapping; madvise reads
    // no memory.
    let ret = unsafe { libc::madvise(host.cast(), length as usize, advice) };
    if ret != 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Maps the saved ranges of `file` over guest memory in pieces.
pub(crate) fn map(
    guest_memory: &GuestMemory,
    file: &File,
    saved: &MemoryRangeTable,
    thp: bool,
) -> Result<(), Error> {
    let Some(layers) = restore_options::with(|o| o.layers.take()).flatten() else {
        return map_over(guest_memory, file, saved, thp, &[], &[]);
    };
    let total: u64 = saved.ranges().iter().map(|r| r.length).sum();
    let runs: Vec<LayerRun> = layers
        .table
        .runs
        .iter()
        .map(|run| LayerRun {
            first: run.first,
            length: run.length,
            layer: match run.source {
                RunSource::Layer(k) => Some(k as usize - 1),
                RunSource::Zero => None,
            },
            offset: run.offset,
        })
        .collect();
    if let Some(run) = runs.iter().find(|r| r.end() > total) {
        return Err(Error::SnapshotMmap(io::Error::other(format!(
            "the run at {} ends past the memory file's {total} bytes",
            run.first
        ))));
    }
    map_over(guest_memory, file, saved, thp, &layers.files, &runs)?;
    restore_options::with(|o| o.layers_mapped = true);
    Ok(())
}

/// Maps the saved ranges of `file` over guest memory in pieces, with the
/// layers `layers` over the runs `runs`.
fn map_over(
    guest_memory: &GuestMemory,
    file: &File,
    saved: &MemoryRangeTable,
    thp: bool,
    layers: &[File],
    runs: &[LayerRun],
) -> Result<(), Error> {
    let page = get_page_size();
    let holes = holes_of(file, page).map_err(Error::SnapshotMmap)?;
    if holes.is_empty() && runs.is_empty() {
        return do_mmap_cow_saved_regions(guest_memory, file, saved, thp);
    }
    let mut file_offset = 0u64;
    let mut mappings = 0usize;
    for range in saved.ranges() {
        let region = guest_memory
            .find_region(GuestAddress(range.gpa))
            .ok_or_else(|| {
                Error::SnapshotMmap(io::Error::other("saved range outside guest memory"))
            })?;
        let reserve = region.flags() & libc::MAP_NORESERVE;
        let host = guest_memory
            .get_host_address(GuestAddress(range.gpa))
            .map_err(|e| Error::SnapshotMmap(io::Error::other(e)))?;
        for piece in plan(file_offset..file_offset + range.length, &holes, runs) {
            // SAFETY: the piece lies inside the saved range, which lies
            // inside the region `host` points into.
            let at = unsafe { host.add((piece.first - file_offset) as usize) };
            match piece.source {
                Source::Base => {
                    mmap_fixed(at, piece.length, file, piece.first, reserve)
                        .map_err(Error::SnapshotMmap)?;
                    mappings += 1;
                    if thp {
                        advise(at, piece.length, libc::MADV_HUGEPAGE)
                            .map_err(Error::SnapshotMmap)?;
                    }
                }
                Source::Layer { index, offset } => {
                    let layer = layers.get(index).ok_or_else(|| {
                        Error::SnapshotMmap(io::Error::other(format!("no layer {index}")))
                    })?;
                    mmap_fixed(at, piece.length, layer, offset, reserve)
                        .map_err(Error::SnapshotMmap)?;
                    mappings += 1;
                }
                Source::Anonymous => {
                    if !thp {
                        advise(at, piece.length, libc::MADV_NOHUGEPAGE)
                            .map_err(Error::SnapshotMmap)?;
                    }
                }
            }
        }
        file_offset += range.length;
    }
    info!(
        "Restore (mode=copyonwrite): {mappings} mappings, {} holes kept anonymous, {} runs",
        holes.len(),
        runs.len()
    );
    Ok(())
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    const M: u64 = 1 << 20;

    #[test]
    fn a_range_with_no_hole_is_one_base_piece() {
        assert_eq!(
            plan(0..8 * M, &[], &[]),
            vec![Piece {
                first: 0,
                length: 8 * M,
                source: Source::Base
            }]
        );
    }

    #[test]
    fn holes_split_the_base_and_runs_win_over_holes() {
        let holes = [2 * M..6 * M];
        let runs = [
            LayerRun {
                first: 5 * M,
                length: 2 * M,
                layer: Some(0),
                offset: 4096,
            },
            LayerRun {
                first: 7 * M,
                length: M,
                layer: None,
                offset: 0,
            },
        ];
        assert_eq!(
            plan(M..9 * M, &holes, &runs),
            vec![
                Piece {
                    first: M,
                    length: M,
                    source: Source::Base
                },
                Piece {
                    first: 2 * M,
                    length: 3 * M,
                    source: Source::Anonymous
                },
                Piece {
                    first: 5 * M,
                    length: 2 * M,
                    source: Source::Layer {
                        index: 0,
                        offset: 4096
                    }
                },
                Piece {
                    first: 7 * M,
                    length: M,
                    source: Source::Anonymous
                },
                Piece {
                    first: 8 * M,
                    length: M,
                    source: Source::Base
                },
            ]
        );
    }

    #[test]
    fn a_run_cut_by_its_range_maps_from_its_offset_there() {
        let runs = [LayerRun {
            first: 0,
            length: 4 * M,
            layer: Some(1),
            offset: 64 * M,
        }];
        assert_eq!(
            plan(3 * M..5 * M, &[], &runs),
            vec![
                Piece {
                    first: 3 * M,
                    length: M,
                    source: Source::Layer {
                        index: 1,
                        offset: 67 * M
                    }
                },
                Piece {
                    first: 4 * M,
                    length: M,
                    source: Source::Base
                },
            ]
        );
    }

    #[test]
    fn small_holes_stay_and_large_ones_are_kept_by_size() {
        let page = 4096;
        let holes = (0..300u64).map(|i| {
            let start = i * 16 * M + 1;
            start..start + 2 * M + i * page
        });
        let kept = large_holes(holes, page);
        assert_eq!(kept.len(), MAX_HOLES);
        // The 44 smallest went; the first rounded inward fell under 2 MiB.
        assert_eq!(kept[0].start, 44 * 16 * M + page);
        assert!(kept.windows(2).all(|w| w[0].end <= w[1].start));
    }

    #[test]
    fn runs_are_checked_and_give_the_holes() {
        let size = 16 * M;
        assert_eq!(
            holes_outside(&[[M, M], [4 * M, 2 * M]], size).unwrap(),
            vec![0..M, 2 * M..4 * M, 6 * M..size]
        );
        assert_eq!(holes_outside(&[], size).unwrap(), vec![0..size]);
        holes_outside(&[[0, 0]], size).unwrap_err();
        holes_outside(&[[2 * M, M], [M, M]], size).unwrap_err();
        holes_outside(&[[15 * M, 2 * M]], size).unwrap_err();
    }

    #[test]
    fn a_sparse_file_is_sought() {
        use std::io::{Seek, SeekFrom, Write};
        let mut file = tempfile::tempfile().unwrap();
        file.set_len(16 * M).unwrap();
        file.seek(SeekFrom::Start(4 * M)).unwrap();
        file.write_all(&vec![1u8; M as usize]).unwrap();
        let holes = seek_holes(&file, 16 * M).unwrap();
        // A filesystem may report the file all data; one that has holes
        // reports these.
        if !holes.is_empty() {
            assert_eq!(holes, vec![0..4 * M, 5 * M..16 * M]);
        }
        assert_eq!(file_size(&file).unwrap(), 16 * M);
    }

    /// The `VmFlags` of the mapping that holds `address`.
    fn vm_flags(address: usize) -> Vec<String> {
        let smaps = std::fs::read_to_string("/proc/self/smaps").unwrap();
        let mut inside = false;
        for line in smaps.lines() {
            let (first, rest) = line.split_once(' ').unwrap_or((line, ""));
            if let Some((start, end)) = first.split_once('-') {
                let bound = |hex| usize::from_str_radix(hex, 16).unwrap();
                inside = (bound(start)..bound(end)).contains(&address);
            } else if inside && first == "VmFlags:" {
                return rest.split_whitespace().map(str::to_owned).collect();
            }
        }
        panic!("no mapping holds {address:#x}");
    }

    #[test]
    fn holes_take_no_huge_page_unless_the_vm_asked_for_them() {
        use std::os::unix::fs::FileExt;

        use vm_migration::protocol::MemoryRange;
        let file = tempfile::tempfile().unwrap();
        file.set_len(16 * M).unwrap();
        file.write_all_at(&vec![1u8; 4 * M as usize], 8 * M)
            .unwrap();
        if seek_holes(&file, 16 * M).unwrap().is_empty() {
            // A filesystem that reports the file all data leaves no hole.
            return;
        }
        let mut saved = MemoryRangeTable::default();
        saved.push(MemoryRange {
            gpa: 0,
            length: 16 * M,
        });
        for thp in [false, true] {
            let memory = GuestMemory::from_ranges(&[(GuestAddress(0), 16 * M as usize)]).unwrap();
            map_over(&memory, &file, &saved, thp, &[], &[]).unwrap();
            let has = |at: u64, flag: &str| {
                let host = memory.get_host_address(GuestAddress(at)).unwrap();
                vm_flags(host as usize).iter().any(|one| one == flag)
            };
            assert_eq!((has(M, "nh"), has(13 * M, "nh")), (!thp, !thp));
            assert_eq!((has(9 * M, "hg"), has(9 * M, "nh")), (thp, false));
        }
    }
}
