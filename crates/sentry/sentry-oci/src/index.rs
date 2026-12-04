//! The guest index: each container's sentry (not a keeper) named in
//! `/run/agentrun-sentry-index/<waiting parent PID>` by `pid=`, `container=`, `socket=` and `log=`
//! lines, written to `.<pid>.partial` and renamed, so a reader sees a whole entry or none.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write as _};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;

use crate::error::{Error, IoContext, io, refused};

/// The index's directory.
pub const INDEX_DIR: &str = agentrun_sentry_control::INDEX_DIR;

/// One entry of the index, as its readers parse it.
pub use agentrun_sentry_control::IndexEntry;

/// An entry's lines, refused where a field holds a line break.
fn text_of(entry: &IndexEntry) -> Result<String, Error> {
    entry
        .text()
        .ok_or_else(|| refused("an index field holds a line break"))
}

/// The index at a directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuestIndex {
    pub dir: PathBuf,
}

impl GuestIndex {
    /// The index at `dir`.
    pub fn at(dir: impl Into<PathBuf>) -> GuestIndex {
        GuestIndex { dir: dir.into() }
    }

    /// Writes an entry: the first writer makes the directory (mode 0755); the entry is a file of
    /// mode 0644 written to `.<pid>.partial` and renamed.
    pub fn write(&self, entry: &IndexEntry) -> Result<(), Error> {
        let text = text_of(entry)?;
        match fs::DirBuilder::new().mode(0o755).create(&self.dir) {
            Ok(()) => fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o755))
                .io_context(|| format!("chmod {}", self.dir.display()))?,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {}
            Err(e) => return Err(io(format!("mkdir {}", self.dir.display()), e)),
        }
        let partial = self.dir.join(format!(".{}.partial", entry.pid));
        let mut f = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o644)
            .open(&partial)
            .io_context(|| format!("open {}", partial.display()))?;
        f.write_all(text.as_bytes())
            .io_context(|| format!("write {}", partial.display()))?;
        drop(f);
        fs::set_permissions(&partial, fs::Permissions::from_mode(0o644))
            .io_context(|| format!("chmod {}", partial.display()))?;
        let path = self.dir.join(entry.pid.to_string());
        fs::rename(&partial, &path).io_context(|| format!("rename {}", path.display()))
    }

    /// Removes the entry of a PID; a missing one is no error.
    pub fn remove(&self, pid: i32) -> Result<(), Error> {
        let path = self.dir.join(pid.to_string());
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io(format!("remove {}", path.display()), e)),
        }
    }

    /// The entries by rising PID whose file name is their `pid=` and whose process's first
    /// argument ends in `agentrun-sentry`: an entry that a crashed launcher left is passed over.
    pub fn list(&self, first_argument: impl Fn(i32) -> Option<Vec<u8>>) -> Vec<IndexEntry> {
        agentrun_sentry_control::SentryIndex::at(&self.dir).list(first_argument)
    }
}

#[cfg(test)]
#[path = "index.test.rs"]
mod tests;
