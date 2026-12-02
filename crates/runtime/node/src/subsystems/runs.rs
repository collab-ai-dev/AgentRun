//! The run table of a memory layer chain: which piece of the restored memory file maps from
//! which sealed layer, and which is private anonymous zero; what no run covers maps the base.
//! And the run plan a seal makes, which keeps a chain's table within its run cap.
//!
//! The table is a function of the layers' maps, so every holder of the maps derives the same
//! one: a maximal range of pages one layer owns is one run from that layer where the layer
//! holds a page of data in it, and a zero run where it owns all of it as zero; zero runs apart
//! only by holes of the base are one zero run. Layers are numbered newest first, from 1.
//!
//! **The run plan** works on the whole chain below a writer: each page is the writer's, a lower
//! layer's, or the base's; the spans a restore would map count as runs. Merging a span with the
//! next makes the merged span the writer's, at the cost of the pages the writer does not own in
//! it (lower-layer pages and zeros, and the base's data and holes between them); two zero spans
//! over a gap without base data merge at no cost and stay a zero run. The cheapest merge goes
//! first (a lazy min-heap, one entry per span with a version stamp), while the count is above
//! the cap, then while the cheapest costs at most the join bound. The seal then copies into the
//! writer every lower page of its spans and marks the rest owned zero.

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::ops::Range;
use std::path::Path;

use agentrun_chains::DiskChain;
use agentrun_chains::index::maps;
use agentrun_cow::delta::{BLOCK, Ownership, OwnershipMap};
use agentrun_cow::{Run, RunSource, RunTable};

/// The fewest runs a cap allows: every memory up to 4 GiB.
pub const RUN_CAP_FLOOR: u64 = 1024;
/// The guest memory one run more of the cap stands for: 256 runs a GiB above 4 GiB.
pub const RUN_CAP_BYTES: u64 = 4 << 20;
/// The pages a merge below the cap may cost: a seal's join.
pub const JOIN_PAGES: u64 = 4;

/// The run cap of a memory of `bytes` bytes: `max(1024, bytes / 4 MiB)`.
pub fn run_cap(bytes: u64) -> u64 {
    (bytes / RUN_CAP_BYTES).max(RUN_CAP_FLOOR)
}

/// The newest owner of `block` among `maps` (newest first): the layer (from 1) and whether it
/// holds data there; none where every layer inherits (the base).
fn owner_of(maps: &[&OwnershipMap], block: u64) -> Option<(u32, bool)> {
    maps.iter()
        .enumerate()
        .find_map(|(k, map)| match map.get(block) {
            Some(Ownership::Inherit) | None => None,
            Some(ownership) => Some((
                u32::try_from(k + 1).unwrap_or(u32::MAX),
                ownership == Ownership::Data,
            )),
        })
}

/// The base's data as blocks, for counts over gaps.
struct BaseData<'a> {
    runs: &'a [Range<u64>],
}

impl BaseData<'_> {
    /// The data blocks of the base within `range`.
    fn within(&self, range: Range<u64>) -> u64 {
        if range.start >= range.end {
            return 0;
        }
        let first = self.runs.partition_point(|run| run.end <= range.start);
        self.runs[first..]
            .iter()
            .take_while(|run| run.start < range.end)
            .map(|run| run.end.min(range.end) - run.start.max(range.start))
            .sum()
    }

    /// Whether `block` holds data of the base.
    fn holds(&self, block: u64) -> bool {
        self.within(block..block + 1) == 1
    }
}

/// What a span maps from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// The layer at this position (1 is the newest, the writer in a plan).
    Layer(u32),
    /// Private anonymous zero.
    Zero,
}

/// A maximal range of pages a restore maps as one run.
#[derive(Clone, Copy, Debug)]
struct Span {
    start: u64,
    end: u64,
    kind: Kind,
}

