//! How a running VM comes to stand on what its store folded. The VMM is told nothing: the names
//! in the VM's directory change under it, and the writer of its next cut is made to look the
//! names below its parent up again. The files that a name gave up keep one more name in
//! `replaced/` until the next cut, so that the node frees their blocks and not the VMM.

use std::collections::BTreeSet;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use snafu::ResultExt;

use crate::chain::DiskChain;
use crate::cut::Drive;
use crate::error::{IoSnafu, Result};
use crate::names::{check_name, index_name, is_temporary, newest_writer_name, temporary_name};
use crate::root::{VmDir, create_dir, identity, link, remove_name, remove_tree, rename};
use crate::versions::dir::VersionsDir;

/// The directory of a VM that keeps one more name for each file its names gave up, under the
/// head of the newest cut at that time.
pub const REPLACED_DIR: &str = "replaced";

/// What the VM's directory took over from the store.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stood {
    /// The names that read another file now.
    pub exchanged: usize,
    /// The sealed names that no chain of the VM reaches any more, and that went.
    pub removed: usize,
    /// The files that got no name in `replaced/`: their blocks go when the VMM closes them.
    pub unkept: usize,
}

impl Stood {
    /// Whether anything changed below the VM's writer.
    pub fn changed(&self) -> bool {
        self.exchanged > 0 || self.removed > 0
    }
}

/// Lets the chain of `drive` stand on the chain that `head` heads in `store`. Where the VM's
/// chain does not hold `head`, nothing happens: the files above it are the guest's alone, and
/// no other chain has what they hold. `newest_cut` names the newest cut of the disk, which the
/// replaced files are kept under.
///
/// The caller holds the lock of the sandbox, and no move of the drive is open.
pub fn stand_on_store(
    drive: &Drive,
    store: &VersionsDir,
    head: &str,
    newest_cut: &str,
) -> Result<Stood> {
    check_name(newest_cut)?;
    let vm = drive.vm();
    let mut stood = Stood::default();
    let chain = drive.chain()?;
    if !chain.sealed().iter().any(|delta| delta.name == head) {
        return Ok(stood);
    }
    let kept = vm.file(REPLACED_DIR).join(newest_cut);
    // Oldest first: at each moment every name of the directory heads a whole chain.
    let below = DiskChain::from_head(store.path(), head)?;
    for delta in below.sealed().iter().rev() {
        let to = vm.file(&delta.name);
        let ours = identity(&to).ok().map(|(_, inode)| inode);
        if ours == Some(delta.inode) {
            continue;
        }
        if let Some(inode) = ours {
            keep(&to, &kept, inode, &mut stood);
        }
        let staged = vm.file(&temporary_name(&delta.name, "stand"));
        link(&store.file(&delta.name), &staged)?;
        rename(&staged, &to).inspect_err(|_| {
            let _ = fs::remove_file(&staged);
        })?;
        remove_name(&vm.file(&index_name(&delta.name)))?;
        stood.exchanged += 1;
    }
    // The directory and not the chain as it was: a kill after the exchange leaves names that
    // no chain has any more, and a later placement would take one of them for the VM's chain.
    let reached = reached_names(vm)?;
    for name in sealed_names(vm)? {
        if reached.contains(&name) {
            continue;
        }
        let path = vm.file(&name);
        if let Ok((_, inode)) = identity(&path) {
            keep(&path, &kept, inode, &mut stood);
        }
        remove_name(&path)?;
        remove_name(&vm.file(&index_name(&name)))?;
        stood.removed += 1;
    }
    if stood.changed() {
        // The index of the writer's parent names the old inodes: the next cut makes it first.
        if let Some(parent) = drive.chain()?.head() {
            remove_name(&vm.file(&index_name(&parent.name)))?;
        }
    }
    Ok(stood)
}

/// Gives the file at `path` one more name, `<kept>/<inode>`. No room for it is no error: the
/// fold is placed all the same, and the caller is told.
fn keep(path: &Path, kept: &Path, inode: u64, stood: &mut Stood) {
    let to = kept.join(inode.to_string());
    if fs::symlink_metadata(&to).is_ok() {
        return;
    }
    let made = kept
        .parent()
        .map_or(Ok(()), |replaced| create_dir(replaced, 0o700))
        .and_then(|()| create_dir(kept, 0o700))
        .and_then(|()| link(path, &to));
    if made.is_err() {
        stood.unkept += 1;
    }
}

