//! Folds: a capture keeps its hold within tiers of `fold_fanin` and within `hold_most` sealed
//! deltas by folding runs of deltas into one. A fold copies each block once from its newest
//! owner and writes the map that the folded files' maps make; it never rewrites a delta, it
//! writes a new file, in `merging/`, renamed into the hold under the name of the newest delta it
//! folds, so its child names it as before.

use std::fs::File;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};

use agentrun_cow::PositionalIo;
use agentrun_cow::delta::{BLOCK, DeltaHeader, MAP_PAGE, Ownership, OwnershipMap, PartKind};
use agentrun_cow::file::{create_delta, write_map_pages, write_seal_tail};
use snafu::{ResultExt, ensure};

use crate::chain::{DiskChain, read_exact};
use crate::error::{DeltaSnafu, FoldLeftSnafu, FormatSnafu, IoSnafu, RefusedSnafu, Result};
use crate::index::sealed_map;
use crate::names::temporary_name;
use crate::root::{make_read_only, remove_name, rename};
use crate::versions::IMPORTED_LEVEL;

/// The fan-in of a fold tier unless the node file names another (`local_cow.fold_fanin`).
pub const FOLD_FANIN: usize = 4;

/// The largest copy a fold makes at once: 1 MiB.
const COPY_BLOCKS: u64 = 256;

/// How far ahead of its copy a fold asks the disk for what it reads next: 8 MiB. A sealed file
/// is cold, since its writer went past the page cache, and small runs read one at a time leave
/// a disk idle most of the time.
const AHEAD_BLOCKS: u64 = 2048;

/// The bound a capture keeps its hold within.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoldPolicy {
    /// The run of deltas of one level a fold takes: at least 2.
    pub fanin: usize,
    /// The deepest hold: past it, the oldest deltas fold into one.
    pub hold_most: usize,
}

impl Default for FoldPolicy {
    fn default() -> Self {
        FoldPolicy {
            fanin: FOLD_FANIN,
            hold_most: crate::hold::HOLD_MOST,
        }
    }
}

/// The deltas one fold takes: positions in the chain, newest first, both included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FoldWindow {
    /// The newest folded delta's position.
    pub newest: usize,
    /// The oldest folded delta's position.
    pub oldest: usize,
}

impl FoldPolicy {
    /// The policy of `local_cow.fold_fanin` and `local_cow.hold_most`. A hold deeper than a
    /// restore lays out is refused, as is a fold of less than two deltas.
    pub fn new(fanin: usize, hold_most: usize) -> Result<Self> {
        ensure!(
            fanin >= 2 && (1..=crate::hold::LAY_OUT_MOST).contains(&hold_most),
            RefusedSnafu {
                reason: "a fold takes 2 deltas or more, and a hold keeps 1 to 30",
            }
        );
        Ok(FoldPolicy { fanin, hold_most })
    }

    /// The policy of a capture that a stopped guest waits for, whose deltas others may have
    /// already: every delta stays the file it is, and only a hold that no restore could lay out
    /// folds its oldest ones. The next capture folds what this one left.
    pub const STOP: FoldPolicy = FoldPolicy {
        fanin: usize::MAX,
        hold_most: crate::hold::LAY_OUT_MOST,
    };

