//! The daemon's directory and its manifests.
//!
//! ```text
//! <dir>/daemon.lock               held by the one daemon that serves the directory
//! <dir>/daemon.json               its pid and start time: a restarted node adopts it
//! <dir>/control.sock              its control socket
//! <dir>/sessions/<session>.json   each session: its port and store, never its credential
//! <dir>/cache/<session>/          each session's cache: its files and its journal
//! <dir>/lost/<session>-<time>/    a cache whose journal cannot be trusted, for an operator
//! ```
//!
//! A manifest is written to a temporary name and renamed over its place, so a reader sees the
//! old one or the new one; none is synced (a host's crash ends every server with it).

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::error::{FileSnafu, InvalidSnafu, Result};
use crate::protocol::{CONTROL_SOCKET, SessionName, StoreSpec};

/// The daemon's directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    dir: PathBuf,
}

impl Layout {
    /// The layout under `dir`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Layout { dir: dir.into() }
    }

    /// The directory.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The lock the serving daemon holds.
    pub fn lock(&self) -> PathBuf {
        self.dir.join("daemon.lock")
    }

    /// The daemon's manifest.
    pub fn daemon(&self) -> PathBuf {
        self.dir.join("daemon.json")
    }

    /// The control socket.
    pub fn socket(&self) -> PathBuf {
        self.dir.join(CONTROL_SOCKET)
    }

    /// Where the daemon a node starts writes what it logs.
    pub fn log(&self) -> PathBuf {
        self.dir.join("daemon.log")
    }

    /// The sessions' manifests.
    pub fn sessions(&self) -> PathBuf {
        self.dir.join("sessions")
    }

    /// A session's manifest.
    pub fn session(&self, session: &SessionName) -> PathBuf {
        self.sessions().join(format!("{session}.json"))
    }

    /// A session's cache.
    pub fn cache(&self, session: &SessionName) -> PathBuf {
        self.dir.join("cache").join(session.as_str())
    }

    /// The caches set aside.
    pub fn lost(&self) -> PathBuf {
        self.dir.join("lost")
    }

    /// Makes the directories, readable by the node's account alone.
    pub fn make(&self) -> Result<()> {
        for dir in [self.dir.clone(), self.sessions(), self.dir.join("cache")] {
            fs::create_dir_all(&dir).context(FileSnafu {
                what: "make",
                path: &dir,
            })?;
        }
        set_mode(&self.dir, 0o700)
    }

    /// The sessions the manifests name.
    pub fn session_manifests(&self) -> Result<Vec<SessionManifest>> {
        let dir = self.sessions();
        let entries = match fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(error).context(FileSnafu {
                    what: "list",
                    path: &dir,
                });
            }
        };
        let mut manifests = Vec::new();
        for entry in entries {
            let entry = entry.context(FileSnafu {
                what: "list",
                path: &dir,
            })?;
            let path = entry.path();
            if path.extension().is_none_or(|ext| ext != "json") {
                continue;
            }
            match read_json::<SessionManifest>(&path) {
                Ok(Some(manifest)) => manifests.push(manifest),
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(path = %path.display(), %error, "a session manifest does not read")
                }
            }
        }
        manifests.sort_by(|a, b| a.session.cmp(&b.session));
        Ok(manifests)
    }
}

/// Sets `path`'s permission bits.
pub fn set_mode(path: &Path, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).context(FileSnafu {
        what: "set the mode of",
        path,
    })
}

/// Writes `value` as `path`, by a rename over it.
pub fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let bytes = serde_json::to_vec_pretty(value).map_err(|error| {
        InvalidSnafu {
            what: "a manifest",
            reason: error.to_string(),
        }
        .build()
    })?;
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    fs::write(&tmp, bytes).context(FileSnafu {
        what: "write",
        path: &tmp,
    })?;
    fs::rename(&tmp, path).context(FileSnafu {
        what: "publish",
        path,
    })
}

/// Reads `path` as JSON; `None` where it is absent.
pub fn read_json<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).context(FileSnafu { what: "read", path }),
    };
    serde_json::from_slice(&bytes).map(Some).map_err(|error| {
        InvalidSnafu {
            what: "a manifest",
            reason: format!("{}: {error}", path.display()),
        }
        .build()
    })
}

/// Removes `path`; an absent one is removed already.
pub fn remove_file(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context(FileSnafu {
            what: "remove",
            path,
        }),
    }
}

/// Removes the tree at `path`; an absent one is removed already.
pub fn remove_tree(path: &Path) -> Result<()> {
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).context(FileSnafu {
            what: "remove",
            path,
        }),
    }
}

/// How long a cache that was set aside is kept.
pub const LOST_KEPT: Duration = Duration::from_secs(7 * 24 * 3_600);

/// Moves the cache at `cache` below `lost`, out of its session's way; answers its new place.
/// What it holds is a tenant's data that no store has: it is kept for an operator, for
/// [`LOST_KEPT`].
pub fn set_aside(cache: &Path, lost: &Path) -> Result<PathBuf> {
    fs::create_dir_all(lost).context(FileSnafu {
        what: "make",
        path: lost,
    })?;
    let name = cache.file_name().unwrap_or_default().to_string_lossy();
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let to = lost.join(format!("{name}-{}", at.as_millis()));
    fs::rename(cache, &to).context(FileSnafu {
        what: "set aside",
        path: cache,
    })?;
    // Its age counts from now on, not from its last write.
    if let Ok(dir) = fs::File::open(&to) {
        let _ = dir.set_modified(SystemTime::now());
    }
    Ok(to)
}

/// Removes the caches below `lost` that were set aside longer than `kept` ago.
pub fn sweep_lost(lost: &Path, kept: Duration) {
    let Ok(entries) = fs::read_dir(lost) else {
        return;
    };
    for entry in entries.flatten() {
        let age = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .ok()
            .and_then(|at| at.elapsed().ok());
        if age.is_some_and(|age| age > kept) {
            tracing::warn!(path = %entry.path().display(), "a cache set aside long ago is removed");
            let _ = remove_tree(&entry.path());
        }
    }
}

/// The daemon as its manifest names it: a node identifies it by pid and start time, so a reused
/// pid is never taken for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DaemonManifest {
    pub pid: u32,
    pub start_time: u64,
    pub version: u32,
}

/// A session as its manifest names it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionManifest {
    pub session: SessionName,
    /// The loopback port its server listened on; an adoption binds it again where it is free.
    pub port: u16,
    /// The head of the handles its clients hold, which an adoption gives again.
    pub cookie: u64,
    pub store: StoreSpec,
    pub read_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_max_bytes: Option<u64>,
}

/// The start time of process `pid` in clock ticks after boot (field 22 of its `stat`), where the
/// host tells it; 0 elsewhere.
pub fn process_start_time(pid: u32) -> u64 {
    let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return 0;
    };
    // The command name is in parentheses and may hold spaces: count after its close.
    stat.rsplit_once(')')
        .and_then(|(_, rest)| rest.split_whitespace().nth(19))
        .and_then(|field| field.parse().ok())
        .unwrap_or(0)
}

#[cfg(test)]
#[path = "manifest.test.rs"]
mod tests;
