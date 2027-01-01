//! The files that writers stage in a store before an object has its name there.
//!
//! A writer holds an exclusive lock on its staged file, and an interrupted one leaves the file for
//! the next to resume from. Where no next one comes, the store's sweep takes the file away. The
//! process that writes and the one that sweeps agree through the lock alone.

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rustix::fs::{FlockOperation, flock};

/// The staging directory inside a store directory.
pub const STAGING_DIR: &str = ".staging";

const COPYING: &str = ".copying";

/// The mark beside a staged file that a whole copy into it began and was not checked.
pub fn copying_mark(staged: &Path) -> PathBuf {
    let mut name = staged.as_os_str().to_owned();
    name.push(COPYING);
    PathBuf::from(name)
}

/// One staged file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StagedFile {
    pub path: PathBuf,
    /// Its bytes on disk.
    pub bytes: u64,
    /// When it was last written.
    pub written: SystemTime,
    /// The filesystem that holds it.
    pub device: u64,
}

/// What is staged in the store directory `dir`; nothing where its staging cannot be read.
pub fn staged_in(dir: &Path) -> Vec<StagedFile> {
    let Ok(entries) = fs::read_dir(dir.join(STAGING_DIR)) else {
        return Vec::new();
    };
    let listed = entries.flatten().filter_map(|entry| {
        let meta = entry.metadata().ok().filter(fs::Metadata::is_file)?;
        let name = entry.file_name();
        if name.to_str().is_none_or(|name| name.ends_with(COPYING)) {
            return None;
        }
        Some(StagedFile {
            path: entry.path(),
            bytes: meta.blocks().saturating_mul(512),
            written: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            device: meta.dev(),
        })
    });
    listed.collect()
}

/// Whether `file` is the one at `path` now.
pub fn is_at(file: &File, path: &Path) -> io::Result<bool> {
    let held = file.metadata()?;
    match fs::metadata(path) {
        Ok(named) => Ok((named.dev(), named.ino()) == (held.dev(), held.ino())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

/// Removes the staged file at `path` unless a writer holds it; answers whether it did.
pub fn remove_staged(path: &Path) -> io::Result<bool> {
    let file = match OpenOptions::new().write(true).open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error),
    };
    match flock(&file, FlockOperation::NonBlockingLockExclusive) {
        Ok(()) => {}
        Err(rustix::io::Errno::WOULDBLOCK) => return Ok(false),
        Err(error) => return Err(error.into()),
    }
    // The last writer may have given it its name in the store before the lock.
    if !is_at(&file, path)? {
        return Ok(false);
    }
    // Cut before its mark goes: a stop in between leaves no unchecked byte without one.
    file.set_len(0)?;
    match fs::remove_file(copying_mark(path)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    fs::remove_file(path)?;
    Ok(true)
}

#[cfg(test)]
#[path = "staged.test.rs"]
mod tests;