    /// The folds a capture runs on a chain whose deltas have `levels` (newest first), in order,
    /// each window a position in the chain as the folds before it left it. A window is the whole
    /// first run of at least `fanin` deltas of the lowest level that has one, so one fold may
    /// cascade into the next level; past `hold_most`, the oldest deltas fold into one so that
    /// `hold_most` remain. An import at the bottom is the content of a whole disk: no fold takes
    /// it in, or a capture would copy all of it.
    pub fn plan(&self, levels: &[u8]) -> Vec<FoldWindow> {
        let fanin = self.fanin.max(2);
        let hold_most = self.hold_most.max(1);
        let mut levels = levels.to_vec();
        let mut windows = Vec::new();
        loop {
            let mut best: Option<(u8, usize, usize)> = None;
            let mut i = 0;
            while i < levels.len() {
                let mut j = i;
                while j + 1 < levels.len() && levels[j + 1] == levels[i] {
                    j += 1;
                }
                if j - i + 1 >= fanin && best.is_none_or(|(level, _, _)| levels[i] < level) {
                    best = Some((levels[i], i, j));
                }
                i = j + 1;
            }
            let Some((level, newest, oldest)) = best else {
                break;
            };
            windows.push(FoldWindow { newest, oldest });
            levels.splice(newest..=oldest, [folded_level(level)]);
        }
        // An import stays below the fold and is one of those that remain.
        let imported = usize::from(levels.last() == Some(&IMPORTED_LEVEL));
        if levels.len() > hold_most
            && let Some(newest) = (hold_most - 1).checked_sub(imported)
        {
            let oldest = levels.len() - 1 - imported;
            if newest < oldest {
                windows.push(FoldWindow { newest, oldest });
            }
        }
        windows
    }

    /// The most bytes that the folds of [`FoldPolicy::plan`] write for a chain whose deltas have
    /// these levels and hold these bytes on the disk, newest first: a fold holds at most what the
    /// deltas that it takes hold together, and a later fold may take it in again.
    pub fn bound(&self, deltas: &[(u8, u64)]) -> u64 {
        let (levels, mut bytes): (Vec<u8>, Vec<u64>) = deltas.iter().copied().unzip();
        let mut written = 0u64;
        for FoldWindow { newest, oldest } in self.plan(&levels) {
            let taken = bytes.iter().skip(newest).take(oldest - newest + 1);
            let fold = taken.fold(0u64, |sum, bytes| sum.saturating_add(*bytes));
            written = written.saturating_add(fold);
            bytes.splice(newest..=oldest, [fold]);
        }
        written
    }
}

/// The level of a fold whose highest delta has `highest`: one more, and never an import's unless
/// it took an import in.
fn folded_level(highest: u8) -> u8 {
    if highest >= IMPORTED_LEVEL {
        return IMPORTED_LEVEL;
    }
    (highest + 1).min(IMPORTED_LEVEL - 1)
}

/// A fold written and renamed into place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fold {
    /// Its name: the newest folded delta's.
    pub name: String,
    /// The names of the deltas it folds, newest first.
    pub folded: Vec<String>,
    /// Its position in the chain: the newest folded delta's.
    pub position: usize,
    /// Its level: one more than the highest level it folds.
    pub level: u8,
    /// Its file's inode.
    pub inode: u64,
    /// The blocks it copied.
    pub copied_blocks: u64,
}

/// How the folds of a capture are made: by what policy, and until when. A fold may take seconds,
/// and it saves space for a chain that lives on; once `left` says that nobody has a use for that,
/// it is given up and the chain stays as it is.
#[derive(Clone, Copy)]
pub struct Folding<'a> {
    /// The deltas that are folded.
    pub policy: FoldPolicy,
    /// Whether the folds are to be left. It is asked before each piece of a copy.
    pub left: &'a dyn Fn() -> bool,
}

impl From<FoldPolicy> for Folding<'_> {
    fn from(policy: FoldPolicy) -> Self {
        Folding {
            policy,
            left: &|| false,
        }
    }
}

impl std::fmt::Debug for Folding<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Folding")
            .field("policy", &self.policy)
            .finish_non_exhaustive()
    }
}

/// One folded delta, open for reads.
struct Source {
    path: PathBuf,
    file: File,
    header: DeltaHeader,
    map: OwnershipMap,
}

