//! Data directories, their delta roots, and the directories under a delta root.
//!
//! A data directory also holds `flat-memory/`, the image directories of its flat memory images,
//! `memory-parts/`, the filled parts of memory chains, and `retained-bases/`, the file bases
//! pins retain.
//!
//! | Directory | Holds |
//! |---|---|
//! | `vms/<backend id>/` | One VM's chain directory: its writers, its bases' names, a link of each sealed delta of its chains, their indexes and folds |
//! | `holds/<name>/` | A hold: a link of each sealed delta of one checkpoint's chains, the device record a chain stands on, and `.owner` |
//! | `pins/<name>/` | A pin: the chain of one cut, which a publication reads while the cut's VM may end |
//! | `merging/` | A fold while it is written |
//! | `device-bases/` | The descriptors of served bases |
//!
//! Only the node lists or passes through `holds/`, `pins/` and `merging/` (mode `0700`).

use std::fs;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use snafu::ResultExt;

use crate::error::{IoSnafu, LinkLimitSnafu, Result, is_errno};
use crate::names::{check_name, temporary_name};

/// The directory of a data directory that holds the file bases pins retain.
pub(crate) const RETAINED: &str = "retained-bases";

/// One data directory of the node: a shard on one disk, with its delta root `deltas/` and the
/// file bases pins retain, `retained-bases/`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DataDirectory {
    path: PathBuf,
}

impl DataDirectory {
    /// The data directory at `path`, created if absent.
    pub fn open(path: &Path) -> Result<Self> {
        create_dir(path, 0o755)?;
        Ok(DataDirectory {
            path: path.to_path_buf(),
        })
    }

    /// The directory's path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The delta root of the data directory, created if absent.
    pub fn delta_root(&self) -> Result<DeltaRoot> {
        DeltaRoot::open(&self.path.join("deltas"))
    }

    /// The directory of the file bases pins retain, created if absent.
    pub fn retained_bases(&self) -> Result<PathBuf> {
        let path = self.path.join(RETAINED);
        create_dir(&path, 0o700)?;
        Ok(path)
    }

    /// The part store, `memory-parts/`, created if absent: the filled parts of memory chains,
    /// sealed layers that every VMM restoring over one reads through a hard link.
    pub fn memory_parts(&self) -> Result<PathBuf> {
        let path = self.path.join("memory-parts");
        create_dir(&path, 0o755)?;
        Ok(path)
    }

    /// The directory of the flat memory images, `flat-memory/`, created if absent: one image
    /// directory each, which every VMM restoring from it reads through a hard link.
    pub fn flat_memory(&self) -> Result<PathBuf> {
        let path = self.path.join("flat-memory");
        create_dir(&path, 0o755)?;
        Ok(path)
    }
}

/// A delta root: `vms/`, `holds/`, `pins/`, `merging/`, `device-bases/`, `versions/` and, once
/// a disk version came from elsewhere, `imports/`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeltaRoot {
    path: PathBuf,
}

impl DeltaRoot {
    /// The delta root at `path`, its directories created if absent.
    pub fn open(path: &Path) -> Result<Self> {
        // Every VMM passes through these two to its own directory, and none lists the others.
        shared_dir(path)?;
        shared_dir(&path.join("vms"))?;
        for private in ["holds", "pins", "merging", "device-bases", "versions"] {
            create_dir(&path.join(private), 0o700)?;
        }
        Ok(DeltaRoot {
            path: path.to_path_buf(),
        })
    }

    /// The root's path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `holds/`.
    pub fn holds(&self) -> PathBuf {
        self.path.join("holds")
    }

    /// `pins/`.
    pub fn pins(&self) -> PathBuf {
        self.path.join("pins")
    }

    /// `merging/`.
    pub fn merging(&self) -> PathBuf {
        self.path.join("merging")
    }

    /// `versions/`, created if absent: the stores of the sandboxes that keep disk versions,
    /// one directory each. No VMM's rules name it: a VMM reads the links of its own `vms/<vm>/`.
    pub fn versions(&self) -> Result<PathBuf> {
        let path = self.path.join(crate::versions::VERSIONS_DIR);
        create_dir(&path, 0o700)?;
        Ok(path)
    }

    /// `vms/`.
    pub fn vms(&self) -> PathBuf {
        self.path.join("vms")
    }

