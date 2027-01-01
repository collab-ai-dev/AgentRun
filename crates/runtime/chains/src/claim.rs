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

use snafu::{IntoError, ResultExt};

use crate::error::{IoSnafu, Result};
use crate::names::temporary_name;
use crate::root::{remove_tree, rename};

/// The file of a claimed directory that names the boot which wrote the rest. Whoever lists such a
/// directory passes over it.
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

/// What the name starts with under which a claim moves the entries of a directory aside that
/// cannot be renamed itself.
const DISCARDED_WITHIN: &str = ".discarded-";

/// What the name starts with under which a claim moves `dir` aside, beside it.
fn discarded_beside(dir: &Path) -> String {
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    format!("{name}-discarded-")
}

/// The first path in `parent` named `prefix` and a number where nothing stands.
fn free_path(parent: &Path, prefix: &str) -> PathBuf {
    let mut n = 0u32;
    loop {
        let path = parent.join(format!("{prefix}{n}"));
        if fs::symlink_metadata(&path).is_err() {
            return path;
        }
        n += 1;
    }
}

/// Where `dir` leads: a store may be a symbolic link to a directory of another disk, and the
/// link stays.
fn resolved(dir: &Path) -> PathBuf {
    fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf())
}

/// The boot that `dir` names, where it names one.
pub fn boot_of(dir: &Path) -> Option<String> {
    let named = fs::read_to_string(dir.join(BOOT_FILE)).ok()?;
    let named = named.trim();
    (!named.is_empty()).then(|| named.to_owned())
}

/// Names `boot` as the boot that wrote what `dir` holds.
pub fn name_boot(dir: &Path, boot: &str) -> Result<()> {
    let staged = dir.join(temporary_name(BOOT_FILE, "claim"));
    fs::write(&staged, boot)
        .context(IoSnafu {
            op: "name the boot of a directory",
            path: &staged,
        })
        .and_then(|()| rename(&staged, &dir.join(BOOT_FILE)))
}

/// Claims `dir` for the boot `boot` of the host. A directory of this boot is left as it is. One
/// of another boot, or with no boot named, is moved aside with one rename, and a fresh directory
/// with the same mode stands in its place. The root of a mounted filesystem cannot be renamed:
/// its entries are moved aside within it, one rename each, and it names the boot last. Run before
/// anything lists, opens or fills `dir`; two processes that share it claim it one after the other.
pub fn claim_for_boot(dir: &Path, boot: &str) -> Result<Claimed> {
    let dir = &resolved(dir);
    let is_kept = || boot_of(dir).is_some_and(|named| named == boot);
    if is_kept() {
        return Ok(Claimed::Kept);
    }
    let parent = dir.parent().unwrap_or(Path::new("."));
    // Another process may claim the same directory now: whoever comes second finds it claimed.
    let _turn = turn(parent)?;
    if is_kept() {
        return Ok(Claimed::Kept);
    }
    let mode = fs::metadata(dir).ok().map(|m| m.permissions().mode());
    let mut outcome = Claimed::Fresh;
    if mode.is_some() {
        let aside = free_path(parent, &discarded_beside(dir));
        match fs::rename(dir, &aside) {
            Ok(()) => outcome = Claimed::Discarded { discarded: aside },
            Err(error) if is_mounted(&error) => return claim_within(dir, boot),
            Err(error) => {
                return Err(error).context(IoSnafu {
                    op: "move a directory aside",
                    path: dir,
                });
            }
        }
    }
    // The fresh directory appears whole, with its boot named: a stop before the rename leaves no
    // directory, which the next start claims as fresh.
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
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

/// Claims `dir`, which guests that run may depend on, for the boot `boot` of the host: as
/// [`claim_for_boot`], but one that names no boot is kept, and named, unless the caller knows by
/// other means that the host `was_reset`. A lost name then costs no running guest its files.
pub fn claim_in_use(dir: &Path, boot: &str, was_reset: bool) -> Result<Claimed> {
    if !was_reset && boot_of(dir).is_none() && dir.is_dir() {
        name_boot(dir, boot)?;
        return Ok(Claimed::Kept);
    }
    claim_for_boot(dir, boot)
}

/// Waits for the turn to claim a directory in `parent`, and holds it until the answer is dropped.
fn turn(parent: &Path) -> Result<fs::File> {
    let failed = |op: &'static str| {
        move |error: std::io::Error| {
            IoSnafu {
                op,
                path: parent.to_path_buf(),
            }
            .into_error(error)
        }
    };
    fs::create_dir_all(parent).map_err(failed("create a directory"))?;
    let held = fs::File::open(parent).map_err(failed("open a directory"))?;
    held.lock()
        .map_err(failed("wait for the turn to claim a directory"))?;
    Ok(held)
}

/// Whether a directory was not renamed since a filesystem is mounted at it.
fn is_mounted(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::ResourceBusy | std::io::ErrorKind::CrossesDevices
    )
}

/// Claims `dir`, which stays where it is: a stop before it names the boot leaves the rest of its
/// entries to the next claim.
fn claim_within(dir: &Path, boot: &str) -> Result<Claimed> {
    let failed = |op: &'static str, path: &Path| {
        let path = path.to_path_buf();
        move |error: std::io::Error| IoSnafu { op, path }.into_error(error)
    };
    let aside = free_path(dir, DISCARDED_WITHIN);
    fs::create_dir(&aside).map_err(failed("create a directory for what is discarded", &aside))?;
    let listed = fs::read_dir(dir).map_err(failed("list a directory", dir))?;
    for entry in listed {
        let entry = entry.map_err(failed("list a directory", dir))?;
        let name = entry.file_name();
        // What an ext4 filesystem keeps for its checks is not the store's.
        if name == "lost+found" || name.to_string_lossy().starts_with(DISCARDED_WITHIN) {
            continue;
        }
        rename(&entry.path(), &aside.join(name))?;
    }
    name_boot(dir, boot)?;
    Ok(Claimed::Discarded { discarded: aside })
}

/// Removes every directory that a claim of `dir` moved aside, by this start or by one that was
/// stopped in the middle of the removal. Answers how many it removed.
pub fn remove_discarded(dir: &Path) -> Result<usize> {
    let dir = &resolved(dir);
    let parent = dir.parent().unwrap_or(Path::new("."));
    let beside = remove_numbered(parent, &discarded_beside(dir))?;
    Ok(beside + remove_numbered(dir, DISCARDED_WITHIN)?)
}

/// Removes each entry of `parent` named `prefix` and a number.
fn remove_numbered(parent: &Path, prefix: &str) -> Result<usize> {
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
        let number = name.strip_prefix(prefix);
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
