//! One compaction of a store: drop what no rule holds, fold while a fold pays, and make room
//! while the versions take more than they may. Fold before a drop.
//!
//! The store's lock is taken for names, counts and renames alone. Maps are read and folds are
//! written with no lock; a placement then looks whether the chain is still the one that was
//! read, and a fold whose run changed is removed.

use agentrun_chains::versions::{
    ChainFile, FoldLimits, FoldPick, FoldWhy, StoreFold, choose_fold, read_maps, write_fold,
};
use parking_lot::Mutex;
use snafu::ResultExt;

use super::error::{ChainSnafu, Result};
use super::record::Disk;
use super::store::{ChainView, VersionStore, unlink};

/// The share of garbage that a fold pays for where the store is over its space: such a fold
/// writes at most two bytes for each one it frees.
const SHORT_PERCENT: u32 = 150;

/// Where nothing may be dropped any more: any garbage at all.
const LAST_PERCENT: u32 = 100;

/// How often a step reads a chain again that changed under it before it gives up.
const READS: usize = 3;

/// How a placement meets the sandbox that the store belongs to.
pub trait Placement {
    /// What holds the sandbox's lock.
    type Guard;

    /// Takes the sandbox's lock for a placement, or answers `None` where the sandbox does not
    /// run on the VM that the compaction began for any more: the fold is not placed then.
    fn lock_sandbox(&self) -> Option<Self::Guard>;

    /// A fold of `disk` was placed in the store, under both locks: lets the running VM stand
    /// on the store's chain at its next cut.
    fn placed(&self, guard: &Self::Guard, store: &VersionStore, disk: Disk);

    /// The compaction is over, under both locks: brings the VM's directory and the store
    /// together where something other than a fold of this compaction parted them, and lets go
    /// of the files that the cut before the newest one replaced.
    fn settled(&self, _guard: &Self::Guard, _store: &VersionStore) {}
}

/// A store with no VM over it: a paused or an ended sandbox, and a test.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoVm;

impl Placement for NoVm {
    type Guard = ();

    fn lock_sandbox(&self) -> Option<()> {
        Some(())
    }

    fn placed(&self, _guard: &(), _store: &VersionStore, _disk: Disk) {}
}

/// What one compaction did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Compaction {
    /// The versions that no rule held.
    pub dropped_by_rules: usize,
    /// The versions that went for room.
    pub dropped_for_room: usize,
    /// Whether the files of the version that was sent last went for room.
    pub let_uploaded_go: bool,
    /// The folds that were placed, in order.
    pub folds: Vec<(Disk, FoldWhy)>,
    /// The blocks the folds copied.
    pub copied_blocks: u64,
    /// Whether a fold was written and not placed: the compaction ended there.
    pub not_placed: bool,
    /// Whether the store is over its space with nothing left to drop.
    pub over: bool,
}

/// What one try for a fold did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    /// A fold was placed.
    Placed,
    /// Nothing to fold.
    Nothing,
    /// A fold was written and its run had changed, or the sandbox runs elsewhere now.
    NotPlaced,
}

/// Runs one compaction of `store`. One runs at a time for a store.
pub fn compact<P: Placement>(store: &Mutex<VersionStore>, placement: &P) -> Result<Compaction> {
    let mut done = Compaction::default();
    let gone = {
        let mut store = store.lock();
        store.refresh_sizes();
        done.dropped_by_rules = store.drop_by_rules()?;
        store.drain_gone()
    };
    unlink(gone);
    loop {
        match fold_once(store, placement, FoldLimits::default(), &mut done)? {
            Step::Placed => {}
            Step::Nothing => break,
            Step::NotPlaced => {
                done.not_placed = true;
                settle(store, placement);
                return Ok(done);
            }
        }
    }
    done.over = make_room(store, placement, &mut done)?;
    if !done.not_placed {
        store.lock().set_over(done.over);
    }
    settle(store, placement);
    Ok(done)
}

