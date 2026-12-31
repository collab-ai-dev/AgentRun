//! Where a VMM reaches a capture's files: `capture/` of the VM's delta directory, which its
//! ruleset grants and which is on the checkpoint's filesystem ([`same_filesystem`]), so nothing a
//! capture writes crosses filesystems, wherever the system directory is.
//!
//! The directory is user 0's, mode `0700`. The node lends it, emptied, to the VMM's account for
//! one capture's request alone ([`lend`]) and takes it back to user 0 once the request answered
//! ([`take_back`]). It serves two forms:
//!
//! - A VMM that makes its outputs itself (Cloud Hypervisor) makes them there, and each moves into
//!   the checkpoint by a rename. The node takes the directory back before it moves anything:
//!   while the account owns the directory it may rename and replace entries, so a check followed
//!   by a move could check one file and move another. [`take`] then moves each named file into
//!   the checkpoint and checks the moved entry there: a regular file with one link, owned by the
//!   VMM's account, given back to user 0. Anything else the VMM made is removed.
//! - A VMM that opens outputs the node made (Firecracker) writes each through a hard link the
//!   node makes there of a file it made empty in the checkpoint and gave to the VMM's account; the
//!   VMM makes nothing there. Once the request answered the node takes the directory back and
//!   [`clear`]s it: the links go, and the files they name stay in the checkpoint.

use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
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

/// What a VMM was to make under a name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Made {
    /// A regular file with no other name.
    File,
    /// A socket.
    Socket,
}

/// Refuses `path`, which only the node can change now, unless it is what the VMM of user
/// `made_by` was to make there.
pub(super) fn check_made(path: &Path, made: Made, made_by: u32) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    let kind = meta.file_type();
    let as_asked = match made {
        // Another name of a file would stay the VMM's to write to.
        Made::File => kind.is_file() && meta.nlink() == 1,
        Made::Socket => kind.is_socket(),
    };
    if as_asked && meta.uid() == made_by {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!(
            "{} is not the {made:?} the VMM of user {made_by} was to make (a {kind:?} of user {} \
             with {} links)",
            path.display(),
            meta.uid(),
            meta.nlink()
        ),
    ))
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
            check_made(&to, Made::File, made_by)?;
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

/// Whether `dir` and `other` are on one filesystem, so a file of one moves or links into the
/// other.
pub fn same_filesystem(dir: &Path, other: &Path) -> io::Result<bool> {
    Ok(fs::metadata(dir)?.dev() == fs::metadata(other)?.dev())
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
