//! Kills the node store could not record.
//!
//! When the store refuses the `killing` write (its filesystem is usually why), the kill stops
//! the VM anyway, and first remembers itself in `<run_dir>/unrecorded-kills/`: the entry is
//! written to `<sandbox>.staged` and renamed to `<sandbox>.json`, with no sync, before the VM is
//! touched. The run directory survives a restart of the control process, and a host reset ends
//! every VM with it. The sweep records each entry once the store takes writes; a restart reads
//! the entries before any adoption evidence.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use agentrun_identity::{OperationId, SandboxId};
use serde::{Deserialize, Serialize};

const ENTRY_SUFFIX: &str = ".json";
const STAGED_SUFFIX: &str = ".staged";

/// One kill the store did not record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UnrecordedKill {
    /// The sandbox killed.
    pub sandbox_id: SandboxId,
    /// The kill's operation.
    pub operation_id: OperationId,
    /// The kill's request digest, as text.
    pub request: String,
}

/// The directory of unrecorded kills.
#[derive(Clone, Debug)]
pub struct UnrecordedKills {
    dir: PathBuf,
}

impl UnrecordedKills {
    /// Opens the directory: makes it, removes the entries a write left staged, and answers the
    /// entries it holds. An unreadable entry is logged and kept.
    pub fn open(dir: &Path) -> io::Result<(Self, Vec<UnrecordedKill>)> {
        fs::create_dir_all(dir)?;
        let kills = UnrecordedKills {
            dir: dir.to_path_buf(),
        };
        for item in fs::read_dir(dir)? {
            let path = item?.path();
            if path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(STAGED_SUFFIX))
            {
                remove_if_present(&path)?;
            }
        }
        let entries = kills.list()?;
        Ok((kills, entries))
    }

    /// The directory.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Every readable entry, by sandbox.
    pub fn list(&self) -> io::Result<Vec<UnrecordedKill>> {
        let mut entries = Vec::new();
        for item in fs::read_dir(&self.dir)? {
            let path = item?.path();
            let is_entry = path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.ends_with(ENTRY_SUFFIX));
            if !is_entry {
                continue;
            }
            match fs::read(&path)
                .ok()
                .and_then(|bytes| serde_json::from_slice::<UnrecordedKill>(&bytes).ok())
            {
                Some(entry) => entries.push(entry),
                None => tracing::warn!(
                    path = %path.display(),
                    "an unrecorded kill does not read; it is kept"
                ),
            }
        }
        entries.sort_by_key(|entry| entry.sandbox_id);
        Ok(entries)
    }

    /// Remembers a kill before its VM is touched: staged, then renamed into place.
    pub fn remember(&self, kill: &UnrecordedKill) -> io::Result<()> {
        let bytes = serde_json::to_vec(kill).map_err(io::Error::other)?;
        let staged = self.path(&kill.sandbox_id, STAGED_SUFFIX);
        fs::write(&staged, bytes)?;
        fs::rename(&staged, self.path(&kill.sandbox_id, ENTRY_SUFFIX))
    }

    /// Forgets the kill of `sandbox`: it is recorded, or its outcome let the node keep the VM.
    pub fn forget(&self, sandbox: &SandboxId) -> io::Result<()> {
        remove_if_present(&self.path(sandbox, ENTRY_SUFFIX))
    }

    fn path(&self, sandbox: &SandboxId, suffix: &str) -> PathBuf {
        self.dir.join(format!("{sandbox}{suffix}"))
    }
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

#[cfg(test)]
#[path = "unrecorded.test.rs"]
mod tests;
