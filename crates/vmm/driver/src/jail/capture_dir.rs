//! Where a VMM makes a capture's files: `capture/` of each of its delta directories, on the
//! checkpoint's filesystem, so each file moves into the checkpoint by a rename.
//!
//! The directory is user 0's, mode `0700`. The node lends it, emptied, to the VMM's account for
//! one capture's request alone ([`lend`]) and takes it back to user 0 before it moves anything
//! ([`take_back`]): while the account owns the directory it may rename and replace entries, so a
//! check followed by a move could check one file and move another. [`take`] then moves each named
//! file into the checkpoint and checks the moved entry there: a regular file with one link,
//! owned by the VMM's account, given back to user 0. Anything else the VMM made is removed.

use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// The directory's name in a delta directory.
pub const CAPTURE_DIR: &str = "capture";
/// Its mode: its owner's alone.
pub const CAPTURE_DIR_MODE: u32 = 0o700;

/// Makes `dir` this process's own directory, mode [`CAPTURE_DIR_MODE`]; one already there keeps
/// what it holds. A file of that name is refused.
pub fn make(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    match fs::DirBuilder::new().mode(CAPTURE_DIR_MODE).create(dir) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            if !fs::symlink_metadata(dir)?.is_dir() {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("{} is not a directory", dir.display()),
                ));
            }
        }
        Err(error) => return Err(error),
    }
    fs::set_permissions(dir, fs::Permissions::from_mode(CAPTURE_DIR_MODE))
}

/// Lends `dir` to the VMM's account `owner` (user, group) for one capture, emptied first: only
/// it may make files there, where its ruleset lets it, or open what the node links in, until
/// [`take_back`]. A node that is not user 0, whose VMMs run as itself, lends nothing (`None`).
pub fn lend(dir: &Path, owner: Option<(u32, u32)>) -> io::Result<()> {
    clear(dir)?;
    match owner {
        Some((uid, gid)) => std::os::unix::fs::chown(dir, Some(uid), Some(gid)),
        None => Ok(()),
    }
}

/// Takes `dir` back from the VMM it was lent to (`owner`): user 0's again, so the VMM can make
/// nothing more there.
pub fn take_back(dir: &Path, owner: Option<(u32, u32)>) -> io::Result<()> {
    match owner {
        Some(_) => std::os::unix::fs::chown(dir, Some(0), Some(0)),
        None => Ok(()),
    }
}

/// Moves each of `names`, which the VMM of user `made_by` made in `dir` (taken back first), into
/// `into`, which only the node writes, and checks it there: the rename moves the entry the VMM
/// left, never what a link of it names, and once moved the VMM cannot replace it. A file that
/// is not regular, has another name, or is not `made_by`'s is refused; a name `into` holds is
/// refused, so nothing the node wrote is replaced. Each moved file becomes user 0's where
/// `give_back`. A refusal removes every name moved; either way `dir` is emptied.
pub fn take(
    dir: &Path,
    into: &Path,
    names: &[&str],
    made_by: u32,
    give_back: bool,
) -> io::Result<()> {
    let mut moved: Vec<PathBuf> = Vec::with_capacity(names.len());
    let taken = (|| -> io::Result<()> {
        for name in names {
            let to = into.join(name);
            if fs::symlink_metadata(&to).is_ok() {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("the checkpoint already holds {}", to.display()),
                ));
            }
            fs::rename(dir.join(name), &to).map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!("take {name} from {}: {error}", dir.display()),
                )
            })?;
            moved.push(to.clone());
            let meta = fs::symlink_metadata(&to)?;
            if !meta.file_type().is_file() || meta.nlink() != 1 || meta.uid() != made_by {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    format!(
                        "{} is not a file the VMM of user {made_by} made (a {:?} of user {} with \
                         {} links)",
                        to.display(),
                        meta.file_type(),
                        meta.uid(),
                        meta.nlink()
                    ),
                ));
            }
            if give_back {
                std::os::unix::fs::chown(&to, Some(0), Some(0))?;
            }
        }
        Ok(())
    })();
    if taken.is_err() {
        for path in &moved {
            let _ = fs::remove_file(path);
        }
    }
    let cleared = clear(dir);
    taken.and(cleared)
}

/// Removes everything in `dir`: what a refused or failed capture left, what its VMM made there
/// beside the capture's files, or the links a capture lent.
pub fn clear(dir: &Path) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        let removed = if entry.file_type()?.is_dir() {
            fs::remove_dir_all(&path)
        } else {
            fs::remove_file(&path)
        };
        match removed {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "capture_dir.test.rs"]
mod tests;
