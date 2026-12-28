//! A capture's disk steps: the seal or the cut, the hold, the folds, the indexes, and the rebase
//! that keeps a running guest's chain as deep as its hold.

use std::path::{Path, PathBuf};

use snafu::{ResultExt, ensure};

use crate::chain::DiskChain;
use crate::copy::{LinkOutcome, link_or_copy};
use crate::cut::{Cut, Drive, DriveUpdater};
use crate::error::{IoSnafu, RefusedSnafu, Result};
use crate::fold::{Fold, FoldPolicy, fold_window};
use crate::hold::Hold;
use crate::index::{Owners, build_owners, index_fits, read_index, write_index};
use crate::names::{base_name, fold_name, image_name, index_name, sealed_name};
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
    let chain = drive.chain()?;
    let Some(parent) = chain.head() else {
        return Ok(false);
    };
    let parent_chain = DiskChain::from_head(drive.vm().path(), &parent.name)?;
    // The first page says whether it fits: this runs under the sandbox's lock at each cut.
    if index_fits(&parent_chain) {
        return Ok(false);
    }
    let owners = build_owners(&parent_chain, drive.vm().path())?;
    write_index(
        drive.vm().path(),
        &parent.name,
        parent_chain.size(),
        &parent_chain.inodes(),
        &owners,
    )?;
    if let Some(below) = parent_chain.sealed().get(1) {
        remove_name(&drive.vm().file(&index_name(&below.name)))?;
    }
    Ok(true)
}

/// Folds the hold's chain `head` heads by `policy`, keeping `owners` in step, and writes the
/// hold's index once, after the last fold. A failed fold leaves the hold as the folds before it
/// left it, and fails the capture.
fn fold_and_index(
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
        let fold = fold_window(&root.merging(), hold.dir(), &chain, window)?;
        owners.fold((window.newest + 1) as u8, (window.oldest + 1) as u8);
        folds.push(fold);
        chain = hold.chain(head)?;
    }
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
    let base = vm.file(&base_name(drive));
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
