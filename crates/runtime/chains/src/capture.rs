//! A capture's disk steps: the seal or the cut, the hold, the folds, the indexes, and the rebase
//! that keeps a running guest's chain as deep as its hold.

use std::path::{Path, PathBuf};

use snafu::{ResultExt, ensure};

use crate::chain::{DiskChain, SealedDelta};
use crate::copy::{LinkOutcome, link_or_copy};
use crate::cut::{Cut, Drive, DriveUpdater};
use crate::error::{ChainError, ChainFullSnafu, IoSnafu, Result};
use crate::fold::{Fold, Folding, fold_window};
use crate::hold::{Hold, LAY_OUT_MOST};
use crate::index::{Owners, build_owners, ensure_index, index_fits, stage_index, write_index};
use crate::names::{fold_name, image_name, index_name};
use crate::root::{DeltaRoot, VmDir, identity, link_once, remove_name, rename};

/// What the VMM did with a drive's writer at a capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taking {
    /// It sealed the writer where it is: the guest stays paused, or its run ends.
    Sealed,
    /// It cut the drive: the guest runs on over a new writer.
    Cut,
}

/// The rebase of a running guest's chain: a capture after which the guest runs on puts each fold
/// of its hold in the VM's own directory too, under the name of the newest delta it folds, and
/// removes the other names, so the VM's chain is the hold's, file for file. The child writer of
/// the next cut is created to rebase, and at its switch the engine stands on the folds.
#[derive(Debug, Clone, Copy)]
pub struct Rebase;

impl Rebase {
    /// Puts what `hold` holds under `head` in `vm`'s directory, where the same chain stood
    /// before the hold's folds: each file that differs is linked as `drive-<i>.fold.<name>` and
    /// renamed onto `<name>`; then the index of `head` is put in place (the hold's: the chains
    /// are the same files), then the names that the hold does not have any more and the indexes
    /// below `head` go, only after the index naming the folds is written.
    pub fn apply(vm: &VmDir, drive: u32, hold: &Hold, head: &str) -> Result<()> {
        let below = DiskChain::from_head(vm.path(), head)?;
        let held = hold.chain(head)?;
        let kept: Vec<&str> = held.sealed().iter().map(|s| s.name.as_str()).collect();
        for name in &kept {
            let from = hold.dir().join(name);
            let to = vm.file(name);
            if identity(&from)? == identity(&to)? {
                continue;
            }
            let apart = vm.file(&fold_name(drive, name));
            link_once(&from, &apart)?;
            rename(&apart, &to)?;
        }
        let index = index_name(head);
        let (from, to) = (hold.dir().join(&index), vm.file(&index));
        // A rename of one name of a file onto another name of it does nothing and leaves both.
        if !is_there(&to) || identity(&from)? != identity(&to)? {
            let staged = vm.file(&crate::names::temporary_name(&index, "index"));
            link_once(&from, &staged)?;
            rename(&staged, &to)?;
        }
        for sealed in below.sealed().iter().skip(1) {
            if !kept.contains(&sealed.name.as_str()) {
                remove_name(&vm.file(&sealed.name))?;
            }
            remove_name(&vm.file(&index_name(&sealed.name)))?;
        }
        Ok(())
    }
}

/// Before a cut or a capture after which the guest runs on: checks the index of the parent of
/// `drive`'s writer against the files its names give and, where they differ, builds it again
/// (from the index below, else from every map) and renames it in place. Returns whether it
/// wrote one.
pub fn ensure_parent_index(drive: &Drive) -> Result<bool> {
    let Some(parent_chain) = parent_chain(drive)? else {
        return Ok(false);
    };
    // The first page says whether it fits: this runs under the sandbox's lock at each cut.
    if index_fits(&parent_chain) {
        return Ok(false);
    }
    let owners = build_owners(&parent_chain, drive.vm().path())?;
    let parent = parent_chain.head().map(|head| head.name.clone());
    write_index(
        drive.vm().path(),
        &parent.unwrap_or_default(),
        parent_chain.size(),
        &parent_chain.inodes(),
        &owners,
    )?;
    remove_indexes(drive.vm(), below_the_head(&parent_chain))?;
    Ok(true)
}

/// The index of the parent of a drive's writer, written whole beside its place.
///
/// The files below a running writer change where a compaction folded them, and the index of its
/// parent goes with them. The next cut would build it from every map of the chain, under the
/// sandbox's lock: tens of milliseconds for a chain of many files of a large disk. So whoever
/// changed the chain builds it here with no lock held, and takes the lock for a rename.
#[derive(Debug)]
pub struct ParentIndex {
    staged: PathBuf,
    parent: String,
    /// The files below the parent: nothing reads an index of theirs once the parent has one.
    below: Vec<String>,
    inodes: Vec<u64>,
}