/// Every name that the chain of a writer of the VM reaches, whichever drive it serves.
fn reached_names(vm: &VmDir) -> Result<BTreeSet<String>> {
    let mut drives = BTreeSet::new();
    for name in names(vm)? {
        if let Some(index) = drive_of_writer(&name) {
            drives.insert(index);
        }
    }
    let mut reached = BTreeSet::new();
    for index in drives {
        let writer = newest_writer_name(vm.path(), index);
        let chain = DiskChain::from_writer(vm.path(), &writer)?;
        reached.extend(chain.sealed().iter().map(|delta| delta.name.clone()));
    }
    Ok(reached)
}

/// The drive whose writer `name` is: `drive-<i>.cow` or `drive-<i>.<g>.cow`.
fn drive_of_writer(name: &str) -> Option<u32> {
    let rest = name.strip_prefix("drive-")?.strip_suffix(".cow")?;
    let index = rest.split('.').next()?;
    let drive: u32 = index.parse().ok()?;
    crate::names::is_writer_of(name, drive).then_some(drive)
}

/// The sealed deltas of the VM's drives that its directory names: `<name>.d<i>.cow` and
/// `<name>.d<i>.<attempt>.cow`. Any other file is not a disk's: the writer and the layers of the
/// guest's memory end in `.cow` as well, and no chain of a drive reaches them.
fn sealed_names(vm: &VmDir) -> Result<Vec<String>> {
    Ok(names(vm)?
        .into_iter()
        .filter(|name| !name.starts_with("drive-") && is_sealed_of_a_drive(name))
        .collect())
}

fn is_sealed_of_a_drive(name: &str) -> bool {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let Some(rest) = name.strip_suffix(".cow") else {
        return false;
    };
    let mut parts = rest.rsplit('.');
    let drive = |part: &str| part.strip_prefix('d').is_some_and(digits);
    match (parts.next(), parts.next()) {
        (Some(last), _) if drive(last) => true,
        (Some(attempt), Some(before)) => digits(attempt) && drive(before),
        _ => false,
    }
}

/// The regular files of the VM's directory, temporary names left out.
fn names(vm: &VmDir) -> Result<Vec<String>> {
    let mut names = Vec::new();
    let entries = fs::read_dir(vm.path()).context(IoSnafu {
        op: "list a VM's directory",
        path: vm.path(),
    })?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !is_temporary(&name) && entry.file_type().is_ok_and(|kind| kind.is_file()) {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

/// Removes each directory of `replaced/` that is not kept under one of `newest_cuts`: after a
/// cut the VMM has the old files closed, and the node frees them here. Answers the directories
/// to remove with no lock held, renamed aside into `merging`.
pub fn release_replaced(vm: &VmDir, merging: &Path, newest_cuts: &[&str]) -> Result<Vec<PathBuf>> {
    let replaced = vm.file(REPLACED_DIR);
    let Ok(entries) = fs::read_dir(&replaced) else {
        return Ok(Vec::new());
    };
    let mut gone = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if newest_cuts.contains(&name.as_str()) {
            continue;
        }
        let aside = merging.join(temporary_name(&name, "replaced"));
        match rename(&entry.path(), &aside) {
            Ok(()) => gone.push(aside),
            // Another file system, or no room for the name: remove it where it is.
            Err(_) => remove_tree(&entry.path())?,
        }
    }
    Ok(gone)
}

/// The blocks that the files in `replaced/` hold, each file once: space that the store's
/// sandbox takes until its next cut.
pub fn replaced_bytes(vm: &VmDir) -> u64 {
    let mut seen = BTreeSet::new();
    let mut bytes = 0;
    let Ok(cuts) = fs::read_dir(vm.file(REPLACED_DIR)) else {
        return 0;
    };
    for cut in cuts.flatten() {
        let Ok(files) = fs::read_dir(cut.path()) else {
            continue;
        };
        for file in files.flatten() {
            if let Ok(meta) = file.metadata()
                && seen.insert(meta.ino())
            {
                bytes += meta.blocks() * 512;
            }
        }
    }
    bytes
}

#[cfg(test)]
#[path = "stand.test.rs"]
mod tests;
