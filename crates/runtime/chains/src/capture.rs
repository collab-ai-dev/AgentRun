//! A capture's disk steps: the seal or the cut, the hold, the folds, the indexes, and the rebase
//! that keeps a running guest's chain as deep as its hold.

use std::path::{Path, PathBuf};

use snafu::{ResultExt, ensure};

use crate::chain::DiskChain;
use crate::copy::{LinkOutcome, link_or_copy};
use crate::cut::{Cut, Drive, DriveUpdater};
use crate::error::{ChainFullSnafu, IoSnafu, RefusedSnafu, Result};
use crate::fold::{Fold, FoldPolicy, fold_window};
use crate::hold::{Hold, LAY_OUT_MOST};
use crate::index::{Owners, build_owners, index_fits, read_index, stage_index, write_index};
use crate::names::{fold_name, image_name, index_name, sealed_name};
use crate::root::{DeltaRoot, VmDir, identity, link_once, remove_name, rename};

/// What a capture left.
#[derive(Debug)]
pub struct Capture {
    /// The hold of the capture.
    pub hold: Hold,
    /// The name of the newest sealed delta of the drive's chain, in the hold.
    pub head: String,
    /// The chain the hold holds, after its folds.
    pub chain: DiskChain,
    /// The folds the capture ran, in order.
    pub folds: Vec<Fold>,
    /// The cut, for a capture after which the guest runs on.
    pub cut: Option<Cut>,
}

/// The rebase of a running guest's chain: a capture after which the guest runs on puts each fold
/// of its hold in the VM's own directory too, under the name of the newest delta it folds, and
/// removes the other names, so the VM's chain is the hold's, file for file. The child writer of
/// the next cut is created to rebase, and at its switch the engine stands on the folds.
#[derive(Debug, Clone, Copy)]
pub struct Rebase;

impl Rebase {
    /// Puts `folds` (made in `hold`) in `vm`'s directory: each fold is linked as
    /// `drive-<i>.fold.<name>` and renamed onto `<name>`; then the index of `head` is put in
    /// place (the hold's: the chains are the same files), then the other folded names and the
    /// indexes below `head` go, only after the index naming the folds is written.
    pub fn apply(vm: &VmDir, drive: u32, hold: &Hold, head: &str, folds: &[Fold]) -> Result<()> {
        let below = DiskChain::from_head(vm.path(), head)?;
        let held = hold.chain(head)?;
        let kept: Vec<&str> = held.sealed().iter().map(|s| s.name.as_str()).collect();
        // A fold a later fold of the same capture took is not in the hold any more; a fold that
        // took an earlier one has its name.
        let mut placed: Vec<&str> = Vec::new();
        for fold in folds {
            let name = fold.name.as_str();
            if !kept.contains(&name) || placed.contains(&name) {
                continue;
            }
            placed.push(name);
            let from = hold.dir().join(name);
            let to = vm.file(name);
            if identity(&from).ok() == identity(&to).ok() {
                continue;
            }
            let apart = vm.file(&fold_name(drive, name));
            link_once(&from, &apart)?;
            rename(&apart, &to)?;
        }
        let index = index_name(head);
        let staged = vm.file(&crate::names::temporary_name(&index, "index"));
        link_once(&hold.dir().join(&index), &staged)?;
        rename(&staged, &vm.file(&index))?;
        for fold in folds {
            for name in fold.folded.iter().skip(1) {
                if !kept.contains(&name.as_str()) {
                    remove_name(&vm.file(name))?;
                    remove_name(&vm.file(&index_name(name)))?;
                }
            }
        }
        for sealed in below.sealed().iter().skip(1) {
            remove_name(&vm.file(&index_name(&sealed.name)))?;
        }
        Ok(())
    }

