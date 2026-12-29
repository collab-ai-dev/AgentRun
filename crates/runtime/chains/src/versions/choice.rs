//! Which run of a chain the next fold joins: a pure function of the chain's facts.

/// One file of the chain of the newest version of a disk, newest first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChainFile {
    /// Its name in the store.
    pub name: String,
    /// Its fold level: 0 for a sealed writer, one more than the highest of a fold's run.
    pub level: u8,
    /// Whether another chain joins the newest one here: another version, or the chain of the
    /// last upload, stands on this file.
    pub entered: bool,
    /// Whether the disk began with this file, as a clone of a version: a fold for garbage would
    /// copy the source's bytes into a private file and free nothing while the source lives.
    pub inherited: bool,
    /// The data blocks its map owns, in bytes. Not the blocks its file holds on the disk, which
    /// count the chunks allocated ahead, the map and the index too.
    pub held_bytes: u64,
    /// The blocks its map owns as zeros, in bytes: data under a newer zero is garbage.
    pub zero_bytes: u64,
}

/// The level of an imported file, which no fold by count takes in.
pub const IMPORTED_LEVEL: u8 = 100;

/// The most files that the newest chain of a disk keeps: the engine reads 31 and the writer, so
/// three takes fit while a fold is written.
pub const MOST_FILES: usize = 28;

/// What the choice is allowed to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoldLimits {
    /// Neighbours of one level that a fold for depth joins.
    pub fanin: usize,
    /// The most files the newest chain may have; the engine reads three more with the writer, so
    /// takes still fit while a fold is written.
    pub most_files: usize,
    /// Fold a run whose files hold more than this share, in percent, of their distinct blocks.
    pub garbage_percent: u32,
    /// Whether the files the disk began with may be folded for garbage: only where the store is
    /// over its space, and then before any version is dropped.
    pub inherited_too: bool,
}

impl Default for FoldLimits {
    fn default() -> Self {
        FoldLimits {
            fanin: 6,
            most_files: MOST_FILES,
            garbage_percent: 200,
            inherited_too: false,
        }
    }
}

/// Why a run is folded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoldWhy {
    /// The run holds more than its share of garbage.
    Garbage,
    /// The run is of neighbours of equal level: it keeps the chain shallow for the reader.
    Depth,
    /// The chain has more files than the engine may read.
    Count,
}

/// What to fold: a run of the chain, newest first, from `first` to `last` inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoldPick {
    /// Nothing to fold.
    None,
    /// This run, and why.
    Run {
        first: usize,
        last: usize,
        why: FoldWhy,
    },
}

/// The next fold of the chain `chain` (the newest version's, newest first), by the rules in
/// order: garbage, then depth, then the count of files.
///
/// `distinct` answers the distinct data blocks, in bytes, of the run from `first` to `last`, as
/// the maps of its files say them, or `None` where they cannot be read now. It is asked only for
/// a run that the sizes alone do not clear, so a chain with no garbage costs no read of a map.
pub fn choose_fold(
    chain: &[ChainFile],
    limits: FoldLimits,
    distinct: &mut dyn FnMut(usize, usize) -> Option<u64>,
) -> FoldPick {
    if let Some(run) = garbage_run(chain, limits, distinct) {
        return run;
    }
    if let Some(run) = depth_run(chain, limits) {
        return run;
    }
    count_run(chain, limits)
}

/// The first run, from the newest file down, that holds more than its share of garbage. A run
/// goes down over files that are not entered; the entered file it stopped at begins the next
/// run, as that run's newest file: a fold keeps the content of its newest name, so a version
/// that stands there reads on, while a version that stood inside the run would lose its files.
/// In a clone no run takes in a file the disk began with, unless the limits allow it.
fn garbage_run(
    chain: &[ChainFile],
    limits: FoldLimits,
    distinct: &mut dyn FnMut(usize, usize) -> Option<u64>,
) -> Option<FoldPick> {
    let mut first = 0;
    while first < chain.len() {
        if skipped(&chain[first], limits) {
            first += 1;
            continue;
        }
        let mut last = first;
        while last + 1 < chain.len()
            && !chain[last + 1].entered
            && !skipped(&chain[last + 1], limits)
        {
            last += 1;
        }
        if last > first {
            let run = &chain[first..=last];
            let held: u64 = run.iter().map(|file| file.held_bytes).sum();
            if over(held, least_distinct(run), limits.garbage_percent)
                && distinct(first, last)
                    .is_some_and(|distinct| over(held, distinct, limits.garbage_percent))
            {
                return Some(FoldPick::Run {
                    first,
                    last,
                    why: FoldWhy::Garbage,
                });
            }
        }
        first = last + 1;
    }
    None
}

/// Whether the disk began with `file` and the limits leave such files alone.
fn skipped(file: &ChainFile, limits: FoldLimits) -> bool {
    file.inherited && !limits.inherited_too
}

/// What the distinct blocks of `run` are at least, from the sizes alone: the largest, over its
/// files, of the file's own data less the zeros of every newer file of the run. An owned zero
/// covers what is below it and adds to nothing, so a file under newer zeros may be all garbage.
fn least_distinct(run: &[ChainFile]) -> u64 {
    let mut zeros_above = 0u64;
    let mut least = 0u64;
    for file in run {
        least = least.max(file.held_bytes.saturating_sub(zeros_above));
        zeros_above += file.zero_bytes;
    }
    least
}

/// Whether `held` is more than `percent` of `distinct`. A run that holds no data has nothing to
/// give back; one that holds data of which nothing is distinct is garbage whole.
fn over(held: u64, distinct: u64, percent: u32) -> bool {
    held > 0 && u128::from(held) * 100 > u128::from(distinct) * u128::from(percent)
}

/// The first run of `fanin` or more neighbours of equal level, from the newest file. It ignores
/// which files another version entered: it is there for the reader, and it may leave the old
/// files to an old version.
fn depth_run(chain: &[ChainFile], limits: FoldLimits) -> Option<FoldPick> {
    let mut first = 0;
    while first < chain.len() {
        let level = chain[first].level;
        let mut last = first;
        while last + 1 < chain.len() && chain[last + 1].level == level {
            last += 1;
        }
        if last + 1 - first >= limits.fanin {
            return Some(FoldPick::Run {
                first,
                last,
                why: FoldWhy::Depth,
            });
        }
        first = last + 1;
    }
    None
}

/// A chain of more files than the engine reads: fold the oldest, from place `most_files` on. An
/// imported file at the bottom stays, and the run ends above it.
fn count_run(chain: &[ChainFile], limits: FoldLimits) -> FoldPick {
    if chain.len() <= limits.most_files {
        return FoldPick::None;
    }
    let mut first = limits.most_files - 1;
    let mut last = chain.len() - 1;
    if chain[last].level == IMPORTED_LEVEL {
        if last == 0 || first == 0 {
            return FoldPick::None;
        }
        last -= 1;
        first -= 1;
    }
    if last <= first {
        return FoldPick::None;
    }
    FoldPick::Run {
        first,
        last,
        why: FoldWhy::Count,
    }
}

#[cfg(test)]
#[path = "choice.test.rs"]
mod tests;
