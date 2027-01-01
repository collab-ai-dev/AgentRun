// Copyright 2026 AgentRun authors.
// SPDX-License-Identifier: Apache-2.0

//! Guest memory restored from a snapshot file, mapped in pieces.
//!
//! A first write to a hole of a memory file mapped privately reads a page of zeros into the page
//! cache and copies it, so every restore was charged up to its holes' size in pages of zeros. The
//! load reserves each region of the guest's memory, then maps in place (`MAP_FIXED`) each piece of
//! the file between its holes, and each hole as private anonymous memory advised
//! `MADV_NOHUGEPAGE`: a guest's first write there takes one anonymous page, and the page cache
//! keeps no page of zeros. No mapping of the file is split, so each piece takes the file's
//! `i_mmap_rwsem` once.
//!
//! A load that took read advice ([`super::read_advice`]) advises each range it maps from a file.
//!
//! A load may also map memory layers ([`super::layers`]): each layer run of their run table maps
//! from its layer, and each zero run as anonymous memory, in place of the file's own pieces and
//! holes.
//!
//! A load may name the data runs of its memory file (`mem_runs`: byte offset and length, in order,
//! apart); outside them the file is holes, and the VMM seeks nothing. Otherwise the holes are sought
//! with `lseek(SEEK_DATA)` and `lseek(SEEK_HOLE)` over each region's range of the file (`ENXIO`:
//! the rest is a hole); a block device has no hole and is not sought. Holes are
//! rounded inward to pages, and those of at least 2 MiB are kept, at most 256, the largest first: a
//! remapped hole costs up to two mappings.

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::sync::Arc;

use vm_memory::FileOffset;
use vm_memory::mmap::{MmapRegionBuilder, NewBitmap};

use super::{AtomicBitmap, GuestAddress, GuestRegionMmap, MemoryError, RawGuestRegionMmap};
use crate::arch::host_page_size;
use crate::utils::file_size::{backing_size, is_block_device};
use crate::utils::u64_to_usize;

/// The smallest hole mapped as anonymous memory.
pub const MIN_HOLE: u64 = 2 << 20;
/// The most holes mapped as anonymous memory.
pub const MAX_HOLES: usize = 256;

/// Where a piece of guest memory is mapped from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PieceSource {
    /// The memory file, at the piece's own offset.
    Base,
    /// Private anonymous memory: a hole of the file, or a zero run of a layer.
    Anonymous,
    /// Layer `index` of a run table (counted from 0), from byte `offset` of its descriptor.
    Layer {
        /// The layer, counted from 0.
        index: usize,
        /// The byte of the layer the piece's first byte maps from.
        offset: u64,
    },
}

/// A piece of the memory file, by byte offset and length.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Piece {
    /// The piece's first byte in the memory file.
    pub start: u64,
    /// The piece's length.
    pub len: u64,
    /// Where it is mapped from.
    pub source: PieceSource,
}

/// The holes of the file within each of `ranges` (byte offset, length), by seeking.
pub fn seek_holes(file: &File, ranges: &[(u64, u64)]) -> io::Result<Vec<(u64, u64)>> {
    let fd = file.as_raw_fd();
    let seek = |offset: u64, whence: libc::c_int| -> io::Result<Option<u64>> {
        let offset = libc::off_t::try_from(offset)
            .map_err(|_| io::Error::from_raw_os_error(libc::EOVERFLOW))?;
        // SAFETY: lseek on a descriptor the caller owns.
        let ret = unsafe { libc::lseek(fd, offset, whence) };
        if ret < 0 {
            let err = io::Error::last_os_error();
            return if err.raw_os_error() == Some(libc::ENXIO) {
                Ok(None)
            } else {
                Err(err)
            };
        }
        Ok(Some(u64::try_from(ret).unwrap_or(0)))
    };
    let mut holes = Vec::new();
    for &(start, len) in ranges {
        let end = start + len;
        let mut at = start;
        while at < end {
            let data = seek(at, libc::SEEK_DATA)?.unwrap_or(end).min(end);
            if data > at {
                holes.push((at, data - at));
            }
            if data >= end {
                break;
            }
            at = seek(data, libc::SEEK_HOLE)?.unwrap_or(end).min(end);
        }
    }
    Ok(holes)
}