    /// Renames onto its name each fold the VM's directory keeps apart (`drive-<i>.fold.<name>`),
    /// which a capture that died before its rename left: a fold is valid while every delta it
    /// folds is unchanged, and sealed deltas never change.
    pub fn place_kept_folds(vm: &VmDir, drive: u32) -> Result<Vec<String>> {
        let prefix = fold_name(drive, "");
        let mut placed = Vec::new();
        let entries = std::fs::read_dir(vm.path()).context(IoSnafu {
            op: "list a VM's directory",
            path: vm.path(),
        })?;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(target) = name.strip_prefix(&prefix) {
                rename(&vm.file(&name), &vm.file(target))?;
                placed.push(target.to_owned());
            }
        }
        Ok(placed)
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
    if let Some(below) = parent_chain.sealed().get(1) {
        remove_name(&drive.vm().file(&index_name(&below.name)))?;
    }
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
    /// The file below the parent: nothing reads its index once the parent has one.
    below: Option<String>,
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
            below: chain.sealed().get(1).map(|below| below.name.clone()),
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
                if let Some(below) = &self.below {
                    remove_name(&drive.vm().file(&index_name(below)))?;
                }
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
/// it stands and the capture goes on. Only a hold too deep for a restore is refused.
pub fn fold_and_index(
    root: &DeltaRoot,
    hold: &Hold,
    head: &str,
    mut owners: Owners,
    policy: FoldPolicy,
) -> Result<(DiskChain, Vec<Fold>)> {
    let mut chain = hold.chain(head)?;
    let levels: Vec<u8> = chain.sealed().iter().map(|s| s.level()).collect();
    let mut folds = Vec::new();
    for window in policy.plan(&levels) {
        let fold = match fold_window(&root.merging(), hold.dir(), &chain, window) {
            Ok(fold) => fold,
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

/// A capture of drive `drive` after which the guest runs on (a snapshot, a fork source, a
/// protection round): cuts the drive (its sealed writer named `<hold>.d<i>.cow`), links the chain
/// into a new hold owned by `owner`, folds it by `policy`, writes its index, and rebases the VM's
/// chain onto the folds. `rebase` creates the cut's child to rebase: the capture before this one
/// put folds in the VM's directory.
///
/// A failure after the cut releases the hold; the guest stays on its new writer, and a fold
/// already put in its VM's directory stays.
pub fn capture_running(
    root: &DeltaRoot,
    drive: &Drive,
    hold_name: &str,
    owner: &Path,
    updater: &mut dyn DriveUpdater,
    policy: FoldPolicy,
    rebase: bool,
) -> Result<Capture> {
    ensure_parent_index(drive)?;
    let head = sealed_name(hold_name, drive.index(), None);
    let cut = Cut::run(drive, &head, rebase, updater)?;
    let hold = Hold::create(root, hold_name, owner)?;
    let result = (|| {
        let vm_chain = DiskChain::from_head(drive.vm().path(), &head)?;
        let owners = build_owners(&vm_chain, drive.vm().path())?;
        hold.link_chain(drive.vm().path(), &head)?;
        let (chain, folds) = fold_and_index(root, &hold, &head, owners, policy)?;
        Rebase::apply(drive.vm(), drive.index(), &hold, &head, &folds)?;
        Ok((chain, folds))
    })();
    match result {
        Ok((chain, folds)) => Ok(Capture {
            hold,
            head,
            chain,
            folds,
            cut: Some(cut),
        }),
        Err(error) => {
            let _ = hold.release();
            Err(error)
        }
    }
}

/// A capture of a paused or ending drive: the drive update seals its writer in place; the node
/// links it as `<hold>.d<i>.cow` with each sealed delta below it into a new hold owned by `owner`,
/// folds the hold by `policy`, and writes its index.
pub fn capture_paused(
    root: &DeltaRoot,
    drive: &Drive,
    hold_name: &str,
    owner: &Path,
    updater: &mut dyn DriveUpdater,
    policy: FoldPolicy,
) -> Result<Capture> {
    let writer = drive.seal_in_place(updater)?;
    let head = sealed_name(hold_name, drive.index(), None);
    let hold = Hold::create(root, hold_name, owner)?;
    let result = (|| {
        let vm_chain = DiskChain::from_head(drive.vm().path(), &writer)?;
        let owners = build_owners(&vm_chain, drive.vm().path())?;
        hold.link_paused(drive.vm().path(), &writer, &head)?;
        fold_and_index(root, &hold, &head, owners, policy)
    })();
    match result {
        Ok((chain, folds)) => Ok(Capture {
            hold,
            head,
            chain,
            folds,
            cut: None,
        }),
        Err(error) => {
            let _ = hold.release();
            Err(error)
        }
    }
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

/// The owner bytes and inodes of the index `<name>.index` in `dir`, checked against `chain`.
pub fn read_chain_index(dir: &Path, name: &str, chain: &DiskChain) -> Result<Owners> {
    let (inodes, owners) = read_index(dir, name)?;
    ensure!(
        inodes == chain.inodes(),
        RefusedSnafu {
            reason: "the index does not name the chain's files",
        }
    );
    Ok(owners)
}

#[cfg(test)]
#[path = "capture.test.rs"]
mod tests;