/// Folds the deltas of `window` of `chain` (walked in `dir`) into one: written in `merging`,
/// renamed into `dir` under the newest folded delta's name; the other folded names in `dir` go.
/// A fold that fails, or that `left` ends, removes its output at once and leaves `dir` as it was.
pub fn fold_window(
    merging: &Path,
    dir: &Path,
    chain: &DiskChain,
    window: FoldWindow,
    left: &dyn Fn() -> bool,
) -> Result<Fold> {
    let staged = stage_fold(merging, dir, chain, window, left)?;
    let to = dir.join(&staged.fold.name);
    let fold = staged.place(&to)?;
    for name in &fold.folded[1..] {
        remove_name(&dir.join(name))?;
    }
    Ok(fold)
}

/// Folds the deltas of `window` of `chain` (walked in `dir`) into one written apart, at `to`:
/// nothing in `dir` changes, so a fold of the layers a running VMM maps leaves every name it
/// was given. [`place_kept_fold`] later puts the fold in place of the deltas it folds.
///
/// The fold's write to the disk is begun here, where no lock is held. It is renamed over a file
/// later, under the locks that a cut waits for, and that rename would begin it otherwise.
pub fn fold_apart(
    merging: &Path,
    dir: &Path,
    chain: &DiskChain,
    window: FoldWindow,
    to: &Path,
) -> Result<Fold> {
    let staged = stage_fold(merging, dir, chain, window, &|| false)?;
    // A help and no promise: without it the rename does the same.
    if let Ok(file) = File::open(&staged.path) {
        let _ = agentrun_block_sys::begin_write_back(&file);
    }
    staged.place(to)
}

/// A fold written in `merging/`, read-only, not yet named.
struct StagedFold {
    path: PathBuf,
    fold: Fold,
}

impl StagedFold {
    /// Renames the fold to `to`; a failure removes it.
    fn place(self, to: &Path) -> Result<Fold> {
        if let Err(error) = rename(&self.path, to) {
            let _ = remove_name(&self.path);
            return Err(error);
        }
        Ok(self.fold)
    }
}

/// Writes the fold of `window` of `chain` (walked in `dir`) in `merging`, sealed and read-only.
fn stage_fold(
    merging: &Path,
    dir: &Path,
    chain: &DiskChain,
    window: FoldWindow,
    left: &dyn Fn() -> bool,
) -> Result<StagedFold> {
    let folded = chain
        .sealed()
        .get(window.newest..=window.oldest)
        .unwrap_or_default();
    ensure!(
        folded.len() >= 2,
        RefusedSnafu {
            reason: "a fold takes two deltas or more",
        }
    );
    let mut sources = Vec::with_capacity(folded.len());
    for delta in folded {
        let path = dir.join(&delta.name);
        ensure!(
            delta.header.part_kind == PartKind::Payload,
            RefusedSnafu {
                reason: "a fold takes no remote part's descriptor",
            }
        );
        let file = File::open(&path).context(IoSnafu {
            op: "open a folded delta",
            path: &path,
        })?;
        sources.push(Source {
            path: path.clone(),
            file,
            header: delta.header.clone(),
            map: sealed_map(&path)?,
        });
    }
    let (newest, oldest) = (&folded[0], &folded[folded.len() - 1]);
    let level = folded_level(folded.iter().map(|d| d.level()).max().unwrap_or(0));
    let header = DeltaHeader {
        size: oldest.header.size,
        sealed: false,
        parent_kind: oldest.header.parent_kind,
        parent_name: oldest.header.parent_name.clone(),
        flush_policy: newest.header.flush_policy,
        payload_cache: newest.header.payload_cache,
        level,
        part_kind: PartKind::Payload,
        allocate_ahead: newest.header.allocate_ahead,
        rebase: false,
        remote: None,
    };
    let staged = merging.join(temporary_name(&newest.name, "fold"));
    let result = write_fold(&staged, &header, &sources, left).and_then(|copied_blocks| {
        let inode = std::fs::metadata(&staged)
            .context(IoSnafu {
                op: "stat a fold",
                path: &staged,
            })?
            .ino();
        // A fold is a sealed delta: read-only, as every sealed writer is.
        make_read_only(&staged)?;
        Ok((inode, copied_blocks))
    });
    let (inode, copied_blocks) = match result {
        Ok(done) => done,
        Err(error) => {
            let _ = remove_name(&staged);
            return Err(error);
        }
    };
    crate::METRICS.folded(copied_blocks * BLOCK);
    Ok(StagedFold {
        path: staged,
        fold: Fold {
            name: newest.name.clone(),
            folded: folded.iter().map(|d| d.name.clone()).collect(),
            position: window.newest,
            level,
            inode,
            copied_blocks,
        },
    })
}