/// The holes of a file of `file_size` bytes whose data is `runs` (byte offset and length), within
/// `[0, end)`. Each run must have a non-zero length, start at or after the end of the run before
/// it, and end within the file.
pub fn holes_of_runs(
    runs: &[[u64; 2]],
    file_size: u64,
    end: u64,
) -> Result<Vec<(u64, u64)>, MemoryError> {
    let refuse = |i: usize, reason: &str| MemoryError::DataRuns(format!("run {i}: {reason}"));
    let mut holes = Vec::new();
    let mut at = 0u64;
    for (i, &[start, len]) in runs.iter().enumerate() {
        if len == 0 {
            return Err(refuse(i, "empty"));
        }
        if start < at {
            return Err(refuse(i, "out of order or overlapping"));
        }
        let run_end = start
            .checked_add(len)
            .filter(|&e| e <= file_size)
            .ok_or_else(|| refuse(i, "ends past the file"))?;
        if start > at && at < end {
            holes.push((at, start.min(end) - at));
        }
        at = run_end;
    }
    if at < end {
        holes.push((at, end - at));
    }
    Ok(holes)
}

/// The holes mapped as anonymous memory: each of `holes` cut at the regions' bounds and rounded
/// inward to pages, those of at least 2 MiB, at most 256, the largest first; sorted by offset.
pub fn select_holes(holes: &[(u64, u64)], ranges: &[(u64, u64)], page: u64) -> Vec<(u64, u64)> {
    let mut kept: Vec<(u64, u64)> = Vec::new();
    for &(start, len) in holes {
        let end = start.saturating_add(len);
        for &(region, region_len) in ranges {
            let (from, to) = (start.max(region), end.min(region + region_len));
            if from >= to {
                continue;
            }
            let (from, to) = (from.next_multiple_of(page), to - to % page);
            if to > from && to - from >= MIN_HOLE {
                kept.push((from, to - from));
            }
        }
    }
    kept.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    kept.truncate(MAX_HOLES);
    kept.sort_by_key(|hole| hole.0);
    kept
}

/// The pieces of the region at `start` of the file, `len` bytes long: each run of `runs` (sorted,
/// apart) from its layer or as anonymous zero, and between them the file's own pieces with
/// `holes` (sorted, apart) mapped as anonymous memory.
pub fn region_pieces(
    start: u64,
    len: u64,
    holes: &[(u64, u64)],
    runs: &[agentrun_cow::Run],
) -> Vec<Piece> {
    let end = start + len;
    let mut pieces: Vec<Piece> = Vec::new();
    let mut push = |piece: Piece| {
        if let Some(last) = pieces.last_mut()
            && last.start + last.len == piece.start
            && match (last.source, piece.source) {
                (PieceSource::Anonymous, PieceSource::Anonymous) => true,
                (
                    PieceSource::Layer { index, offset },
                    PieceSource::Layer {
                        index: next,
                        offset: next_offset,
                    },
                ) => index == next && offset + last.len == next_offset,
                _ => false,
            }
        {
            last.len += piece.len;
        } else {
            pieces.push(piece);
        }
    };
    let first = runs.partition_point(|run| run.end() <= start);
    let mut at = start;
    for run in runs[first..].iter().take_while(|run| run.first < end) {
        let from = run.first.max(start);
        let to = run.end().min(end);
        if from > at {
            base_pieces(at, from - at, holes)
                .into_iter()
                .for_each(&mut push);
        }
        push(Piece {
            start: from,
            len: to - from,
            source: match run.source {
                agentrun_cow::RunSource::Zero => PieceSource::Anonymous,
                agentrun_cow::RunSource::Layer(k) => PieceSource::Layer {
                    index: k as usize - 1,
                    offset: run.offset + (from - run.first),
                },
            },
        });
        at = to;
    }
    if at < end {
        base_pieces(at, end - at, holes)
            .into_iter()
            .for_each(&mut push);
    }
    pieces
}