/// Ends a compaction for the sandbox's VM, where the sandbox still runs on it.
fn settle<P: Placement>(store: &Mutex<VersionStore>, placement: &P) {
    if let Some(guard) = placement.lock_sandbox() {
        placement.settled(&guard, &store.lock());
    }
}

/// Folds and drops until the versions take no more than they may. Answers whether the store
/// stays over its space.
fn make_room<P: Placement>(
    store: &Mutex<VersionStore>,
    placement: &P,
    done: &mut Compaction,
) -> Result<bool> {
    loop {
        // The plain sum first: the maps are read only where it is above the bound.
        {
            let store = store.lock();
            if store.counted().all_bytes() <= store.policy().max_bytes {
                return Ok(false);
            }
        }
        learn_present(store)?;
        let (over, may_drop, clone) = {
            let store = store.lock();
            (
                store.space().over(store.policy().max_bytes),
                store.may_drop(),
                store.is_clone(),
            )
        };
        if !over {
            return Ok(false);
        }
        let mut limits = FoldLimits {
            garbage_percent: if may_drop {
                SHORT_PERCENT
            } else {
                LAST_PERCENT
            },
            ..FoldLimits::default()
        };
        let mut step = fold_once(store, placement, limits, done)?;
        if step == Step::Nothing && clone {
            // The space of a clone counts before any of its versions goes.
            limits.inherited_too = true;
            step = fold_once(store, placement, limits, done)?;
        }
        match step {
            Step::Placed => continue,
            Step::NotPlaced => {
                // The fold might have made the room: no version goes after it.
                done.not_placed = true;
                return Ok(false);
            }
            Step::Nothing => {}
        }
        // A help for the next upload is no promise: it goes before a version does.
        let (let_go, gone) = {
            let mut store = store.lock();
            (store.let_uploaded_go()?, store.drain_gone())
        };
        unlink(gone);
        if let_go {
            done.let_uploaded_go = true;
            continue;
        }
        let (dropped, gone) = {
            let mut store = store.lock();
            (store.drop_for_room()?, store.drain_gone())
        };
        unlink(gone);
        if !dropped {
            return Ok(true);
        }
        done.dropped_for_room += 1;
    }
}

/// Reads what the newest chains of `store` hold of distinct blocks, where that is not known of
/// these very files yet: every map of them, with no lock held.
pub fn learn_present(store: &Mutex<VersionStore>) -> Result<()> {
    let (inodes, known) = store.lock().present()?;
    if known.is_none() {
        // A chain that changes meanwhile leaves a number that is not of its files: it is read
        // again the next time.
        let bytes = present_bytes(store)?;
        store.lock().learn_present(inodes, bytes);
    }
    Ok(())
}

/// The distinct data blocks of the newest chain of each disk, read from the maps with no lock.
fn present_bytes(store: &Mutex<VersionStore>) -> Result<u64> {
    let mut sum = 0;
    for disk in Disk::ALL {
        for read in 1..=READS {
            let (dir, view) = {
                let store = store.lock();
                (store.dir().clone(), store.chain(disk)?)
            };
            let Some(view) = view else { break };
            let names: Vec<String> = view.files.iter().map(|file| file.name.clone()).collect();
            match read_maps(dir.path(), &names) {
                Ok(space) => {
                    sum += space.distinct_bytes;
                    break;
                }
                // A file that a fold replaced can go away under the reader.
                Err(_) if read < READS && changed(store, &view)? => {}
                Err(error) => {
                    return Err(error).context(ChainSnafu {
                        what: "read the maps of its newest chain",
                    });
                }
            }
        }
    }
    Ok(sum)
}

/// Whether the newest chain of the view's disk is another one now.
fn changed(store: &Mutex<VersionStore>, view: &ChainView) -> Result<bool> {
    let now = store.lock().chain(view.disk)?;
    Ok(now.is_none_or(|now| now.inodes != view.inodes))
}