/// The spans of the chain `maps` (newest first) over `blocks` blocks: zero runs that touch, or
/// are apart only by holes of the base (where `base` is known), are one.
fn spans_of(maps: &[&OwnershipMap], blocks: u64, base: Option<&BaseData<'_>>) -> Vec<Span> {
    let mut spans: Vec<Span> = Vec::new();
    let mut block = 0;
    while block < blocks {
        let Some((layer, data)) = owner_of(maps, block) else {
            block += 1;
            continue;
        };
        let mut any_data = data;
        let mut end = block + 1;
        while end < blocks {
            match owner_of(maps, end) {
                Some((next, data)) if next == layer => {
                    any_data |= data;
                    end += 1;
                }
                _ => break,
            }
        }
        let kind = if any_data {
            Kind::Layer(layer)
        } else {
            Kind::Zero
        };
        match spans.last_mut() {
            Some(last)
                if kind == Kind::Zero
                    && last.kind == Kind::Zero
                    && (last.end == block
                        || base.is_some_and(|base| base.within(last.end..block) == 0)) =>
            {
                last.end = end;
            }
            _ => spans.push(Span {
                start: block,
                end,
                kind,
            }),
        }
        block = end;
    }
    spans
}

/// Derives the run table of `maps` (newest first) over a memory file of `file_size` bytes,
/// each layer's runs mapping it at `payload_offsets[k - 1] + first`. Zero runs apart only by
/// holes of the base join where the base's data blocks `base` are known.
pub fn derive_over(
    maps: &[OwnershipMap],
    payload_offsets: &[u64],
    file_size: u64,
    base: Option<&[Range<u64>]>,
) -> RunTable {
    let blocks = file_size.div_ceil(BLOCK);
    let base = base.map(|runs| BaseData { runs });
    let refs: Vec<&OwnershipMap> = maps.iter().collect();
    let runs = spans_of(&refs, blocks, base.as_ref())
        .into_iter()
        .map(|span| {
            let first = span.start * BLOCK;
            let length = (span.end - span.start) * BLOCK;
            match span.kind {
                Kind::Zero => Run {
                    first,
                    length,
                    source: RunSource::Zero,
                    offset: 0,
                },
                Kind::Layer(layer) => {
                    let base = payload_offsets
                        .get(usize::try_from(layer - 1).unwrap_or(usize::MAX))
                        .copied()
                        .unwrap_or(0);
                    Run {
                        first,
                        length,
                        source: RunSource::Layer(layer),
                        offset: base + first,
                    }
                }
            }
        })
        .collect();
    RunTable {
        layers: u32::try_from(maps.len()).unwrap_or(u32::MAX),
        file_size,
        runs,
    }
}

/// Derives the run table of `maps` (newest first) with no knowledge of the base's holes.
pub fn derive(maps: &[OwnershipMap], payload_offsets: &[u64], file_size: u64) -> RunTable {
    derive_over(maps, payload_offsets, file_size, None)
}

/// The run table of the memory chain `head` heads in `dir`, over a base whose data blocks are
/// `base` where known, and the names of its layers newest first.
pub fn of_chain(
    dir: &Path,
    head: &str,
    base: Option<&[Range<u64>]>,
) -> agentrun_chains::Result<(RunTable, Vec<String>, DiskChain)> {
    let chain = DiskChain::from_head(dir, head)?;
    let layer_maps = maps(&chain)?;
    let offsets: Vec<u64> = chain
        .sealed()
        .iter()
        .map(|sealed| sealed.header.payload_offset())
        .collect();
    let names = chain.sealed().iter().map(|s| s.name.clone()).collect();
    let table = derive_over(&layer_maps, &offsets, chain.size(), base);
    Ok((table, names, chain))
}

/// What a seal writes into the writer before it seals: the blocks it copies from the chain
/// below (a lower layer's data or the base's), and the blocks it marks owned zero.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunPlan {
    /// Ranges of blocks to copy, in order.
    pub copy: Vec<Range<u64>>,
    /// Ranges of blocks to mark owned zero, in order.
    pub zero: Vec<Range<u64>>,
    /// The runs the chain's table counts once the plan is written.
    pub runs: u64,
}

/// A span of a plan: what it maps from, whether the writer owns it after the plan, and the
/// blocks in it the writer does not own yet.
#[derive(Clone, Copy, Debug)]
struct PlanSpan {
    start: u64,
    end: u64,
    kind: Kind,
    pending: u64,
    alive: bool,
    version: u64,
    prev: Option<usize>,
    next: Option<usize>,
}

