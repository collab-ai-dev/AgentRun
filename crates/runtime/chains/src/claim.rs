//! The claim of a directory for one boot of the host.
//!
//! Nothing in a file tells the bytes that reached the disk before a reset of the host from those
//! that did not: a file can have its whole length and pages of zeros. A directory whose files are
//! trusted without being read again (a cache of decoded images, formatted bases, versions of a
//! disk) is therefore claimed for the boot that wrote it, and discarded whole by the first
//! process of another boot, before anything lists or opens it.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use snafu::ResultExt;

use crate::error::{IoSnafu, Result};
use crate::names::temporary_name;
use crate::root::{remove_tree, rename};

/// The file of a claimed directory that names the boot which wrote the rest.
pub const BOOT_FILE: &str = ".boot";

/// What a claim found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Claimed {
    /// The directory is of this boot: nothing changed.
    Kept,
    /// The directory was of another boot, or of none: it was moved aside under `discarded`, and
    /// a fresh one of this boot stands in its place. The caller removes `discarded`, which may
    /// take long, off the path of its start ([`remove_discarded`]).
    Discarded {
        /// Where the directory of the other boot is now.
        discarded: PathBuf,
    },
    /// There was no directory: a fresh one of this boot stands.
    Fresh,
}

/// The name under which claim `n` moves `dir` aside, beside it.
fn discarded_path(dir: &Path, n: u32) -> PathBuf {
    let name = dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    dir.with_file_name(format!("{name}-discarded-{n}"))
}

/// Claims `dir` for the boot `boot` of the host. A directory of this boot is left as it is. One
/// of another boot, or with no boot named, is moved aside with one rename, and a fresh directory
/// with the same mode stands in its place. Run before anything lists, opens or fills `dir`.
pub fn claim_for_boot(dir: &Path, boot: &str) -> Result<Claimed> {
    let named = fs::read_to_string(dir.join(BOOT_FILE));
    if named.as_ref().is_ok_and(|text| text.trim() == boot) {
        return Ok(Claimed::Kept);
    }
    let mode = fs::metadata(dir).ok().map(|m| m.permissions().mode());
    let mut outcome = Claimed::Fresh;
    if mode.is_some() {
        let mut n = 0;
        let mut aside = discarded_path(dir, n);
        while fs::symlink_metadata(&aside).is_ok() {
            n += 1;
            aside = discarded_path(dir, n);
        }
        rename(dir, &aside)?;
        outcome = Claimed::Discarded { discarded: aside };
    }
    // The fresh directory appears whole, with its boot named: a stop before the rename leaves no
    // directory, which the next start claims as fresh.
    let parent = dir.parent().unwrap_or(Path::new("."));
    let name = dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let staged = parent.join(temporary_name(&name, "claim"));
    fs::create_dir_all(&staged).context(IoSnafu {
        op: "create a claimed directory",
        path: &staged,
    })?;
    let filled = fs::write(staged.join(BOOT_FILE), boot)
        .and_then(|()| match mode {
            Some(mode) => fs::set_permissions(&staged, fs::Permissions::from_mode(mode & 0o7777)),
            None => Ok(()),
        })
        .context(IoSnafu {
            op: "name the boot of a claimed directory",
            path: &staged,
        })
        .and_then(|()| rename(&staged, dir));
    if let Err(error) = filled {
        let _ = remove_tree(&staged);
        return Err(error);
    }
    Ok(outcome)
}

/// Removes every directory that a claim of `dir` moved aside, by this start or by one that was
/// stopped in the middle of the removal. Answers how many it removed.
pub fn remove_discarded(dir: &Path) -> Result<usize> {
    let parent = dir.parent().unwrap_or(Path::new("."));
    let prefix = discarded_path(dir, 0)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let prefix = prefix.trim_end_matches('0').to_owned();
    let entries = match fs::read_dir(parent) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => {
            return Err(error).context(IoSnafu {
                op: "list a directory",
                path: parent,
            });
        }
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let number = name.strip_prefix(&prefix);
        if number.is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
            remove_tree(&entry.path())?;
            removed += 1;
        }
    }
    Ok(removed)
}

#[cfg(test)]
#[path = "claim.test.rs"]
mod tests;
