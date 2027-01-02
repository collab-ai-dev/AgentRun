//! Recovery and release: what the driver's start and the lifecycle sweep remove.
//!
//! | Event | What goes |
//! |---|---|
//! | The driver starts | The directory of each VM with no run directory, each hold whose owner is gone, every pin, every partial fold |
//! | The lifecycle sweep | Each hold whose `.owner` is gone, once older than the orphan age guard |
//!
//! Each remover frees only what it linked. A delta's bytes go when its last link goes.

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use snafu::ResultExt;

use crate::error::{IoSnafu, Result};
use crate::hold::{OWNER, remove_pin};
use crate::names::is_temporary;
use crate::root::{DeltaRoot, remove_name, remove_tree};

/// What a sweep removed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SweepReport {
    /// Partial folds removed from `merging/`.
    pub partial_folds: Vec<String>,
    /// Holds whose owner was gone.
    pub holds: Vec<String>,
    /// Pins removed.
    pub pins: Vec<String>,
    /// VM directories with no run directory.
    pub vms: Vec<String>,
    /// Temporary names (an index or a link that a crash cut short).
    pub temporaries: Vec<String>,
    /// What could not be removed or listed, each with its error. The sweep went on past it.
    pub failed: Vec<String>,
}

/// The names in `dir`; a missing directory has none.
fn names(dir: &Path) -> Result<Vec<String>> {
    match fs::read_dir(dir) {
        Ok(entries) => Ok(entries
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(error).context(IoSnafu {
            op: "list a directory",
            path: dir,
        }),
    }
}

/// Removes a name of a swept directory, whatever it is: a file, a symlink or a tree.
fn remove_any(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => remove_tree(path),
        _ => remove_name(path),
    }
}

/// Removes everything in `merging/`: a fold that died there never reached its hold, and an
/// import that was staged there as a directory never reached its place.
pub fn sweep_merging(root: &DeltaRoot) -> Result<Vec<String>> {
    let mut failed = Vec::new();
    let removed = sweep_dir(&root.merging(), |_| false, remove_any, &mut failed);
    match failed.pop() {
        None => Ok(removed),
        Some(reason) => crate::error::SweepSnafu { reason }.fail(),
    }
}

/// Whether the directory that `.owner` of the hold or pin `dir` names exists.
fn is_owned(dir: &Path) -> bool {
    fs::metadata(dir.join(OWNER)).is_ok()
}

/// Removes each name of `dir` that `stays` does not keep with `remove` and goes on past one that
/// fails, which `failed` then names: one name that does not go must not keep the rest.
fn sweep_dir(
    dir: &Path,
    stays: impl Fn(&Path) -> bool,
    remove: impl Fn(&Path) -> Result<()>,
    failed: &mut Vec<String>,
) -> Vec<String> {
    let listed = match names(dir) {
        Ok(listed) => listed,
        Err(error) => {
            failed.push(error.to_string());
            return Vec::new();
        }
    };
    let mut removed = Vec::new();
    for name in listed {
        let path = dir.join(&name);
        if stays(&path) {
            continue;
        }
        match remove(&path) {
            Ok(()) => removed.push(name),
            Err(error) => failed.push(error.to_string()),
        }
    }
    removed
}

/// Removes each hold whose `.owner` names a checkpoint directory that does not exist, once the
/// hold is older than `guard` (a capture holds its deltas before it publishes its directory).
pub fn sweep_orphan_holds(
    root: &DeltaRoot,
    guard: Duration,
    now: SystemTime,
) -> Result<Vec<String>> {
    let holds = root.holds();
    let mut removed = Vec::new();
    for name in names(&holds)? {
        let dir = holds.join(&name);
        if is_owned(&dir) {
            continue;
        }
        let modified = fs::symlink_metadata(&dir)
            .and_then(|m| m.modified())
            .unwrap_or(now);
        if now.duration_since(modified).unwrap_or_default() < guard {
            continue;
        }
        // A hold that does not go is asked again by the next sweep; the others go now.
        if remove_tree(&dir).is_ok() {
            removed.push(name);
        }
    }
    Ok(removed)
}

/// Removes the temporary names in `dir` (an index write, a symlink, a device record, a directory
/// of fetched objects that a crash cut short); the names they would have replaced stand.
pub fn sweep_temporaries(dir: &Path) -> Result<Vec<String>> {
    let mut removed = Vec::new();
    for name in names(dir)? {
        if is_temporary(&name) {
            remove_any(&dir.join(&name))?;
            removed.push(name);
        }
    }
    Ok(removed)
}

/// The sweep of the driver's start: everything in `merging/`, each pin with the base it retains
/// and each hold whose owner is gone (with no age guard: nothing captures before the driver
/// starts; the pin of a publication that goes on after a restart stays), the directory of each
/// VM for which `has_run_directory` answers no, and the temporary names of the VM directories and
/// holds that stay. It goes on past what it cannot remove or list and names it in the report:
/// one name that does not go must not keep every later start from the rest.
pub fn sweep_at_start(root: &DeltaRoot, has_run_directory: impl Fn(&str) -> bool) -> SweepReport {
    let mut failed = Vec::new();
    let mut report = SweepReport {
        partial_folds: sweep_dir(&root.merging(), |_| false, remove_any, &mut failed),
        pins: sweep_dir(&root.pins(), is_owned, remove_pin, &mut failed),
        ..SweepReport::default()
    };
    match sweep_orphan_holds(root, Duration::ZERO, SystemTime::now()) {
        Ok(holds) => report.holds = holds,
        Err(error) => failed.push(error.to_string()),
    }
    let vms = names(&root.vms()).unwrap_or_else(|error| {
        failed.push(error.to_string());
        Vec::new()
    });
    for vm in vms {
        let dir = root.vms().join(&vm);
        if has_run_directory(&vm) {
            match sweep_temporaries(&dir) {
                Ok(names) => report.temporaries.extend(names),
                Err(error) => failed.push(error.to_string()),
            }
        } else {
            match remove_tree(&dir) {
                Ok(()) => report.vms.push(vm),
                Err(error) => failed.push(error.to_string()),
            }
        }
    }
    let holds = names(&root.holds()).unwrap_or_else(|error| {
        failed.push(error.to_string());
        Vec::new()
    });
    for hold in holds {
        match sweep_temporaries(&root.holds().join(hold)) {
            Ok(names) => report.temporaries.extend(names),
            Err(error) => failed.push(error.to_string()),
        }
    }
    report.failed = failed;
    report
}

#[cfg(test)]
#[path = "recovery.test.rs"]
mod tests;
