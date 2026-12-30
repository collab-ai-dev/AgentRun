//! One compaction of a store: drop what no rule holds, fold while a fold pays, and make room
//! while the versions take more than they may. Fold before a drop.
//!
//! The store's lock is taken for names, counts and renames alone. Maps are read and folds are
//! written with no lock; a placement then looks whether the chain is still the one that was
//! read, and a fold whose run changed is removed.
//!
//! A compaction goes in turns ([`compact_turn`]): one writes one fold at the most, or gives some
//! blocks back that no file of the store ever wrote. Between two turns of one store the others
//! have theirs, so a large disk costs a small one the wait for one fold.

use std::fmt::Debug;
use std::path::Path;

use agentrun_chains::versions::{
    ChainFile, FoldLimits, FoldPick, FoldWhy, GivenBack, StoreFold, choose_fold,
    give_back_unwritten, read_maps, write_fold,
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

/// How many holes one turn makes in the files of a store.
const HOLES: usize = 100;

/// How many of them a look at one more file counts as: it reads the file's map.
const HOLES_A_FILE: usize = 5;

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

    /// A turn is over, and no lock is held: builds what the next cut of the running disks would
    /// have to build under the sandbox's lock, since a fold took it away. `merging` is the
    /// directory for files that are not whole yet.
    fn build_ahead(&self, _merging: &Path) {}

    /// The room for a fold of at most `bytes` that is written on the filesystem of `dir`, held
    /// until the answer is dropped. `None` where there is none now. `frees` says that the fold
    /// gives back more than it takes: a full node needs it most.
    fn room(&self, _dir: &Path, _bytes: u64, _frees: bool) -> Option<Box<dyn Debug + '_>> {
        Some(Box::new(()))
    }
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

/// What one turn of a compaction did, or a whole one.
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
    /// Whether the node had no room for a fold: the compaction ended there, and somebody has
    /// to ask again.
    pub no_room: bool,
    /// Whether the store is over its space with nothing left to drop.
    pub over: bool,
    /// What the store's files take less since blocks that they never wrote went back.
    pub given_back: u64,
    /// Whether the store needs another turn.
    pub more: bool,
}

impl Compaction {
    /// Adds what a later turn of the same compaction did.
    fn add(&mut self, turn: Compaction) {
        self.dropped_by_rules += turn.dropped_by_rules;
        self.dropped_for_room += turn.dropped_for_room;
        self.let_uploaded_go |= turn.let_uploaded_go;
        self.folds.extend(turn.folds);
        self.copied_blocks += turn.copied_blocks;
        self.given_back += turn.given_back;
        self.not_placed = turn.not_placed;
        self.no_room = turn.no_room;
        self.over = turn.over;
        self.more = turn.more;
    }

    /// Whether it ended before its store was as it should be.
    fn stopped(&self) -> bool {
        self.not_placed || self.no_room
    }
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
    /// The node has no room for the fold.
    NoRoom,
}

impl Step {
    /// Notes in `done` what the step says of the turn: whether it ends the turn.
    fn ends(self, done: &mut Compaction) -> bool {
        match self {
            Step::Placed => done.more = true,
            Step::NotPlaced => done.not_placed = true,
            Step::NoRoom => done.no_room = true,
            Step::Nothing => return false,
        }
        true
    }
}

/// Runs one whole compaction of `store`: its turns, one after the other.
pub fn compact<P: Placement>(store: &Mutex<VersionStore>, placement: &P) -> Result<Compaction> {
    let mut done = compact_turn(store, placement)?;
    while done.more {
        done.add(compact_turn(store, placement)?);
    }
    Ok(done)
}

/// Runs one turn of the compaction of `store`. One runs at a time for a store.
pub fn compact_turn<P: Placement>(
    store: &Mutex<VersionStore>,
    placement: &P,
) -> Result<Compaction> {
    let mut done = Compaction::default();
    let gone = {
        let mut store = store.lock();
        store.refresh_sizes();
        done.dropped_by_rules = store.drop_by_rules()?;
        store.drain_gone()
    };
    unlink(gone);
    let step = fold_once(store, placement, FoldLimits::default(), &mut done)?;
    if !step.ends(&mut done) {
        done.over = make_room(store, placement, &mut done)?;
        if !done.more && !done.stopped() {
            store.lock().set_over(done.over);
            done.more = give_back(store, &mut done);
        }
    }
    if !done.more {
        settle(store, placement);
    }
    let merging = store.lock().root().merging();
    placement.build_ahead(&merging);
    Ok(done)
}

/// Gives back what sealed files of `store` have on the disk and never wrote, with the holes of
/// one turn. Answers whether there was a file to look at: the store may take less now. No fold
/// is due here, so no file is looked through that the next fold would replace.
fn give_back(store: &Mutex<VersionStore>, done: &mut Compaction) -> bool {
    let mut holes = HOLES;
    let mut looked = false;
    while holes > 0 {
        let Some((path, inode, from)) = store.lock().next_unlooked() else {
            break;
        };
        looked = true;
        let from = match give_back_unwritten(&path, inode, from, holes) {
            Ok(GivenBack::Done { bytes }) => {
                done.given_back += bytes;
                None
            }
            Ok(GivenBack::GoOn { from, bytes }) => {
                done.given_back += bytes;
                Some(from)
            }
            Err(error) => {
                // The file reads as before, and takes what it took.
                tracing::debug!(path = %path.display(), %error, "a sealed file keeps the blocks that it never wrote");
                None
            }
        };
        store.lock().looked(inode, from);
        holes = match from {
            Some(_) => 0,
            None => holes.saturating_sub(HOLES_A_FILE),
        };
    }
    looked
}

/// Ends a compaction for the sandbox's VM, where the sandbox still runs on it.
fn settle<P: Placement>(store: &Mutex<VersionStore>, placement: &P) {
    if let Some(guard) = placement.lock_sandbox() {
        placement.settled(&guard, &store.lock());
    }
}

/// Folds, gives back and drops until the versions take no more than they may: a fold and the
/// files' own gaps before a version, and each ends the turn. Answers whether the store stays
/// over its space.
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
        // A fold that was not placed, or not written, might have made the room: no version goes
        // after it.
        if step.ends(done) {
            return Ok(false);
        }
        if give_back(store, done) {
            done.more = true;
            return Ok(false);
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
        // It copies each block of the run once: never more than the files hold together.
        let most = (files[first..=last].iter()).fold(0u64, |sum, file| sum + file.held_bytes);
        let Some(_room) = placement.room(&root.merging(), most, why == FoldWhy::Garbage) else {
            return Ok(Step::NoRoom);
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
    let sandbox = store.lock().sandbox();
    crate::kp::kp_cf1(&sandbox);
    let Some(guard) = placement.lock_sandbox() else {
        unlink(vec![fold.staged.clone()]);
        return Ok(false);
    };
    let (placed, gone) = {
        let mut store = store.lock();
        let placed = store.place(&view.head, fold)?;
        if placed {
            crate::kp::kp_cf2(&sandbox);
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