/// Puts a fold kept apart at `kept` in `dir` in place of the deltas it folds, newest first from
/// `head`: the fold is renamed onto `head`, then the other folded names and the indexes they
/// leave stale go. A kept fold that is not a fold of the chain `head` heads (its parent is no
/// delta below `head`, or no base of it) is removed. Answers whether a fold was placed.
///
/// A crash between the rename and the removals leaves names no chain walks; every sealed delta
/// is unchanged, so the fold stays valid while its file is kept.
pub fn place_kept_fold(dir: &Path, head: &str, kept: &Path) -> Result<bool> {
    if std::fs::symlink_metadata(kept).is_err() {
        return Ok(false);
    }
    let chain = DiskChain::from_head(dir, head)?;
    let fold = crate::chain::header_of(kept)?;
    let mut folded = Vec::new();
    let mut found = false;
    for delta in chain.sealed() {
        if delta.name == fold.parent_name {
            found = true;
            break;
        }
        folded.push(delta.name.clone());
    }
    let reaches_base = !found
        && chain
            .sealed()
            .last()
            .is_some_and(|oldest| oldest.header.parent_name == fold.parent_name);
    if folded.len() < 2 || !(found || reaches_base) || fold.size != chain.size() {
        remove_name(kept)?;
        return Ok(false);
    }
    rename(kept, &dir.join(head))?;
    for name in &folded[1..] {
        remove_name(&dir.join(name))?;
        remove_name(&dir.join(crate::names::index_name(name)))?;
    }
    remove_name(&dir.join(crate::names::index_name(head)))?;
    Ok(true)
}

