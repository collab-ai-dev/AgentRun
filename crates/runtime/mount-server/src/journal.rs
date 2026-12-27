//! The journal of a session's cache: what the cache owes the store, one entry for each key.
//!
//! It is a log beside the cache's files: a first line that names the host's boot, then one line
//! for each key whose entry changed, the last line of a key being its entry. It is written again
//! as a whole once most of its lines are out of date, and removed when nothing is owed.
//!
//! No line is synced. The page cache outlives the daemon, so a daemon that starts again reads
//! every line; it does not outlive the host. After a crash of the host the log and the files it
//! names may each lack their end, and nothing tells which: a journal of another boot is
//! [`Found::Distrusted`], and nothing it names is sent to the store.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::error::{FileSnafu, Result};
use crate::manifest::remove_file;

/// The journal's name in a session's cache.
pub const FILE: &str = "journal.log";

/// The lines a journal holds before it is written again, beside two for each entry.
const SPARE_LINES: usize = 1_024;

/// What the cache owes the store under one key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "owed", rename_all = "snake_case", deny_unknown_fields)]
pub enum Entry {
    /// A file to upload.
    Upload {
        /// The cache file that holds it whole.
        blob: u64,
        /// The store holds an object under the key, which the upload replaces.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        replaces: bool,
        /// That object's tag.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        etag: Option<String>,
        /// The upload whose bytes that object holds: it goes first.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<u64>,
        /// The store holds the file's bytes only under a key the file was renamed from.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        moved: bool,
    },
    /// An object to delete.
    Delete {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        etag: Option<String>,
        /// The upload whose bytes the object holds: it goes first.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        after: Option<u64>,
    },
    /// A directory's marker to store.
    Marker,
}

/// What each key owes, in key order.
pub type Entries = BTreeMap<String, Entry>;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Head {
    boot: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Line<K> {
    key: K,
    entry: Option<Entry>,
}

/// What a cache's journal says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// The cache owes these.
    Owes(Entries),
    /// The cache may owe the store, and what the journal says of it cannot be trusted.
    Distrusted(String),
}

/// Reads the journal of the cache at `cache`, written in the host's boot `boot`.
pub fn read(cache: &Path, boot: &str) -> Result<Found> {
    let path = cache.join(FILE);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Found::Owes(Entries::new()));
        }
        Err(error) => return Err(error).context(FileSnafu { what: "read", path }),
    };
    Ok(match parse(&bytes, boot) {
        Ok(entries) => Found::Owes(entries),
        Err(reason) => Found::Distrusted(reason),
    })
}

fn parse(bytes: &[u8], boot: &str) -> std::result::Result<Entries, String> {
    let mut lines = bytes.split_inclusive(|b| *b == b'\n');
    let head = lines
        .next()
        .filter(|line| line.ends_with(b"\n"))
        .and_then(|line| serde_json::from_slice::<Head>(line).ok())
        .ok_or("its first line does not read")?;
    if head.boot != boot {
        return Err("the host started again since it was written".to_owned());
    }
    let mut entries = Entries::new();
    for (index, line) in lines.enumerate() {
        if !line.ends_with(b"\n") {
            // The daemon died in this write: the call it belonged to was never answered.
            break;
        }
        let line: Line<String> = serde_json::from_slice(line)
            .map_err(|_| format!("its line {} does not read", index + 2))?;
        match line.entry {
            Some(entry) => entries.insert(line.key, entry),
            None => entries.remove(&line.key),
        };
    }
    Ok(entries)
}

/// The journal as the daemon that serves the cache writes it.
#[derive(Debug)]
pub struct Journal {
    path: PathBuf,
    boot: String,
    file: Option<fs::File>,
    lines: usize,
    /// A write failed: the log may end inside a line.
    torn: bool,
}

impl Journal {
    /// The journal of the cache at `cache`. Its first write replaces what is there.
    pub fn new(cache: &Path, boot: &str) -> Self {
        Journal {
            path: cache.join(FILE),
            boot: boot.to_owned(),
            file: None,
            lines: 0,
            torn: false,
        }
    }

    /// Records the entries of `changed` keys. `live` counts every entry the cache has, and
    /// `whole` lists them where the log is written again.
    pub fn record(
        &mut self,
        changed: &[(String, Option<Entry>)],
        live: usize,
        whole: impl FnOnce() -> Vec<(String, Entry)>,
    ) -> Result<()> {
        if live == 0 {
            self.file = None;
            self.lines = 0;
            self.torn = false;
            return remove_file(&self.path);
        }
        let outgrown = self.lines + changed.len() > SPARE_LINES + 2 * live;
        if self.torn || outgrown || self.file.is_none() {
            return self.rewrite(whole());
        }
        let mut text = Vec::new();
        for (key, entry) in changed {
            push_line(&mut text, key, entry.clone());
        }
        if let Some(file) = &mut self.file {
            let written = file.write_all(&text);
            self.torn = written.is_err();
            written.context(FileSnafu {
                what: "write",
                path: &self.path,
            })?;
        }
        self.lines += changed.len();
        Ok(())
    }

    fn rewrite(&mut self, entries: Vec<(String, Entry)>) -> Result<()> {
        let mut text = serde_json::to_vec(&Head {
            boot: self.boot.clone(),
        })
        .unwrap_or_default();
        text.push(b'\n');
        let lines = entries.len();
        for (key, entry) in entries {
            push_line(&mut text, &key, Some(entry));
        }
        let tmp = self.path.with_extension("tmp");
        let mut file = fs::File::create(&tmp).context(FileSnafu {
            what: "make",
            path: &tmp,
        })?;
        file.write_all(&text).context(FileSnafu {
            what: "write",
            path: &tmp,
        })?;
        fs::rename(&tmp, &self.path).context(FileSnafu {
            what: "publish",
            path: &self.path,
        })?;
        self.file = Some(file);
        self.lines = lines;
        self.torn = false;
        Ok(())
    }
}

fn push_line(text: &mut Vec<u8>, key: &str, entry: Option<Entry>) {
    // Strings and numbers always encode.
    text.extend(serde_json::to_vec(&Line { key, entry }).unwrap_or_default());
    text.push(b'\n');
}

/// The host's boot, where the host tells it: a journal of another one is not trusted.
pub fn boot_id() -> String {
    fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .map(|id| id.trim().to_owned())
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "journal.test.rs"]
mod tests;