    /// The chain directory of the VM `backend_id`, created if absent.
    pub fn vm(&self, backend_id: &str) -> Result<VmDir> {
        check_name(backend_id)?;
        let path = self.vms().join(backend_id);
        create_dir(&path, 0o755)?;
        Ok(VmDir { path })
    }
}

/// A VM's chain directory, `vms/<backend id>/`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct VmDir {
    path: PathBuf,
}

impl VmDir {
    /// The VM directory at `path`, which exists.
    pub fn at(path: &Path) -> Self {
        VmDir {
            path: path.to_path_buf(),
        }
    }

    /// The directory's path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The path of `name` in the directory.
    pub fn file(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    /// Removes the directory and every name in it, once its VMM exited. Each delta's bytes go
    /// with its last link.
    pub fn remove(self) -> Result<()> {
        remove_tree(&self.path)
    }
}

/// Creates `path` with `mode` if it does not exist.
pub(crate) fn create_dir(path: &Path, mode: u32) -> Result<()> {
    match fs::DirBuilder::new().mode(mode).create(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && path.is_dir() => Ok(()),
        Err(error) => Err(error).context(IoSnafu {
            op: "create a directory",
            path,
        }),
    }
}

/// Creates `path` as a directory that others pass through and do not list, or gives it that mode.
fn shared_dir(path: &Path) -> Result<()> {
    const MODE: u32 = 0o711;
    create_dir(path, MODE)?;
    let context = |op| IoSnafu { op, path };
    let meta = fs::metadata(path).context(context("stat"))?;
    if meta.permissions().mode() & 0o777 == MODE {
        return Ok(());
    }
    fs::set_permissions(path, fs::Permissions::from_mode(MODE)).context(context("set the mode of"))
}

/// Removes a directory tree; a missing one is removed already.
pub(crate) fn remove_tree(path: &Path) -> Result<()> {
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context(IoSnafu {
            op: "remove a directory",
            path,
        }),
    }
}

/// Removes a name; a missing one is removed already.
pub(crate) fn remove_name(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context(IoSnafu {
            op: "remove a name",
            path,
        }),
    }
}

/// Hard-links `from` as `to`. A file at the filesystem's link limit refuses with its own
/// retryable error.
pub(crate) fn link(from: &Path, to: &Path) -> Result<()> {
    match fs::hard_link(from, to) {
        Ok(()) => Ok(()),
        Err(error) if is_errno(&error, rustix::io::Errno::MLINK) => {
            LinkLimitSnafu { path: from }.fail()
        }
        Err(error) => Err(error).context(IoSnafu {
            op: "link",
            path: to,
        }),
    }
}

/// Hard-links `from` as `to`, unless `to` is already that file.
pub(crate) fn link_once(from: &Path, to: &Path) -> Result<()> {
    if let (Ok(a), Ok(b)) = (fs::metadata(from), fs::symlink_metadata(to))
        && a.dev() == b.dev()
        && a.ino() == b.ino()
    {
        return Ok(());
    }
    link(from, to)
}

/// Renames `from` onto `to`, replacing it.
pub(crate) fn rename(from: &Path, to: &Path) -> Result<()> {
    fs::rename(from, to).context(IoSnafu {
        op: "rename",
        path: to,
    })
}

/// Points the symlink `link` at `target`, replacing it whole: a reader sees the old target or
/// the new one.
pub(crate) fn point_symlink(link: &Path, target: &Path) -> Result<()> {
    let dir = link.parent().unwrap_or(Path::new("."));
    let name = link
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let staged = dir.join(temporary_name(&name, "link"));
    std::os::unix::fs::symlink(target, &staged).context(IoSnafu {
        op: "create a symlink",
        path: &staged,
    })?;
    rename(&staged, link).inspect_err(|_| {
        let _ = fs::remove_file(&staged);
    })
}

/// The (device, inode) of the file `path` names, following symlinks.
pub(crate) fn identity(path: &Path) -> Result<(u64, u64)> {
    let meta = fs::metadata(path).context(IoSnafu { op: "stat", path })?;
    Ok((meta.dev(), meta.ino()))
}

/// Gives a sealed delta mode 0440: readable by the owner and the group every VMM reads.
pub(crate) fn make_read_only(path: &Path) -> Result<()> {
    fs::set_permissions(path, fs::Permissions::from_mode(0o440)).context(IoSnafu {
        op: "set a sealed delta's mode",
        path,
    })
}

#[cfg(test)]
#[path = "root.test.rs"]
mod tests;