/// The pieces of the file's own range at `start`, `len` bytes long, with `holes` (sorted, apart)
/// mapped as anonymous memory.
fn base_pieces(start: u64, len: u64, holes: &[(u64, u64)]) -> Vec<Piece> {
    let end = start + len;
    let mut pieces = Vec::new();
    let mut at = start;
    for &(hole, hole_len) in holes {
        let (from, to) = (hole.max(start), (hole + hole_len).min(end));
        if from >= to {
            continue;
        }
        if from > at {
            pieces.push(Piece {
                start: at,
                len: from - at,
                source: PieceSource::Base,
            });
        }
        pieces.push(Piece {
            start: from,
            len: to - from,
            source: PieceSource::Anonymous,
        });
        at = to;
    }
    if at < end {
        pieces.push(Piece {
            start: at,
            len: end - at,
            source: PieceSource::Base,
        });
    }
    pieces
}

fn mmap_fixed(
    addr: usize,
    len: u64,
    flags: libc::c_int,
    fd: libc::c_int,
    offset: u64,
) -> Result<(), MemoryError> {
    let offset = libc::off_t::try_from(offset).map_err(|_| MemoryError::OffsetTooLarge)?;
    // SAFETY: the range lies within a reservation of the caller's, which this mapping replaces in
    // place.
    let ret = unsafe {
        libc::mmap(
            addr as *mut libc::c_void,
            u64_to_usize(len),
            libc::PROT_READ | libc::PROT_WRITE,
            flags | libc::MAP_FIXED | libc::MAP_NORESERVE,
            fd,
            offset,
        )
    };
    if ret == libc::MAP_FAILED {
        return Err(MemoryError::MmapRegionError(
            vm_memory::mmap::MmapRegionError::Mmap(io::Error::last_os_error()),
        ));
    }
    Ok(())
}

fn madvise(addr: usize, len: u64, advice: libc::c_int) -> Result<(), MemoryError> {
    // SAFETY: the range was just mapped.
    if unsafe { libc::madvise(addr as *mut libc::c_void, u64_to_usize(len), advice) } != 0 {
        return Err(MemoryError::Madvise(io::Error::last_os_error()));
    }
    Ok(())
}

