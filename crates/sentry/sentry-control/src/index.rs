//! The index of running sentries the OCI runtime keeps, as its readers list it.
//!
//! - **An entry** is the file `<dir>/<waiter pid>`: `pid=`, `container=`, `socket=` and `log=`
//!   lines, which a writer puts in place whole (written aside and renamed), so a reader sees a
//!   whole entry or none. A field that holds a line break has no entry.
//! - **A listing** takes, by rising pid, the entries whose file name is their `pid=` and whose
//!   process's first argument ends in `agentrun-sentry`: an entry a crashed launcher left, or one
//!   whose pid another program took since, is passed over, and so is a file being written.

use std::fs;
use std::path::{Path, PathBuf};

/// The index's directory in a guest.
pub const INDEX_DIR: &str = "/run/agentrun-sentry-index";

/// What a sentry's process names as its first argument, at its end.
const SENTRY_PROGRAM: &[u8] = b"agentrun-sentry";

/// One sentry the index names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexEntry {
    /// The sentry's waiter, which names the entry.
    pub pid: i32,
    /// Its OCI container.
    pub container: String,
    /// Its control socket.
    pub socket: PathBuf,
    /// Its log file.
    pub log: PathBuf,
}

impl IndexEntry {
    /// Parses an entry's lines; none where a field is missing or the pid is not a number.
    pub fn parse(text: &str) -> Option<IndexEntry> {
        let mut pid = None;
        let mut container = None;
        let mut socket = None;
        let mut log = None;
        for line in text.lines() {
            match line.split_once('=') {
                Some(("pid", value)) => pid = value.parse().ok(),
                Some(("container", value)) => container = Some(value.to_owned()),
                Some(("socket", value)) => socket = Some(PathBuf::from(value)),
                Some(("log", value)) => log = Some(PathBuf::from(value)),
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

    /// The entry's lines; none where a field holds a line break, which no entry may.
    pub fn text(&self) -> Option<String> {
        let socket = self.socket.to_string_lossy();
        let log = self.log.to_string_lossy();
        if [self.container.as_str(), &socket, &log]
            .iter()
            .any(|field| field.contains('\n') || field.contains('\r'))
        {
            return None;
        }
        Some(format!(
            "pid={}\ncontainer={}\nsocket={socket}\nlog={log}\n",
            self.pid, self.container
        ))
    }
}

/// The index at a directory, as its readers list it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentryIndex {
    /// The index's directory.
    pub dir: PathBuf,
}

impl SentryIndex {
    /// The index at `dir`.
    pub fn at(dir: impl Into<PathBuf>) -> SentryIndex {
        SentryIndex { dir: dir.into() }
    }

    /// The index of a guest, at [`INDEX_DIR`].
    pub fn of_guest() -> SentryIndex {
        SentryIndex::at(INDEX_DIR)
    }

    /// The entries by rising pid whose file name is their `pid=` and whose process's first
    /// argument, as `first_argument` reads it, ends in `agentrun-sentry`. A directory that does
    /// not open lists none.
    pub fn list(&self, first_argument: impl Fn(i32) -> Option<Vec<u8>>) -> Vec<IndexEntry> {
        let Ok(dir) = fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut found: Vec<IndexEntry> = dir
            .flatten()
            .filter_map(|item| {
                let named = item.file_name().to_str()?.parse::<i32>().ok()?;
                let entry = IndexEntry::parse(&fs::read_to_string(item.path()).ok()?)?;
                (entry.pid == named).then_some(entry)
            })
            .filter(|entry| {
                first_argument(entry.pid).is_some_and(|first| first.ends_with(SENTRY_PROGRAM))
            })
            .collect();
        found.sort_by_key(|entry| entry.pid);
        found
    }

    /// [`SentryIndex::list`], each process's first argument read from `<proc>/<pid>/cmdline`.
    pub fn list_under(&self, proc: &Path) -> Vec<IndexEntry> {
        self.list(|pid| first_argument(proc, pid))
    }
}

/// The first argument of the process `pid`, read from `<proc>/<pid>/cmdline`.
pub fn first_argument(proc: &Path, pid: i32) -> Option<Vec<u8>> {
    let cmdline = fs::read(proc.join(pid.to_string()).join("cmdline")).ok()?;
    cmdline.split(|byte| *byte == 0).next().map(<[u8]>::to_vec)
}

#[cfg(test)]
#[path = "index.test.rs"]
mod tests;