impl ParentIndex {
    /// Builds the index of the parent of `drive`'s writer in `merging`, a directory of the
    /// filesystem of the VM's. `None` where the one in its place fits, and where the writer
    /// stands on no sealed file. No lock is needed: a chain that changes while it is read gives
    /// an index that [`ParentIndex::place`] leaves out, or an error that means no more.
    pub fn stage(drive: &Drive, merging: &Path) -> Result<Option<Self>> {
        let Some(chain) = parent_chain(drive)? else {
            return Ok(None);
        };
        let Some(parent) = chain.head().filter(|_| !index_fits(&chain)) else {
            return Ok(None);
        };
        let owners = build_owners(&chain, drive.vm().path())?;
        let inodes = chain.inodes();
        let staged = stage_index(merging, &parent.name, chain.size(), &inodes, &owners)?;
        Ok(Some(ParentIndex {
            staged,
            parent: parent.name.clone(),
            below: below_the_head(&chain).map(str::to_owned).collect(),
            inodes,
        }))
    }

    /// Puts the index in its place where `drive`'s writer still stands on the very files that it
    /// names, and answers whether it did; removes it otherwise. The caller holds the sandbox's
    /// lock.
    pub fn place(self, drive: &Drive) -> Result<bool> {
        let placed = parent_chain(drive).and_then(|chain| {
            let same = chain.is_some_and(|chain| {
                chain.head().is_some_and(|head| head.name == self.parent)
                    && chain.inodes() == self.inodes
            });
            if same {
                rename(&self.staged, &drive.vm().file(&index_name(&self.parent)))?;
                remove_indexes(drive.vm(), self.below.iter().map(String::as_str))?;
            }
            Ok(same)
        });
        if !matches!(placed, Ok(true)) {
            self.remove();
        }
        placed
    }

    /// Removes the index: nobody can use it any more.
    pub fn remove(&self) {
        let _ = remove_name(&self.staged);
    }
}

/// The chain below the writer of `drive`; `None` where it stands on no sealed file.
fn parent_chain(drive: &Drive) -> Result<Option<DiskChain>> {
    let chain = drive.chain()?;
    (chain.head())
        .map(|parent| DiskChain::from_head(drive.vm().path(), &parent.name))
        .transpose()
}

/// Folds the hold's chain `head` heads by `policy`, keeping `owners` in step, and writes the
/// hold's index once, after the last fold. A fold saves space and depth and holds nothing that the
/// chain does not: where one fails (a full disk is the usual cause) the hold keeps the chain as
/// it stands and the capture goes on, as it does where a fold is left. Only a hold too deep for a
/// restore is refused.
pub fn fold_and_index<'a>(
    root: &DeltaRoot,
    hold: &Hold,
    head: &str,
    mut owners: Owners,
    folding: impl Into<Folding<'a>>,
) -> Result<(DiskChain, Vec<Fold>)> {
    let Folding { policy, left } = folding.into();
    let mut chain = hold.chain(head)?;
    let levels: Vec<u8> = chain.sealed().iter().map(|s| s.level()).collect();
    let mut folds = Vec::new();
    for window in policy.plan(&levels) {
        // A checkpoint may outlive its sandbox: a fold that its restore needs is made.
        let restores = chain.sealed().len() <= LAY_OUT_MOST;
        let left = || restores && left();
        if left() {
            break;
        }
        let fold = match fold_window(&root.merging(), hold.dir(), &chain, window, &left) {
            Ok(fold) => fold,
            Err(ChainError::FoldLeft { .. }) => break,
            Err(error) => {
                // The windows after this one are places in the chain that it would have left.
                crate::METRICS.fold_failed();
                tracing::warn!(
                    hold = hold.name(),
                    head,
                    sealed = chain.sealed().len(),
                    %error,
                    "a fold of a capture failed; the capture keeps its chain as it is"
                );
                break;
            }
        };
        owners.fold(
            u8::try_from(window.newest + 1).unwrap_or(u8::MAX),
            u8::try_from(window.oldest + 1).unwrap_or(u8::MAX),
        );
        folds.push(fold);
        chain = hold.chain(head)?;
    }
    let sealed = chain.sealed().len();
    ensure!(sealed <= LAY_OUT_MOST, ChainFullSnafu { sealed });
    write_index(hold.dir(), head, chain.size(), &chain.inodes(), &owners)?;
    Ok((chain, folds))
}