/// Maps the region of `size` bytes at `guest_base` from `file` at `file_start`, in `pieces`.
#[allow(clippy::too_many_arguments)]
fn map_region(
    guest_base: GuestAddress,
    size: usize,
    file: &Arc<File>,
    file_start: u64,
    pieces: &[Piece],
    layers: &[File],
    track_dirty_pages: bool,
    madvise_flags: libc::c_int,
) -> Result<GuestRegionMmap, MemoryError> {
    let raw = RawGuestRegionMmap::allocate_protected(size, 0)?;
    let base = raw.mmap_address as usize;
    let flags = libc::MAP_NORESERVE | libc::MAP_PRIVATE;
    for piece in pieces {
        let addr = base + u64_to_usize(piece.start - file_start);
        match piece.source {
            PieceSource::Base => mmap_fixed(
                addr,
                piece.len,
                libc::MAP_PRIVATE,
                file.as_raw_fd(),
                piece.start,
            )?,
            PieceSource::Anonymous => mmap_fixed(
                addr,
                piece.len,
                libc::MAP_PRIVATE | libc::MAP_ANONYMOUS,
                -1,
                0,
            )?,
            PieceSource::Layer { index, offset } => {
                let layer = layers.get(index).ok_or(MemoryError::OffsetTooLarge)?;
                mmap_fixed(
                    addr,
                    piece.len,
                    libc::MAP_PRIVATE,
                    layer.as_raw_fd(),
                    offset,
                )?
            }
        }
    }
    madvise(base, size as u64, madvise_flags)?;
    let read_advice = super::read_advice::load_advice();
    for piece in pieces {
        let addr = base + u64_to_usize(piece.start - file_start);
        match (piece.source, read_advice) {
            (PieceSource::Anonymous, _) => madvise(addr, piece.len, libc::MADV_NOHUGEPAGE)?,
            // The advice a load takes covers each range it maps from a file.
            (_, Some(advice)) => madvise(addr, piece.len, advice.flag())?,
            (_, None) => {}
        }
    }

    let file_offset = FileOffset::from_arc(Arc::clone(file), file_start);
    let builder = MmapRegionBuilder::new_with_bitmap(
        size,
        track_dirty_pages.then(|| AtomicBitmap::with_len(size)),
    )
    .with_mmap_prot(libc::PROT_READ | libc::PROT_WRITE)
    .with_mmap_flags(flags)
    .with_file_offset(file_offset);
    // SAFETY: the reservation is mapped whole, readable and writable, with the flags given to the
    // builder, and outlives the region that owns it.
    let builder = unsafe { builder.with_raw_mmap_pointer(raw.mmap_address) };
    let mmap_region = builder.build().map_err(MemoryError::MmapRegionError)?;
    assert!(!mmap_region.owned());
    Ok(GuestRegionMmap {
        _region: raw,
        proxy: vm_memory::GuestRegionMmap::new(mmap_region, guest_base)
            .ok_or(MemoryError::VmMemoryError)?,
    })
}

/// The ranges of the memory file the regions take, one after another from offset 0.
fn file_ranges(regions: &[(GuestAddress, usize)]) -> Vec<(u64, u64)> {
    let mut at = 0u64;
    regions
        .iter()
        .map(|&(_, size)| {
            let range = (at, size as u64);
            at += size as u64;
            range
        })
        .collect()
}

