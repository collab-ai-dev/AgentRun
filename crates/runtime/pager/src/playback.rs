//! Playback: the plan of pages a restore fetches behind its guest, and its windows.

use std::ops::Range;

use agentrun_artifact_format::{PAGE_SIZE, PageRun};

use crate::chain::{GenerationChain, PageSource};
use crate::fetch::PageFetch;

/// The budget's default: 1 GiB (`remote_memory.playback_budget_mib`; 0 means 1 GiB).
pub const DEFAULT_PLAYBACK_MIB: u64 = 1024;
/// The pages of one window the fault loop installs.
pub const WINDOW_PAGES: u64 = 256;

/// Which plan a restore plays back (`remote_memory.playback`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Playback {
    /// None.
    Off,
    /// The newest generation's own data runs.
    NewestGeneration,
    /// The manifest's prefetch list.
    Recorded,
    /// The prefetch list where it holds runs, else the newest generation's data runs (for a
    /// first checkpoint, its whole base).
    RecordedOrNewest,
}

/// The plan of a restore over `chain` (for a part device, the chain seen through the part's
/// generations, which clips the plan to the part), in plan order, cut at `budget_mib` (0 means
/// 1 GiB) with its last run truncated. A restore whose first reads are recorded, and a pager
/// that replaces another, play back nothing.
pub fn playback_plan(
    mode: Playback,
    chain: &GenerationChain,
    prefetch: &[PageRun],
    budget_mib: u64,
    plays_back: bool,
) -> Vec<Range<u64>> {
    if !plays_back {
        return Vec::new();
    }
    cut(
        chosen(mode, chain, prefetch)
            .into_iter()
            .flat_map(|run| clip(chain, run, true)),
        budget_pages(budget_mib),
    )
}

/// The plan of the device below the part `part`, over `chain`, the generations below it: without
/// the pages that the part owns, which its guests take from the part's own device, and cut at what
/// the part's plan leaves of the budget.
pub fn playback_plan_below(
    mode: Playback,
    chain: &GenerationChain,
    part: &GenerationChain,
    prefetch: &[PageRun],
    budget_mib: u64,
) -> Vec<Range<u64>> {
    let above = playback_plan(mode, part, prefetch, budget_mib, true);
    let above: u64 = above.iter().map(|run| run.end - run.start).sum();
    cut(
        chosen(mode, chain, prefetch)
            .into_iter()
            .flat_map(|run| clip(part, run, false))
            .flat_map(|run| clip(chain, run, true)),
        budget_pages(budget_mib).saturating_sub(above),
    )
}

/// The runs that `mode` names of `chain`, in plan order.
fn chosen(mode: Playback, chain: &GenerationChain, prefetch: &[PageRun]) -> Vec<Range<u64>> {
    let recorded = || -> Vec<Range<u64>> {
        prefetch
            .iter()
            .map(|r| r.first_page..r.first_page.saturating_add(r.pages).min(chain.pages()))
            .filter(|r| !r.is_empty())
            .collect()
    };
    match mode {
        Playback::Off => Vec::new(),
        Playback::NewestGeneration => chain.newest_data_runs(),
        Playback::Recorded => recorded(),
        Playback::RecordedOrNewest => {
            let runs = recorded();
            if runs.is_empty() {
                chain.newest_data_runs()
            } else {
                runs
            }
        }
    }
}

/// The pages of a budget of `mib` (0 means the default).
fn budget_pages(mib: u64) -> u64 {
    let mib = if mib == 0 { DEFAULT_PLAYBACK_MIB } else { mib };
    mib.saturating_mul(1 << 20) / PAGE_SIZE
}

/// The first `left` pages of `runs`, the last run truncated.
fn cut(runs: impl Iterator<Item = Range<u64>>, mut left: u64) -> Vec<Range<u64>> {
    let mut plan = Vec::new();
    for run in runs {
        if left == 0 {
            break;
        }
        let take = (run.end - run.start).min(left);
        plan.push(run.start..run.start + take);
        left -= take;
    }
    plan
}

/// Where the data of `plan`'s pages lies, in plan order: for each run of pages one generation
/// holds as data, the generation and the range of its data object that holds them (whole frames
/// of a ZFile), from `fetch_of`, each generation's reader. Pages that read as zero, that no
/// generation owns, or whose generation has no reader lie nowhere.
pub fn plan_extents<'a>(
    chain: &GenerationChain,
    fetch_of: impl Fn(usize) -> Option<&'a PageFetch>,
    plan: &[Range<u64>],
) -> Vec<(usize, Range<u64>)> {
    let mut out: Vec<(usize, Range<u64>)> = Vec::new();
    for run in plan {
        let mut page = run.start;
        while page < run.end.min(chain.pages()) {
            let (source, n) = chain.run_from(page, run.end - page);
            if let PageSource::Data {
                generation,
                data_page,
            } = source
                && let Some(range) =
                    fetch_of(generation).and_then(|fetch| fetch.object_range(data_page, n))
            {
                match out.last_mut() {
                    Some((last, prior))
                        if *last == generation
                            && range.start <= prior.end
                            && prior.start <= range.end =>
                    {
                        prior.start = prior.start.min(range.start);
                        prior.end = prior.end.max(range.end);
                    }
                    _ => out.push((generation, range)),
                }
            }
            page += n;
        }
    }
    out
}

/// The pages of `run` that the chain's generations own, or those that they do not.
fn clip(chain: &GenerationChain, run: Range<u64>, owned: bool) -> Vec<Range<u64>> {
    let mut out: Vec<Range<u64>> = Vec::new();
    let mut page = run.start;
    while page < run.end {
        let (source, n) = chain.run_from(page, run.end - page);
        if (source != PageSource::Unowned) == owned {
            match out.last_mut() {
                Some(last) if last.end == page => last.end = page + n,
                _ => out.push(page..page + n),
            }
        }
        page += n;
    }
    out
}

/// The plan's windows of at most [`WINDOW_PAGES`] pages, in plan order.
pub fn windows(plan: &[Range<u64>]) -> Vec<Range<u64>> {
    let mut out = Vec::new();
    for run in plan {
        let mut page = run.start;
        while page < run.end {
            let end = (page + WINDOW_PAGES).min(run.end);
            out.push(page..end);
            page = end;
        }
    }
    out
}

#[cfg(test)]
#[path = "playback.test.rs"]
mod tests;