/// Writes the fold of `sources` (newest first) at `path`: each map page after the runs it covers
/// are copied, then the map CRC table, then the sealed header. Returns the blocks copied.
fn write_fold(
    path: &Path,
    header: &DeltaHeader,
    sources: &[Source],
    left: &dyn Fn() -> bool,
) -> Result<u64> {
    let file = create_delta(path, header).context(DeltaSnafu)?;
    let io = PositionalIo::new(file.try_clone().context(IoSnafu {
        op: "duplicate a descriptor",
        path,
    })?);
    let layout = header.layout();
    let mut merged = OwnershipMap::new(header.size).context(FormatSnafu)?;
    let mut buffer = vec![0u8; (COPY_BLOCKS * BLOCK) as usize];
    let mut copied = 0;
    let mut runs: Vec<Run> = Vec::new();
    for page in 0..layout.map_pages() {
        let first = page * MAP_PAGE;
        let end = (first + MAP_PAGE).min(layout.blocks);
        // Most files of a run own nothing in most pages: only the others are asked for a block.
        let owning: Vec<(usize, &OwnershipMap)> = (sources.iter().enumerate())
            .filter(|(_, source)| !source.map.page_is_inherit(page))
            .map(|(k, source)| (k, &source.map))
            .collect();
        // A page every folded delta inherits whole owns nothing in the fold.
        if owning.is_empty() {
            continue;
        }
        // The newest owner of each block, and the runs of data to copy from one source.
        runs.clear();
        let mut run: Option<Run> = None;
        for block in first..=end {
            let owner = (block < end)
                .then(|| {
                    owning.iter().find_map(|(k, map)| match map.get(block) {
                        Some(Ownership::Inherit) | None => None,
                        Some(ownership) => Some((*k, ownership)),
                    })
                })
                .flatten();
            if let Some((_, ownership)) = owner {
                merged.set(block, ownership).context(FormatSnafu)?;
            }
            let data = match owner {
                Some((k, Ownership::Data)) => Some(k),
                _ => None,
            };
            if let (Some(run), Some(source)) = (run.as_mut(), data)
                && run.source == source
                && run.blocks < COPY_BLOCKS
            {
                run.blocks += 1;
                continue;
            }
            runs.extend(run.take());
            run = data.map(|source| Run {
                source,
                start: block,
                blocks: 1,
            });
        }
        let mut announced = 0;
        let mut ahead = 0;
        for (at, run) in runs.iter().enumerate() {
            while let Some(next) = runs.get(announced)
                && (announced <= at || ahead < AHEAD_BLOCKS)
            {
                announce(&sources[next.source], next);
                ahead += next.blocks;
                announced += 1;
            }
            ensure!(!left(), FoldLeftSnafu);
            copy_run(&sources[run.source], &io, path, &layout, run, &mut buffer)?;
            ahead -= run.blocks;
            copied += run.blocks;
        }
        if !merged.page_is_inherit(page) {
            write_map_pages(&io, &layout, [page], |p, out| {
                if let Some(bytes) = merged.page(p) {
                    out.copy_from_slice(bytes);
                }
            })
            .context(DeltaSnafu)?;
        }
    }
    write_seal_tail(&io, header, &merged.encode_crc_table()).context(DeltaSnafu)?;
    Ok(copied)
}

/// Data blocks that a fold copies at once.
#[derive(Clone, Copy, Debug)]
struct Run {
    /// The place of the file that has them, among the sources.
    source: usize,
    start: u64,
    blocks: u64,
}

/// Asks the kernel to read `run` of `source` now: the copy finds it in the page cache. It is a
/// hint, and nothing depends on its answer.
fn announce(source: &Source, run: &Run) {
    #[cfg(target_os = "linux")]
    {
        let offset = source.header.payload_offset() + run.start * BLOCK;
        let _ = rustix::fs::fadvise(
            &source.file,
            offset,
            std::num::NonZeroU64::new(run.blocks * BLOCK),
            rustix::fs::Advice::WillNeed,
        );
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (source, run);
}

/// Copies the blocks of `run` of `source`'s payload into the fold's payload.
fn copy_run(
    source: &Source,
    out: &PositionalIo,
    out_path: &Path,
    layout: &agentrun_cow::delta::DeltaLayout,
    run: &Run,
    buffer: &mut [u8],
) -> Result<()> {
    let start = run.start;
    let bytes = &mut buffer[..(run.blocks * BLOCK) as usize];
    read_exact(
        &source.file,
        bytes,
        source.header.payload_offset() + start * BLOCK,
    )
    .context(IoSnafu {
        op: "read a folded delta",
        path: &source.path,
    })?;
    // A `data` block of zeros stays a hole: a sealed file reads a `data` block it holds no
    // allocation for as zero, and the fold costs no disk for it.
    let blocks: Vec<&[u8]> = bytes.chunks(BLOCK as usize).collect();
    let mut at = 0;
    while at < blocks.len() {
        if blocks[at].iter().all(|b| *b == 0) {
            at += 1;
            continue;
        }
        let from = at;
        while at < blocks.len() && blocks[at].iter().any(|b| *b != 0) {
            at += 1;
        }
        let run = &bytes[from * BLOCK as usize..at * BLOCK as usize];
        out.file()
            .write_all_at(run, layout.payload_offset + (start + from as u64) * BLOCK)
            .context(IoSnafu {
                op: "write a fold",
                path: out_path,
            })?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "fold.test.rs"]
mod tests;
