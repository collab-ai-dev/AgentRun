//! Restore mapping: the pieces a VMM maps in place over its reserved memory, from the run table
//! and the base's data runs; and the read advice a restore gives the kernel.

use std::ops::Range;

use agentrun_artifact_format::PAGE_SIZE;
use agentrun_cow::{RunSource, RunTable};

/// A hole of the base maps as anonymous memory from this size.
pub const ANONYMOUS_HOLE_MIN: u64 = 2 << 20;
/// At most this many holes, the largest, map as anonymous memory.
pub const MAX_ANONYMOUS_HOLES: usize = 256;
/// Data runs closer than this are joined: no smaller hole maps as anonymous memory.
pub const DATA_RUN_JOIN_GAP: u64 = 2 << 20;
/// A file with more data runs after the join is told none, and its VMM seeks its holes.
pub const MAX_DATA_RUNS: usize = 1024;
/// Restores of the driver unanswered at once from which memory reads a page at a time.
pub const BURST_RESTORES_AT: u32 = 10;
/// Unanswered restores mapping each of a memory's devices from which it reads a page at a time.
pub const DEVICE_BURST_AT: u32 = 64;

/// Joins `runs` (`(offset, length)`, in offset order and apart, as `SEEK_DATA` and `SEEK_HOLE`
/// found them) whose gap is under 2 MiB; a file with more than 1,024 joined runs is told none.
pub fn join_data_runs(runs: &[(u64, u64)]) -> Option<Vec<(u64, u64)>> {
    let mut joined: Vec<(u64, u64)> = Vec::new();
    for &(offset, length) in runs.iter().filter(|r| r.1 > 0) {
        match joined.last_mut() {
            Some((at, len)) if offset.saturating_sub(*at + *len) < DATA_RUN_JOIN_GAP => {
                *len = (offset + length).max(*at + *len) - *at;
            }
            _ => joined.push((offset, length)),
        }
    }
    (joined.len() <= MAX_DATA_RUNS).then_some(joined)
}

/// One piece a restore maps, in place, in image order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    /// `MAP_PRIVATE` of the base at the piece's own offset.
    Base { first: u64, length: u64 },
    /// `MAP_PRIVATE` of layer `layer` (newest first) at `offset`.
    Layer {
        first: u64,
        length: u64,
        layer: u32,
        offset: u64,
    },
    /// Private anonymous memory for a zero run, advised `MADV_NOHUGEPAGE`.
    Zero { first: u64, length: u64 },
    /// Private anonymous memory for a hole of the base, advised `MADV_NOHUGEPAGE`.
    Hole { first: u64, length: u64 },
}

impl Piece {
    /// The image bytes the piece covers.
    pub fn range(&self) -> Range<u64> {
        let (first, length) = match *self {
            Piece::Base { first, length }
            | Piece::Layer { first, length, .. }
            | Piece::Zero { first, length }
            | Piece::Hole { first, length } => (first, length),
        };
        first..first + length
    }

    /// Whether the piece is advised `MADV_NOHUGEPAGE`.
    pub fn no_huge_pages(&self) -> bool {
        matches!(self, Piece::Zero { .. } | Piece::Hole { .. })
    }
}

/// The pieces of a restore: each run of `table` as a layer or zero piece, and what no run
/// covers from the base, except the base's holes of at least 2 MiB (the 256 largest, given its
/// joined `data_runs`), which map as anonymous memory. No mapping of the base lies under a run;
/// `data_runs` of `None` maps every uncovered byte from the base (a device base, or a file told
/// no runs).
pub fn plan_mapping(table: &RunTable, data_runs: Option<&[(u64, u64)]>) -> Vec<Piece> {
    let size = table.file_size;
    let holes = data_runs.map_or_else(Vec::new, |runs| anonymous_holes(runs, size));
    let mut pieces = Vec::with_capacity(table.runs.len() * 2 + holes.len() + 1);
    let uncovered_base = |from: u64, to: u64, pieces: &mut Vec<Piece>| {
        let mut at = from;
        for hole in holes.iter().filter(|h| h.end > from && h.start < to) {
            let (lo, hi) = (hole.start.max(from), hole.end.min(to));
            if lo > at {
                pieces.push(Piece::Base {
                    first: at,
                    length: lo - at,
                });
            }
            pieces.push(Piece::Hole {
                first: lo,
                length: hi - lo,
            });
            at = hi;
        }
        if to > at {
            pieces.push(Piece::Base {
                first: at,
                length: to - at,
            });
        }
    };
    let mut at = 0;
    for run in &table.runs {
        uncovered_base(at, run.first, &mut pieces);
        pieces.push(match run.source {
            RunSource::Zero => Piece::Zero {
                first: run.first,
                length: run.length,
            },
            RunSource::Layer(layer) => Piece::Layer {
                first: run.first,
                length: run.length,
                layer,
                offset: run.offset,
            },
        });
        at = run.end();
    }
    uncovered_base(at, size, &mut pieces);
    pieces
}

/// The base's holes of at least 2 MiB, page-aligned inward, the 256 largest, in offset order.
fn anonymous_holes(runs: &[(u64, u64)], size: u64) -> Vec<Range<u64>> {
    let mut holes = Vec::new();
    let mut at = 0;
    for &(offset, length) in runs {
        holes.push(at..offset.min(size));
        at = (offset + length).min(size);
    }
    holes.push(at..size);
    let mut holes: Vec<Range<u64>> = holes
        .into_iter()
        .map(|h| h.start.div_ceil(PAGE_SIZE) * PAGE_SIZE..h.end / PAGE_SIZE * PAGE_SIZE)
        .filter(|h| h.end > h.start && h.end - h.start >= ANONYMOUS_HOLE_MIN)
        .collect();
    holes.sort_by_key(|h| std::cmp::Reverse(h.end - h.start));
    holes.truncate(MAX_ANONYMOUS_HOLES);
    holes.sort_by_key(|h| h.start);
    holes
}

/// How a file-backed memory has the kernel read its base.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileAdvice {
    /// `MADV_RANDOM`: while a burst of restores is unanswered.
    Random,
    /// `MADV_NORMAL`: after the burst.
    Normal,
}

/// The advice of a wholly local memory while `unanswered` restores of the driver are.
pub fn file_advice(unanswered: u32) -> FileAdvice {
    if unanswered >= BURST_RESTORES_AT {
        FileAdvice::Random
    } else {
        FileAdvice::Normal
    }
}

/// How a memory that devices serve reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceAdvice {
    /// A page at a time.
    PageAtATime,
    /// Around each fault, by the device's own read-ahead.
    ReadAround,
}

/// The advice of a memory served by devices: a page at a time where at least 10 restores of the
/// driver are unanswered and at least 64 unanswered restores map each of its devices.
pub fn device_advice(unanswered: u32, per_device: &[u32]) -> DeviceAdvice {
    if unanswered >= BURST_RESTORES_AT
        && !per_device.is_empty()
        && per_device.iter().all(|&n| n >= DEVICE_BURST_AT)
    {
        DeviceAdvice::PageAtATime
    } else {
        DeviceAdvice::ReadAround
    }
}

#[cfg(test)]
#[path = "mapping.test.rs"]
mod tests;
