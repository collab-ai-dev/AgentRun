//! Playback: the plan of pages a restore fetches behind its guest, and its windows.

use std::ops::Range;

use agentrun_artifact_format::{PAGE_SIZE, PageRun};

use crate::chain::{GenerationChain, PageSource};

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
    let recorded = || -> Vec<Range<u64>> {
        prefetch
            .iter()
            .map(|r| r.first_page..r.first_page.saturating_add(r.pages).min(chain.pages()))
            .filter(|r| !r.is_empty())
            .collect()
    };
    let runs = match mode {
        Playback::Off => return Vec::new(),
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
    };
    let budget_mib = if budget_mib == 0 {
        DEFAULT_PLAYBACK_MIB
    } else {
        budget_mib
    };
    let mut left = budget_mib.saturating_mul(1 << 20) / PAGE_SIZE;
    let mut plan = Vec::new();
    for run in runs {
        for owned in clip(chain, run) {
            if left == 0 {
                return plan;
            }
            let take = (owned.end - owned.start).min(left);
            plan.push(owned.start..owned.start + take);
            left -= take;
        }
    }
    plan
}

/// The pages of `run` the chain's generations own.
fn clip(chain: &GenerationChain, run: Range<u64>) -> Vec<Range<u64>> {
    let mut out: Vec<Range<u64>> = Vec::new();
    let mut page = run.start;
    while page < run.end {
        let (source, n) = chain.run_from(page, run.end - page);
        if source != PageSource::Unowned {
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
