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
use crate::hold::OWNER;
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

/// Removes every partial fold in `merging/`: a fold that died there never reached its hold.
pub fn sweep_merging(root: &DeltaRoot) -> Result<Vec<String>> {
    let merging = root.merging();
    let mut removed = Vec::new();
    for name in names(&merging)? {
        remove_name(&merging.join(&name))?;
        removed.push(name);
    }
    Ok(removed)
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
        if fs::metadata(dir.join(OWNER)).is_ok() {
            continue;
        }
        let modified = fs::symlink_metadata(&dir)
            .and_then(|m| m.modified())
            .unwrap_or(now);
        if now.duration_since(modified).unwrap_or_default() < guard {
            continue;
        }
        remove_tree(&dir)?;
        removed.push(name);
    }
    Ok(removed)
}

/// Removes every pin: at the driver's start no publication reads one.
pub fn sweep_pins(root: &DeltaRoot) -> Result<Vec<String>> {
    let pins = root.pins();
    let mut removed = Vec::new();
    for name in names(&pins)? {
        remove_tree(&pins.join(&name))?;
        removed.push(name);
    }
    Ok(removed)
}

/// Removes the temporary names in `dir` (an index write, a symlink, a device record that a crash
/// cut short); the names they would have replaced stand.
pub fn sweep_temporaries(dir: &Path) -> Result<Vec<String>> {
    let mut removed = Vec::new();
    for name in names(dir)? {
        if is_temporary(&name) {
            remove_name(&dir.join(&name))?;
            removed.push(name);
        }
    }
    Ok(removed)
}

/// The sweep of the driver's start: every partial fold, every pin, each hold whose owner is gone
/// (with no age guard: nothing captures before the driver starts), the directory of each VM for
/// which `has_run_directory` answers no, and the temporary names of the VM directories and holds
/// that stay.
pub fn sweep_at_start(
    root: &DeltaRoot,
    has_run_directory: impl Fn(&str) -> bool,
) -> Result<SweepReport> {
    let mut report = SweepReport {
        partial_folds: sweep_merging(root)?,
        pins: sweep_pins(root)?,
        holds: sweep_orphan_holds(root, Duration::ZERO, SystemTime::now())?,
        ..SweepReport::default()
    };
    for vm in names(&root.vms())? {
        let dir = root.vms().join(&vm);
        if has_run_directory(&vm) {
            report.temporaries.extend(sweep_temporaries(&dir)?);
        } else {
            remove_tree(&dir)?;
            report.vms.push(vm);
        }
    }
    for hold in names(&root.holds())? {
        report
            .temporaries
            .extend(sweep_temporaries(&root.holds().join(hold))?);
    }
    Ok(report)
}

#[cfg(test)]
#[path = "recovery.test.rs"]
mod tests;