/// Plans the runs of a seal of `writer` over the layers `below` (newest first) and a base
/// whose data blocks are `base`, so the chain's table holds at most `cap` runs, then makes each
/// merge that costs at most `join` pages.
pub fn plan(
    writer: &OwnershipMap,
    below: &[OwnershipMap],
    base: &[Range<u64>],
    blocks: u64,
    cap: u64,
    join: u64,
) -> RunPlan {
    let base = BaseData { runs: base };
    let mut maps: Vec<&OwnershipMap> = Vec::with_capacity(below.len() + 1);
    maps.push(writer);
    maps.extend(below.iter());
    let below: Vec<&OwnershipMap> = below.iter().collect();
    let writer_owns = |block: u64| !matches!(writer.get(block), Some(Ownership::Inherit) | None);
    let pending_in = |range: Range<u64>| range.filter(|block| !writer_owns(*block)).count();
    let mut spans: Vec<PlanSpan> = spans_of(&maps, blocks, Some(&base))
        .into_iter()
        .map(|span| PlanSpan {
            start: span.start,
            end: span.end,
            kind: span.kind,
            pending: match span.kind {
                Kind::Layer(1) => 0,
                _ => u64::try_from(pending_in(span.start..span.end)).unwrap_or(u64::MAX),
            },
            alive: true,
            version: 0,
            prev: None,
            next: None,
        })
        .collect();
    let count = spans.len();
    for (at, span) in spans.iter_mut().enumerate() {
        span.prev = at.checked_sub(1);
        span.next = (at + 1 < count).then_some(at + 1);
    }
    // The cost of merging span `left` with the next, and whether the merge stays a zero run.
    let cost = |spans: &[PlanSpan], left: usize| -> Option<(u64, bool)> {
        let a = spans.get(left)?;
        let b = spans.get(a.next?)?;
        let gap_data = base.within(a.end..b.start);
        if a.kind == Kind::Zero && b.kind == Kind::Zero && gap_data == 0 {
            return Some((0, true));
        }
        let gap = b.start - a.end;
        Some((gap + a.pending + b.pending, false))
    };
    let mut heap: BinaryHeap<Reverse<(u64, u64, usize, u64)>> = BinaryHeap::new();
    for left in 0..count {
        if let Some((cost, _)) = cost(&spans, left) {
            heap.push(Reverse((cost, spans[left].start, left, 0)));
        }
    }
    let mut runs = u64::try_from(count).unwrap_or(u64::MAX);
    while let Some(Reverse((paid, _, left, version))) = heap.pop() {
        let span = spans[left];
        if !span.alive || span.version != version || span.next.is_none() {
            continue;
        }
        if runs <= cap && paid > join {
            break;
        }
        let Some((paid_now, stays_zero)) = cost(&spans, left) else {
            continue;
        };
        let right = span.next.unwrap_or(left);
        let gap = spans[right].start - span.end;
        let merged_end = spans[right].end;
        let merged_next = spans[right].next;
        let pending = if stays_zero {
            span.pending + gap + spans[right].pending
        } else {
            0
        };
        debug_assert_eq!(paid_now, paid);
        spans[right].alive = false;
        let merged = &mut spans[left];
        merged.end = merged_end;
        merged.next = merged_next;
        merged.kind = if stays_zero {
            Kind::Zero
        } else {
            Kind::Layer(1)
        };
        merged.pending = pending;
        merged.version += 1;
        if let Some(next) = merged_next {
            spans[next].prev = Some(left);
        }
        runs -= 1;
        let mut touched = vec![left];
        if let Some(prev) = spans[left].prev {
            spans[prev].version += 1;
            touched.push(prev);
        }
        for at in touched {
            if let Some((cost, _)) = cost(&spans, at) {
                heap.push(Reverse((cost, spans[at].start, at, spans[at].version)));
            }
        }
    }
    // Fill the writer's spans: each block the writer does not own is copied where the chain
    // below holds data there, and marked owned zero otherwise.
    let mut planned = RunPlan {
        runs,
        ..RunPlan::default()
    };
    let push = |ranges: &mut Vec<Range<u64>>, block: u64| match ranges.last_mut() {
        Some(last) if last.end == block => last.end += 1,
        _ => ranges.push(block..block + 1),
    };
    for span in spans.iter().filter(|span| span.alive) {
        if span.kind != Kind::Layer(1) {
            continue;
        }
        for block in span.start..span.end {
            if writer_owns(block) {
                continue;
            }
            let data = match owner_of(&below, block) {
                Some((_, data)) => data,
                None => base.holds(block),
            };
            if data {
                push(&mut planned.copy, block);
            } else {
                push(&mut planned.zero, block);
            }
        }
    }
    planned
}

#[cfg(test)]
#[path = "runs.test.rs"]
mod tests;