/// Folds the chain below the writer of a running guest's drive by `policy`, so that its next
/// cuts have room: in the hold `hold_name`, made for this alone, whose folds take their names in
/// the VM's directory as those of a capture do. The engine keeps the files it has open; the next
/// writer is made to rebase, so it stands on the folds. Answers how many folds it made. A failure
/// leaves the chain, and a process that dies leaves a hold that the start's sweep releases.
pub fn fold_running<'a>(
    root: &DeltaRoot,
    drive: &Drive,
    hold_name: &str,
    folding: impl Into<Folding<'a>>,
) -> Result<usize> {
    let folding = folding.into();
    let vm = drive.vm();
    let Some(below) = parent_chain(drive)? else {
        return Ok(0);
    };
    let levels: Vec<u8> = below.sealed().iter().map(|s| s.level()).collect();
    let Some(head) = below
        .head()
        .filter(|_| !folding.policy.plan(&levels).is_empty())
    else {
        return Ok(0);
    };
    let owners = build_owners(&below, vm.path())?;
    let hold = Hold::create(root, hold_name, vm.path())?;
    let folded = hold
        .link_chain(vm.path(), &head.name)
        .and_then(|_| fold_and_index(root, &hold, &head.name, owners, folding))
        .and_then(|(_, folds)| {
            if !folds.is_empty() {
                Rebase::apply(vm, drive.index(), &hold, &head.name)?;
            }
            Ok(folds.len())
        });
    let released = hold.release();
    let folds = folded?;
    released.map(|()| folds)
}

/// The node's part of a capture of `drive`, once the VMM did its own: the chain of the writer
/// that it sealed, or cut under the name `head`, goes into `hold` as `head`, folded as `folding`
/// says and indexed. A guest that runs on stands on the folds from its next cut. What a VMM that ended
/// left undone, `updater` does in its place.
///
/// A stop of the node anywhere in it is made up for by the same call again: a head in the hold
/// says that its whole chain is there, and what follows it is looked at once more.
pub fn take_into<'a>(
    root: &DeltaRoot,
    hold: &Hold,
    head: &str,
    drive: &Drive,
    taking: Taking,
    updater: &mut dyn DriveUpdater,
    folding: impl Into<Folding<'a>>,
) -> Result<DiskChain> {
    let vm = drive.vm();
    if is_there(&hold.dir().join(head)) {
        // Its folds, if it had any, are in the hold; the index may be missing, or name the files
        // before the last fold.
        let chain = hold.chain(head)?;
        ensure_index(&chain)?;
        // A guest that ran on since has another parent, whose capture did this one's rest; one
        // whose chain was folded in its directory since has no use for the hold's files.
        let is_parent = |parent: &SealedDelta| parent.name == head;
        let stands_on_it = drive
            .chain()
            .is_ok_and(|now| now.head().is_some_and(is_parent));
        let has_its_names = || {
            let mut held = chain.sealed().iter();
            held.all(|sealed| is_there(&vm.file(&sealed.name)))
        };
        if taking == Taking::Cut && stands_on_it && has_its_names() {
            Rebase::apply(vm, drive.index(), hold, head)?;
        }
        return Ok(chain);
    }
    let owners = match taking {
        Taking::Sealed => {
            let sealed = drive.seal_in_place(updater)?;
            let below = DiskChain::from_head(vm.path(), &sealed)?;
            let owners = build_owners(&below, vm.path())?;
            hold.link_paused(vm.path(), &sealed, head)?;
            owners
        }
        Taking::Cut => {
            if !is_there(&vm.file(head)) {
                ensure_parent_index(drive)?;
                Cut::run(drive, head, true, updater)?;
            }
            let below = DiskChain::from_head(vm.path(), head)?;
            let owners = build_owners(&below, vm.path())?;
            hold.link_chain(vm.path(), head)?;
            owners
        }
    };
    let (chain, _) = fold_and_index(root, hold, head, owners, folding)?;
    if taking == Taking::Cut {
        Rebase::apply(vm, drive.index(), hold, head)?;
    }
    Ok(chain)
}

/// The names of the sealed files of `chain` below its newest.
fn below_the_head(chain: &DiskChain) -> impl Iterator<Item = &str> {
    chain.sealed().iter().skip(1).map(|s| s.name.as_str())
}

/// Removes the index of each of `names` in `vm`'s directory, where it has one. A guest that ran on
/// after a stop stands on a file that got none, so the last index may be any number of files down.
fn remove_indexes<'a>(vm: &VmDir, names: impl Iterator<Item = &'a str>) -> Result<()> {
    for name in names {
        remove_name(&vm.file(&index_name(name)))?;
    }
    Ok(())
}

fn is_there(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

/// Links drive `drive`'s raw base into the checkpoint directory `checkpoint` as
/// `drive-<i>.img`, keeping its mode: a hard link of the file the base names, or across disks a
/// copy, counted.
pub fn link_base_into(vm: &VmDir, drive: u32, checkpoint: &Path) -> Result<(PathBuf, LinkOutcome)> {
    let base = crate::cut::base_link(vm, drive);
    let source = std::fs::canonicalize(&base).context(IoSnafu {
        op: "resolve the base",
        path: &base,
    })?;
    let target = checkpoint.join(image_name(drive));
    let outcome = link_or_copy(&source, &target)?;
    Ok((target, outcome))
}

#[cfg(test)]
#[path = "capture.test.rs"]
mod tests;