/// Maps the guest memory of a snapshot file in pieces: each region reserved, then each piece of
/// the file between the holes in place and each hole as anonymous memory.
pub fn snapshot_file_in_pieces(
    file: File,
    regions: &[(GuestAddress, usize)],
    track_dirty_pages: bool,
    madvise_flags: libc::c_int,
    mem_runs: Option<&[[u64; 2]]>,
    layers: Option<&super::layers::MemoryLayers>,
) -> Result<Vec<GuestRegionMmap>, MemoryError> {
    let ranges = file_ranges(regions);
    let end = ranges.last().map_or(0, |(start, len)| start + len);
    if let Some(layers) = layers {
        layers
            .check(end)
            .map_err(|err| MemoryError::Layers(err.to_string()))?;
    }
    let (runs, layer_files) = layers.map_or((&[][..], &[][..]), |l| (l.runs(), &l.files[..]));
    let file_size = backing_size(&file).map_err(MemoryError::SeekError)?;
    if end > file_size {
        return Err(MemoryError::OffsetTooLarge);
    }
    let block_device = is_block_device(&file).map_err(MemoryError::SeekError)?;
    let holes = match mem_runs {
        // The runs are checked against the file whatever it is.
        Some(runs) => {
            let found = holes_of_runs(runs, file_size, end)?;
            if block_device {
                Vec::new()
            } else {
                select_holes(&found, &ranges, host_page_size() as u64)
            }
        }
        None if block_device => Vec::new(),
        None => {
            let found = seek_holes(&file, &ranges).map_err(MemoryError::SeekError)?;
            select_holes(&found, &ranges, host_page_size() as u64)
        }
    };
    let file = Arc::new(file);
    regions
        .iter()
        .zip(&ranges)
        .map(|(&(guest_base, size), &(start, len))| {
            map_region(
                guest_base,
                size,
                &file,
                start,
                &region_pieces(start, len, &holes, runs),
                layer_files,
                track_dirty_pages,
                madvise_flags,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::{Seek, SeekFrom, Write};

    use vm_memory::{Bytes, GuestMemoryRegion};
    use vmm_sys_util::tempfile::TempFile;

    use super::*;

    const MIB: u64 = 1 << 20;

    fn sparse_file(len: u64, data: &[(u64, u64)]) -> File {
        let mut file = TempFile::new().unwrap().into_file();
        file.set_len(len).unwrap();
        for &(at, n) in data {
            file.seek(SeekFrom::Start(at)).unwrap();
            file.write_all(&vec![0x5a; u64_to_usize(n)]).unwrap();
        }
        file
    }

    #[test]
    fn test_select_holes_rounds_and_bounds() {
        let page = 4096;
        // Rounded inward, cut at region bounds, small ones dropped.
        let holes = select_holes(
            &[(100, 3 * MIB), (5 * MIB, MIB), (7 * MIB, 4 * MIB)],
            &[(0, 8 * MIB), (8 * MIB, 8 * MIB)],
            page,
        );
        assert_eq!(holes, vec![(4096, 3 * MIB - 4096), (8 * MIB, 3 * MIB)]);
        // At most 256, the largest first, sorted by offset.
        let many: Vec<_> = (0..300u64)
            .map(|i| (i * 8 * MIB, 2 * MIB + i * 4096))
            .collect();
        let kept = select_holes(&many, &[(0, 300 * 8 * MIB)], page);
        assert_eq!(kept.len(), MAX_HOLES);
        assert_eq!(kept[0].0, 44 * 8 * MIB);
        assert!(kept.windows(2).all(|w| w[0].0 < w[1].0));
    }

    #[test]
    fn test_region_pieces() {
        let pieces = region_pieces(0, 16 * MIB, &[(2 * MIB, 2 * MIB), (12 * MIB, 4 * MIB)], &[]);
        assert_eq!(
            pieces,
            vec![
                Piece {
                    start: 0,
                    len: 2 * MIB,
                    source: PieceSource::Base
                },
                Piece {
                    start: 2 * MIB,
                    len: 2 * MIB,
                    source: PieceSource::Anonymous
                },
                Piece {
                    start: 4 * MIB,
                    len: 8 * MIB,
                    source: PieceSource::Base
                },
                Piece {
                    start: 12 * MIB,
                    len: 4 * MIB,
                    source: PieceSource::Anonymous
                },
            ]
        );
    }

    #[test]
    fn test_seek_holes() {
        let file = sparse_file(16 * MIB, &[(4 * MIB, 4096), (10 * MIB, 4096)]);
        let holes = seek_holes(&file, &[(0, 16 * MIB)]).unwrap();
        // A filesystem may round data out to its blocks; the holes surround the data.
        assert!(holes.first().unwrap().0 == 0);
        assert!(holes.iter().all(|&(s, l)| s + l <= 16 * MIB));
        assert!(!holes.iter().any(|&(s, l)| s <= 4 * MIB && 4 * MIB < s + l));
    }

    #[test]
    fn test_snapshot_file_in_pieces_reads_the_file_and_zeros() {
        let file = sparse_file(16 * MIB, &[(4 * MIB, 4096)]);
        let regions = [
            (GuestAddress(0), u64_to_usize(8 * MIB)),
            (GuestAddress(1 << 32), u64_to_usize(8 * MIB)),
        ];
        let mapped =
            snapshot_file_in_pieces(file, &regions, true, libc::MADV_NORMAL, None, None).unwrap();
        assert_eq!(mapped.len(), 2);
        let mut byte = [0u8; 1];
        mapped[0]
            .read_slice(&mut byte, vm_memory::MemoryRegionAddress(4 * MIB))
            .unwrap();
        assert_eq!(byte[0], 0x5a);
        mapped[1]
            .read_slice(&mut byte, vm_memory::MemoryRegionAddress(0))
            .unwrap();
        assert_eq!(byte[0], 0);
        // A write lands in the guest's private copy.
        mapped[1]
            .write_slice(&[7], vm_memory::MemoryRegionAddress(MIB))
            .unwrap();
        mapped[1]
            .read_slice(&mut byte, vm_memory::MemoryRegionAddress(MIB))
            .unwrap();
        assert_eq!(byte[0], 7);
        assert_eq!(mapped[1].start_addr(), GuestAddress(1 << 32));
        assert_eq!(mapped[1].file_offset().unwrap().start(), 8 * MIB);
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
    fn test_holes_take_no_huge_page() {
        let file = sparse_file(16 * MIB, &[(8 * MIB, 4 * MIB)]);
        let regions = [(GuestAddress(0), u64_to_usize(16 * MIB))];
        let runs = [[8 * MIB, 4 * MIB]];
        let mapped = snapshot_file_in_pieces(
            file,
            &regions,
            false,
            libc::MADV_HUGEPAGE,
            Some(&runs),
            None,
        )
        .unwrap();
        let has = |at: u64, flag: &str| {
            let host = mapped[0].as_ptr() as usize + u64_to_usize(at);
            vm_flags(host).iter().any(|one| one == flag)
        };
        for hole in [MIB, 13 * MIB] {
            assert!(has(hole, "nh") && !has(hole, "hg"), "the hole at {hole}");
        }
        assert!(has(9 * MIB, "hg") && !has(9 * MIB, "nh"));
    }

    #[test]
    fn test_snapshot_file_too_short() {
        let file = sparse_file(MIB, &[]);
        assert!(matches!(
            snapshot_file_in_pieces(
                file,
                &[(GuestAddress(0), u64_to_usize(2 * MIB))],
                false,
                0,
                None,
                None
            ),
            Err(MemoryError::OffsetTooLarge)
        ));
    }

    #[test]
    fn test_holes_of_runs() {
        assert_eq!(
            holes_of_runs(&[], 16 * MIB, 16 * MIB).unwrap(),
            vec![(0, 16 * MIB)]
        );
        assert_eq!(
            holes_of_runs(&[[MIB, MIB], [4 * MIB, 4096]], 16 * MIB, 16 * MIB).unwrap(),
            vec![
                (0, MIB),
                (2 * MIB, 2 * MIB),
                (4 * MIB + 4096, 12 * MIB - 4096)
            ]
        );
        // Adjacent runs leave no hole between them.
        assert_eq!(
            holes_of_runs(&[[0, MIB], [MIB, MIB]], 2 * MIB, 2 * MIB).unwrap(),
            vec![]
        );
        holes_of_runs(&[[0, 0]], MIB, MIB).unwrap_err();
        holes_of_runs(&[[MIB, 4096], [0, 4096]], 2 * MIB, 2 * MIB).unwrap_err();
        holes_of_runs(&[[0, 8192], [4096, 4096]], 2 * MIB, 2 * MIB).unwrap_err();
        holes_of_runs(&[[MIB, 2 * MIB]], 2 * MIB, 2 * MIB).unwrap_err();
        holes_of_runs(&[[u64::MAX, 2]], 2 * MIB, 2 * MIB).unwrap_err();
    }

    #[test]
    fn test_named_runs_seek_nothing() {
        // The file holds data everywhere, but the load says it is holes past its first MiB: the
        // VMM maps what the load names.
        let file = sparse_file(8 * MIB, &[(0, 8 * MIB)]);
        let mapped = snapshot_file_in_pieces(
            file,
            &[(GuestAddress(0), u64_to_usize(8 * MIB))],
            false,
            libc::MADV_NORMAL,
            Some(&[[0, MIB]]),
            None,
        )
        .unwrap();
        let mut byte = [0u8; 1];
        mapped[0]
            .read_slice(&mut byte, vm_memory::MemoryRegionAddress(0))
            .unwrap();
        assert_eq!(byte[0], 0x5a);
        mapped[0]
            .read_slice(&mut byte, vm_memory::MemoryRegionAddress(4 * MIB))
            .unwrap();
        assert_eq!(byte[0], 0);
    }

    #[test]
    fn test_region_pieces_with_runs() {
        use agentrun_cow::{Run, RunSource};
        let runs = [
            Run {
                first: 2 * MIB,
                length: MIB,
                source: RunSource::Layer(1),
                offset: 4096,
            },
            Run {
                first: 3 * MIB,
                length: MIB,
                source: RunSource::Layer(1),
                offset: 4096 + MIB,
            },
            Run {
                first: 5 * MIB,
                length: 4 * MIB,
                source: RunSource::Zero,
                offset: 0,
            },
            Run {
                first: 9 * MIB,
                length: MIB,
                source: RunSource::Layer(2),
                offset: 0,
            },
        ];
        // A hole under a run maps the run; a hole beside a zero run joins it.
        let pieces = region_pieces(
            0,
            16 * MIB,
            &[(4 * MIB, MIB), (6 * MIB, 2 * MIB), (12 * MIB, 4 * MIB)],
            &runs,
        );
        assert_eq!(
            pieces,
            vec![
                Piece {
                    start: 0,
                    len: 2 * MIB,
                    source: PieceSource::Base
                },
                Piece {
                    start: 2 * MIB,
                    len: 2 * MIB,
                    source: PieceSource::Layer {
                        index: 0,
                        offset: 4096
                    }
                },
                Piece {
                    start: 4 * MIB,
                    len: 5 * MIB,
                    source: PieceSource::Anonymous
                },
                Piece {
                    start: 9 * MIB,
                    len: MIB,
                    source: PieceSource::Layer {
                        index: 1,
                        offset: 0
                    }
                },
                Piece {
                    start: 10 * MIB,
                    len: 2 * MIB,
                    source: PieceSource::Base
                },
                Piece {
                    start: 12 * MIB,
                    len: 4 * MIB,
                    source: PieceSource::Anonymous
                },
            ]
        );
        // A region that starts inside a run maps the run from the right offset.
        let pieces = region_pieces(3 * MIB + 4096, MIB, &[], &runs);
        assert_eq!(
            pieces[0],
            Piece {
                start: 3 * MIB + 4096,
                len: MIB - 4096,
                source: PieceSource::Layer {
                    index: 0,
                    offset: 4096 + MIB + 4096
                }
            }
        );
    }

    #[test]
    fn test_layers_map_over_the_file() {
        use agentrun_cow::{Run, RunSource, RunTable};
        let base = sparse_file(8 * MIB, &[(0, 8 * MIB)]);
        let mut layer = TempFile::new().unwrap().into_file();
        layer.write_all(&vec![0x11; u64_to_usize(MIB)]).unwrap();
        let table = RunTable {
            layers: 1,
            file_size: 8 * MIB,
            runs: vec![
                Run {
                    first: MIB,
                    length: MIB,
                    source: RunSource::Layer(1),
                    offset: 0,
                },
                Run {
                    first: 4 * MIB,
                    length: MIB,
                    source: RunSource::Zero,
                    offset: 0,
                },
            ],
        };
        let layers = super::super::layers::MemoryLayers::from_lent(
            1,
            vec![super::super::layers::tests::table_file(&table), layer],
        )
        .unwrap();
        let mapped = snapshot_file_in_pieces(
            base,
            &[(GuestAddress(0), u64_to_usize(8 * MIB))],
            false,
            libc::MADV_NORMAL,
            None,
            Some(&layers),
        )
        .unwrap();
        let read = |at: u64| {
            let mut byte = [0u8; 1];
            mapped[0]
                .read_slice(&mut byte, vm_memory::MemoryRegionAddress(at))
                .unwrap();
            byte[0]
        };
        assert_eq!(read(0), 0x5a);
        assert_eq!(read(MIB + 17), 0x11);
        assert_eq!(read(4 * MIB), 0);
        assert_eq!(read(6 * MIB), 0x5a);
    }
}
