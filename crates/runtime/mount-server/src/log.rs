//! A log of a map beside a session's cache: a first line that names the host's boot, then one
//! line for each key whose entry changed, the last line of a key being its entry. It is written
//! again as a whole once most of its lines are out of date, and removed when the map is empty.
//!
//! No line is synced. The page cache outlives the daemon, so a daemon that starts again reads
//! every line; it does not outlive the host. After a crash of the host a log and the files it
//! names may each lack their end, and nothing tells which: a log of another boot is
//! [`Found::Distrusted`].

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::marker::PhantomData;
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::error::{FileSnafu, Result};
use crate::manifest::remove_file;

/// The lines a log holds before it is written again, beside two for each entry.
const SPARE_LINES: usize = 1_024;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Head {
    boot: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Line<K, E> {
    key: K,
    entry: Option<E>,
}

/// What a log says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found<K: Ord, E> {
    /// Every entry; none where there is no log.
    Whole(BTreeMap<K, E>),
    /// What it says cannot be trusted, and why.
    Distrusted(String),
}

/// Reads the log at `path`, written in the host's boot `boot`.
pub fn read<K, E>(path: &Path, boot: &str) -> Result<Found<K, E>>
where
    K: DeserializeOwned + Ord,
    E: DeserializeOwned,
{
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return Ok(Found::Whole(BTreeMap::new()));
        }
        Err(error) => return Err(error).context(FileSnafu { what: "read", path }),
    };
    Ok(match parse(&bytes, boot) {
        Ok(entries) => Found::Whole(entries),
        Err(reason) => Found::Distrusted(reason),
    })
}

fn parse<K, E>(bytes: &[u8], boot: &str) -> std::result::Result<BTreeMap<K, E>, String>
where
    K: DeserializeOwned + Ord,
    E: DeserializeOwned,
{
    let mut lines = bytes.split_inclusive(|b| *b == b'\n');
    let head = lines
        .next()
        .filter(|line| line.ends_with(b"\n"))
        .and_then(|line| serde_json::from_slice::<Head>(line).ok())
        .ok_or("its first line does not read")?;
    if head.boot != boot {
        return Err("the host started again since it was written".to_owned());
    }
    let mut entries = BTreeMap::new();
    for (index, line) in lines.enumerate() {
        if !line.ends_with(b"\n") {
            // The daemon died in this write: the call it belonged to was never answered.
            break;
        }
        let line: Line<K, E> = serde_json::from_slice(line)
            .map_err(|_| format!("its line {} does not read", index + 2))?;
        match line.entry {
            Some(entry) => entries.insert(line.key, entry),
            None => entries.remove(&line.key),
        };
    }
    Ok(entries)
}

/// A log as the daemon that serves the cache writes it.
#[derive(Debug)]
pub struct Log<K, E> {
    path: PathBuf,
    boot: String,
    file: Option<fs::File>,
    lines: usize,
    /// A write failed: the log may end inside a line, or lack one.
    torn: bool,
    of: PhantomData<fn(K, E)>,
}

impl<K: Serialize, E: Serialize> Log<K, E> {
    /// The log at `path`. Its first write replaces what is there.
    pub fn new(path: PathBuf, boot: &str) -> Self {
        Log {
            path,
            boot: boot.to_owned(),
            file: None,
            lines: 0,
            torn: false,
            of: PhantomData,
        }
    }

    /// Records the entries of `changed` keys. `live` counts every entry the map has, and `whole`
    /// lists them where the log is written again.
    pub fn record(
        &mut self,
        changed: &[(K, Option<E>)],
        live: usize,
        whole: impl FnOnce() -> Vec<(K, E)>,
    ) -> Result<()> {
        let recorded = self.write(changed, live, whole);
        self.torn = recorded.is_err();
        recorded
    }

    fn write(
        &mut self,
        changed: &[(K, Option<E>)],
        live: usize,
        whole: impl FnOnce() -> Vec<(K, E)>,
    ) -> Result<()> {
        if live == 0 {
            self.file = None;
            self.lines = 0;
            return remove_file(&self.path);
        }
        let outgrown = self.lines + changed.len() > SPARE_LINES + 2 * live;
        let Some(file) = self.file.as_mut().filter(|_| !self.torn && !outgrown) else {
            return self.rewrite(&whole());
        };
        let mut text = Vec::new();
        for (key, entry) in changed {
            push_line(&mut text, key, entry.as_ref());
        }
        file.write_all(&text).context(FileSnafu {
            what: "write",
            path: &self.path,
        })?;
        self.lines += changed.len();
        Ok(())
    }

    fn rewrite(&mut self, entries: &[(K, E)]) -> Result<()> {
        let mut text = serde_json::to_vec(&Head {
            boot: self.boot.clone(),
        })
        .unwrap_or_default();
        text.push(b'\n');
        for (key, entry) in entries {
            push_line(&mut text, key, Some(entry));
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
        self.lines = entries.len();
        Ok(())
    }
}

fn push_line<K: Serialize, E: Serialize>(text: &mut Vec<u8>, key: &K, entry: Option<&E>) {
    // Strings and numbers always encode.
    text.extend(serde_json::to_vec(&Line { key, entry }).unwrap_or_default());
    text.push(b'\n');
}

/// The host's boot, where the host tells it: a log of another one is not trusted.
pub fn boot_id() -> String {
    fs::read_to_string("/proc/sys/kernel/random/boot_id")
        .map(|id| id.trim().to_owned())
        .unwrap_or_default()
}

#[cfg(test)]
#[path = "log.test.rs"]
mod tests;
