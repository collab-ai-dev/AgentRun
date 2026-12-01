//! The guest index: each container's sentry (not a keeper) named in
//! `/run/agentrun-sentry-index/<waiting parent PID>` by `pid=`, `container=`, `socket=` and `log=`
//! lines, written to `.<pid>.partial` and renamed, so a reader sees a whole entry or none.

use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write as _};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::error::{Error, IoContext, io, refused};

/// The index's directory.
pub const INDEX_DIR: &str = "/run/agentrun-sentry-index";

/// One entry of the index.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexEntry {
    pub pid: i32,
    pub container: String,
    pub socket: PathBuf,
    pub log: PathBuf,
}

impl IndexEntry {
    fn text(&self) -> Result<String, Error> {
        let socket = self.socket.to_string_lossy();
        let log = self.log.to_string_lossy();
        for field in [self.container.as_str(), &socket, &log] {
            if field.contains('\n') || field.contains('\r') {
                return Err(refused("an index field holds a line break"));
            }
        }
        Ok(format!(
            "pid={}\ncontainer={}\nsocket={socket}\nlog={log}\n",
            self.pid, self.container
        ))
    }

    /// Parses an entry's text; `None` when a field is missing.
    pub fn parse(text: &str) -> Option<IndexEntry> {
        let mut pid = None;
        let mut container = None;
        let mut socket = None;
        let mut log = None;
        for line in text.lines() {
            match line.split_once('=') {
                Some(("pid", v)) => pid = v.parse().ok(),
                Some(("container", v)) => container = Some(v.to_owned()),
                Some(("socket", v)) => socket = Some(PathBuf::from(v)),
                Some(("log", v)) => log = Some(PathBuf::from(v)),
                _ => {}
            }
        }
        Some(IndexEntry {
            pid: pid?,
            container: container?,
            socket: socket?,
            log: log?,
        })
    }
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
        let text = entry.text()?;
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
        let Ok(dir) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for item in dir.flatten() {
            let name = item.file_name();
            let Some(pid) = name.to_str().and_then(|n| n.parse::<i32>().ok()) else {
                continue;
            };
            let Some(entry) = read_entry(&item.path()) else {
                continue;
            };
            if entry.pid != pid {
                continue;
            }
            if !first_argument(pid).is_some_and(|a| a.ends_with(b"agentrun-sentry")) {
                continue;
            }
            out.push(entry);
        }
        out.sort_by_key(|e| e.pid);
        out
    }
}

fn read_entry(path: &Path) -> Option<IndexEntry> {
    IndexEntry::parse(&fs::read_to_string(path).ok()?)
}

#[cfg(test)]
#[path = "index.test.rs"]
mod tests;
