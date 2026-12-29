//! A fold of a run of a store's newest chain: written apart with no lock of the store, then put
//! under the newest name of its run, so that what the name read before it reads now.

use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

use agentrun_cow::delta::ParentKind;
use snafu::ResultExt;

use crate::chain::DiskChain;
use crate::error::{IoSnafu, Result};
use crate::fold::{Fold, FoldWindow, fold_apart};
use crate::names::{index_name, temporary_name};
use crate::root::{DeltaRoot, link, remove_name, rename};
use crate::versions::counts::Counted;
use crate::versions::dir::VersionsDir;

/// A fold written in `merging/` that no name of the store reads yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreFold {
    /// Where it lies.
    pub staged: PathBuf,
    /// What it folds.
    pub fold: Fold,
    /// The sealed delta it stands on: the parent of the oldest file of its run. `None` where
    /// that file stands on the base.
    pub parent: Option<String>,
}

/// Writes the fold of the places `first` to `last` (newest first, both included) of the chain
/// that `head` heads in the store. Nothing in the store changes.
pub fn write_fold(
    root: &DeltaRoot,
    dir: &VersionsDir,
    head: &str,
    first: usize,
    last: usize,
) -> Result<StoreFold> {
    let chain = DiskChain::from_head(dir.path(), head)?;
    let parent = chain.sealed().get(last).and_then(|oldest| {
        (oldest.header.parent_kind == ParentKind::SealedDelta)
            .then(|| oldest.header.parent_name.clone())
    });
    let newest = chain
        .sealed()
        .get(first)
        .map(|delta| delta.name.clone())
        .unwrap_or_default();
    let staged = root.merging().join(temporary_name(&newest, "version-fold"));
    let window = FoldWindow {
        newest: first,
        oldest: last,
    };
    let fold = fold_apart(&root.merging(), dir.path(), &chain, window, &staged)?;
    Ok(StoreFold {
        staged,
        fold,
        parent,
    })
}

/// What a placement did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Placed {
    /// The fold reads under its name. The paths are names in `merging/` of what left the store:
    /// the caller unlinks them with no lock held.
    Yes(Vec<PathBuf>),
    /// The files of the run are no neighbours of the chain any more: the fold was removed.
    No,
}

/// Puts `fold` under the newest name of its run in the chain that `head` heads, and counts it.
/// The file that had the name keeps one more name in `merging/` first: the store may hold its
/// last link, and the rename would free its blocks under the locks of the caller.
///
/// An index names every file of its chain, so the ones above the run go with it, and before the
/// name reads another file: a kill in between costs an index and leaves none that is wrong.
pub fn place_fold(
    root: &DeltaRoot,
    dir: &VersionsDir,
    counted: &mut Counted,
    head: &str,
    fold: &StoreFold,
) -> Result<Placed> {
    let chain = DiskChain::from_head(dir.path(), head);
    let neighbours = chain.as_ref().is_ok_and(|chain| {
        let names: Vec<&str> = chain.sealed().iter().map(|d| d.name.as_str()).collect();
        names
            .iter()
            .position(|name| *name == fold.fold.name)
            .and_then(|at| names.get(at..at + fold.fold.folded.len()))
            .is_some_and(|run| run.iter().zip(&fold.fold.folded).all(|(a, b)| a == b))
    });
    if !neighbours || !counted.files.contains_key(&fold.fold.name) {
        remove_name(&fold.staged)?;
        return Ok(Placed::No);
    }
    let name = &fold.fold.name;
    let to = dir.file(name);
    let aside = root.merging().join(temporary_name(name, "folded"));
    link(&to, &aside)?;
    let placed = counted
        .indexed_over(name)
        .iter()
        .try_for_each(|over| remove_name(&dir.file(&index_name(over))))
        .and_then(|()| rename(&fold.staged, &to));
    if let Err(error) = placed {
        let _ = remove_name(&aside);
        let _ = remove_name(&fold.staged);
        return Err(error);
    }
    let meta = std::fs::metadata(&to).context(IoSnafu {
        op: "stat a placed fold",
        path: &to,
    })?;
    let freed = counted.fold_placed(
        name,
        fold.parent.as_deref(),
        meta.ino(),
        meta.blocks() * 512,
    );
    let mut gone = vec![aside];
    gone.extend(take_out(root, dir, &freed)?);
    Ok(Placed::Yes(gone))
}

/// Takes the files `names` and their indexes out of the store. Answers their names in
/// `merging/`, which the caller unlinks with no lock held.
pub fn take_out(root: &DeltaRoot, dir: &VersionsDir, names: &[String]) -> Result<Vec<PathBuf>> {
    let mut gone = Vec::new();
    for name in names {
        remove_name(&dir.file(&index_name(name)))?;
        gone.extend(dir.stage_removal(root, name)?);
    }
    Ok(gone)
}

#[cfg(test)]
#[path = "fold.test.rs"]
mod tests;