/// Writes and places the next fold that the limits ask for, the root before the data disk.
fn fold_once<P: Placement>(
    store: &Mutex<VersionStore>,
    placement: &P,
    limits: FoldLimits,
    done: &mut Compaction,
) -> Result<Step> {
    for disk in Disk::ALL {
        let Some((view, files)) = read_chain(store, disk)? else {
            continue;
        };
        let (root, dir) = {
            let store = store.lock();
            (store.root().clone(), store.dir().clone())
        };
        let names: Vec<String> = files.iter().map(|file| file.name.clone()).collect();
        let pick = choose_fold(&files, limits, &mut |first, last| {
            read_maps(dir.path(), &names[first..=last])
                .ok()
                .map(|space| space.distinct_bytes)
        });
        let FoldPick::Run { first, last, why } = pick else {
            continue;
        };
        let fold = match write_fold(&root, &dir, &view.head, first, last) {
            Ok(fold) => fold,
            // The run changed while it was read: the next event of the store begins anew.
            Err(_) if changed(store, &view)? => return Ok(Step::NotPlaced),
            Err(error) => {
                return Err(error).context(ChainSnafu {
                    what: "write a fold",
                });
            }
        };
        return place(store, placement, &view, &fold).map(|placed| {
            if placed {
                done.folds.push((disk, why));
                done.copied_blocks += fold.fold.copied_blocks;
                Step::Placed
            } else {
                Step::NotPlaced
            }
        });
    }
    Ok(Step::Nothing)
}

/// The newest chain of `disk` with the data and zeros of every file: the maps that nobody read
/// yet are read here, with no lock, and remembered by their inode.
fn read_chain(
    store: &Mutex<VersionStore>,
    disk: Disk,
) -> Result<Option<(ChainView, Vec<ChainFile>)>> {
    for read in 1..=READS {
        let (dir, view) = {
            let store = store.lock();
            (store.dir().clone(), store.chain(disk)?)
        };
        let Some(view) = view else {
            return Ok(None);
        };
        let mut files = view.files.clone();
        let mut learned = Vec::with_capacity(view.unread.len());
        let mut failed = None;
        for place in &view.unread {
            match read_maps(dir.path(), std::slice::from_ref(&files[*place].name)) {
                Ok(space) => {
                    let (held, zero) = space.files.first().copied().unwrap_or((0, 0));
                    files[*place].held_bytes = held;
                    files[*place].zero_bytes = zero;
                    learned.push((view.inodes[*place], held, zero));
                }
                Err(error) => {
                    failed = Some(error);
                    break;
                }
            }
        }
        match failed {
            None => {
                let mut store = store.lock();
                for (inode, held, zero) in learned {
                    store.learn_map(inode, held, zero);
                }
                return Ok(Some((view, files)));
            }
            Some(_) if read < READS && changed(store, &view)? => {}
            Some(error) => {
                return Err(error).context(ChainSnafu {
                    what: "read the map of a file",
                });
            }
        }
    }
    Ok(None)
}

/// Places `fold` with the sandbox's lock and then the store's. A fold that is not placed is
/// removed at once: no later run would take its name.
fn place<P: Placement>(
    store: &Mutex<VersionStore>,
    placement: &P,
    view: &ChainView,
    fold: &StoreFold,
) -> Result<bool> {
    let Some(guard) = placement.lock_sandbox() else {
        unlink(vec![fold.staged.clone()]);
        return Ok(false);
    };
    let (placed, gone) = {
        let mut store = store.lock();
        let placed = store.place(&view.head, fold)?;
        if placed {
            placement.placed(&guard, &store, view.disk);
        }
        (placed, store.drain_gone())
    };
    drop(guard);
    unlink(gone);
    Ok(placed)
}

#[cfg(test)]
#[path = "compact.test.rs"]
mod tests;
