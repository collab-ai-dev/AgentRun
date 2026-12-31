//! The versions an egress worker runs as: the installed executable, the worker's settings and
//! the operator's address lists, kept together under `<system_dir>/egress-workers`.
//!
//! - `objects/<sha256>/agentrund` is an executable, by its SHA-256 (mode 0555).
//! - `versions/<version>/` holds `settings.json` and a copy of each list (mode 0444), which the
//!   settings name. A worker reads nothing else of the node's configuration, so one that starts
//!   again runs as it did before, whatever became of the installed files.
//!
//! Each file is written beside its place and then named, so a name stands for whole contents.
//!
//! [`Versions::offer`] makes the first version as the node starts. [`Versions::look`] sees a
//! replaced executable while the node serves and offers it, with the settings and the lists the
//! node started with: a changed list judges from the node's next start, when the kernel's sets
//! change with it. [`Versions::collect`] removes what no group and no version names any more.

use std::fs::Permissions;
use std::io::{Read as _, Write as _};
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_egress::{WorkerSettings, read_denials, version_digest};
use agentrun_node::egress::{EgressSupervisor, WorkerVersion};
use agentrun_node_config::NodeConfiguration;
use parking_lot::Mutex;
use sha2::{Digest as _, Sha256};

use super::workers_dir;
use crate::error::{DaemonError, Result};

/// The settings of a version, in its directory.
pub const SETTINGS_FILE: &str = "settings.json";

/// The name of a version's copy of the internal allow file.
const ALLOW_COPY: &str = "internal-allow";

/// What the name of a file or directory that is still written begins with.
const STAGED: &str = ".retain-";

/// The bytes a retention reads at once.
const RETAIN_CHUNK: usize = 1 << 20;

/// How long an executable that could not be retained is left alone, unless it changes.
const RETRY_AFTER: Duration = Duration::from_secs(60);

/// The settings file of `version` of the node whose system directory is `system_dir`.
pub fn settings_of(system_dir: &Path, version: &WorkerVersion) -> PathBuf {
    let versions = workers_dir(system_dir).join("versions");
    versions.join(&version.version).join(SETTINGS_FILE)
}

/// What must not change of a file while it is retained.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fingerprint {
    inode: u64,
    length: u64,
    modified: (i64, i64),
}

impl Fingerprint {
    fn of(path: &Path) -> Result<Self> {
        let meta = std::fs::metadata(path).map_err(|error| DaemonError::io("read", path, error))?;
        Ok(Fingerprint {
            inode: meta.ino(),
            length: meta.len(),
            modified: (meta.mtime(), meta.mtime_nsec()),
        })
    }
}

/// The files of a version by their names in its directory: the settings, then each list.
type Files = Vec<(String, Vec<u8>)>;

/// What the looks at the installed executable found.
#[derive(Debug, Default)]
struct Seen {
    /// The settings and the lists as the node started with them.
    files: Option<Files>,
    /// The executable offered last.
    offered: Option<Fingerprint>,
    /// The executable of the last look: one that is still written is left until it stands still.
    last: Option<Fingerprint>,
    /// The executable that could not be retained, and when.
    refused: Option<(Fingerprint, Instant)>,
    /// Whether the files no group names were removed since the node started.
    collected: bool,
}

/// The versions of a node's egress workers.
#[derive(Debug)]
pub struct Versions {
    configuration: NodeConfiguration,
    /// The installed executable.
    source: PathBuf,
    /// Held while files are retained and offered, and while others are removed: what was
    /// retained and is not offered yet is named by nobody.
    seen: Mutex<Seen>,
}

impl Versions {
    /// The versions of `configuration`'s workers, which run the installed executable `source`.
    pub fn new(configuration: NodeConfiguration, source: PathBuf) -> Self {
        Versions {
            configuration,
            source,
            seen: Mutex::new(Seen::default()),
        }
    }

    /// Reads the settings and the lists, retains the installed executable and offers them as a
    /// version.
    pub fn offer(&self, supervisor: &EgressSupervisor) -> Result<()> {
        let mut seen = self.seen.lock();
        let files = files_of(&self.configuration)?;
        let retained = self.retain(&files);
        seen.files = Some(files);
        let (version, fingerprint) = retained?;
        seen.offered = Some(fingerprint);
        supervisor.offer_version(version);
        Ok(())
    }

    /// One look at the installed executable at `now`: a replaced one is retained and offered
    /// once it stood still from one look to the next. One that is not there, as in the middle of
    /// an upgrade, is waited for.
    pub fn look(&self, supervisor: &EgressSupervisor, now: Instant) {
        let Ok(found) = Fingerprint::of(&self.source) else {
            return;
        };
        let mut seen = self.seen.lock();
        let still = seen.last.replace(found) == Some(found);
        let refused = seen.refused.is_some_and(|(refused, since)| {
            refused == found && now.saturating_duration_since(since) < RETRY_AFTER
        });
        if seen.offered == Some(found) || !still || refused {
            return;
        }
        let Some(files) = &seen.files else {
            return;
        };
        match self.retain(files) {
            Ok((version, fingerprint)) => {
                tracing::info!(version = %version.version, binary = %version.binary, "the installed egress worker executable changed: it is offered");
                seen.offered = Some(fingerprint);
                supervisor.offer_version(version);
            }
            Err(error) => {
                tracing::warn!(path = %self.source.display(), %error, "the changed egress worker executable is not retained: the active version serves on");
                seen.refused = Some((found, now));
            }
        }
    }

    /// One pass over what the supervisor owes ([`EgressSupervisor::tend`]) at `now`; where a
    /// process stopped, and once after the node started, what nothing names goes.
    pub fn tend(&self, supervisor: &EgressSupervisor, now: Instant) {
        let stopped = supervisor.tend(now);
        let mut seen = self.seen.lock();
        if stopped > 0 || !seen.collected {
            seen.collected = true;
            self.collect(supervisor);
        }
    }

    /// Removes the retained executables and versions that `supervisor` names no more, and what
    /// an earlier process left half written.
    fn collect(&self, supervisor: &EgressSupervisor) {
        let named = supervisor.named();
        let workers = workers_dir(&self.configuration.node.system_dir);
        for (kind, named) in [("objects", &named.binaries), ("versions", &named.versions)] {
            let dir = workers.join(kind);
            // A node that retained nothing has none.
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Some(name) = name.to_str() else {
                    continue;
                };
                let retained = name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit());
                if !(name.starts_with(STAGED) || (retained && !named.contains(name))) {
                    continue;
                }
                let path = entry.path();
                let removed = if path.is_dir() {
                    std::fs::remove_dir_all(&path)
                } else {
                    std::fs::remove_file(&path)
                };
                match removed {
                    Ok(()) => {
                        tracing::info!(path = %path.display(), "no egress worker runs this any more: it is removed")
                    }
                    Err(error) => {
                        tracing::warn!(path = %path.display(), %error, "what no egress worker runs stays")
                    }
                }
            }
        }
    }

    /// Retains the installed executable and `files` as a version; answers it, and the
    /// executable it was made of.
    fn retain(&self, files: &Files) -> Result<(WorkerVersion, Fingerprint)> {
        let workers = workers_dir(&self.configuration.node.system_dir);
        let (objects, versions) = (workers.join("objects"), workers.join("versions"));
        for dir in [&workers, &objects, &versions] {
            open_dir(dir)?;
        }
        let (binary, fingerprint) = retain_executable(&self.source, &objects)?;
        let named: Vec<(&str, &[u8])> = files
            .iter()
            .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
            .collect();
        let version = version_digest(&binary, &named);
        retain_files(files, &versions, &version)?;
        Ok((WorkerVersion { version, binary }, fingerprint))
    }
}

/// The settings of `configuration`'s workers and the lists they name, each list by its name in a
/// version. Lists no worker could read are refused.
fn files_of(configuration: &NodeConfiguration) -> Result<Files> {
    let mut settings = WorkerSettings {
        landlock: configuration.node.landlock,
        guests_solicit: configuration.guests_solicit(),
        ..WorkerSettings::from_network(&configuration.network)
    };
    read_denials(&settings)
        .map_err(|reason| DaemonError::refused(format!("the address denials: {reason}")))?;
    let mut lists = Vec::new();
    for (n, path) in settings.deny_files.iter_mut().enumerate() {
        let name = format!("deny.{n}");
        lists.push((name.clone(), super::read_file(path)?));
        *path = name.into();
    }
    if let Some(path) = &mut settings.internal_allow_file {
        lists.push((ALLOW_COPY.to_owned(), super::read_file(path)?));
        *path = ALLOW_COPY.into();
    }
    let json = settings.to_json().map_err(|error| {
        DaemonError::refused(format!("the worker's settings do not encode: {error}"))
    })?;
    let mut files = vec![(SETTINGS_FILE.to_owned(), json)];
    files.append(&mut lists);
    Ok(files)
}

/// Makes `dir`, which every account may read.
fn open_dir(dir: &Path) -> Result<()> {
    std::fs::create_dir_all(dir)
        .and_then(|()| std::fs::set_permissions(dir, Permissions::from_mode(0o755)))
        .map_err(|error| DaemonError::io("create", dir, error))
}

/// A path under `dir` for what is written there, and nothing at it.
fn staged(dir: &Path) -> Result<PathBuf> {
    let staged = dir.join(format!("{STAGED}{}", std::process::id()));
    let removed = if staged.is_dir() {
        std::fs::remove_dir_all(&staged)
    } else {
        std::fs::remove_file(&staged)
    };
    match removed {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(DaemonError::io("clear", &staged, error))
        }
        _ => Ok(staged),
    }
}

/// Hashes the executable `source`, and copies it to `copy` where one is named; answers its
/// SHA-256 in hex.
fn hash(source: &Path, copy: Option<&Path>) -> Result<String> {
    let mut input =
        std::fs::File::open(source).map_err(|error| DaemonError::io("read", source, error))?;
    let mut output = match copy {
        Some(copy) => Some((
            copy,
            std::fs::File::create(copy).map_err(|error| DaemonError::io("stage", copy, error))?,
        )),
        None => None,
    };
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; RETAIN_CHUNK];
    loop {
        let read = input
            .read(&mut buffer)
            .map_err(|error| DaemonError::io("read", source, error))?;
        let Some(chunk) = buffer.get(..read).filter(|chunk| !chunk.is_empty()) else {
            return Ok(hex::encode(hasher.finalize()));
        };
        hasher.update(chunk);
        if let Some((copy, output)) = &mut output {
            output
                .write_all(chunk)
                .map_err(|error| DaemonError::io("stage", *copy, error))?;
        }
    }
}

/// Keeps the executable `source` in its place under `objects`; answers its SHA-256 in hex. One
/// that is there already is not written again.
fn retain_executable(source: &Path, objects: &Path) -> Result<(String, Fingerprint)> {
    let before = Fingerprint::of(source)?;
    let binary = hash(source, None)?;
    let held = objects.join(&binary);
    let target = held.join("agentrund");
    let changed = || DaemonError::refused("worker executable changed while being retained");
    // One of another length is what a host that went down left of it.
    if !std::fs::metadata(&target).is_ok_and(|meta| meta.len() == before.length) {
        let staged = staged(objects)?;
        if hash(source, Some(&staged))? != binary {
            let _ = std::fs::remove_file(&staged);
            return Err(changed());
        }
        open_dir(&held)?;
        std::fs::set_permissions(&staged, Permissions::from_mode(0o555))
            .and_then(|()| std::fs::rename(&staged, &target))
            .map_err(|error| DaemonError::io("retain the executable at", &target, error))?;
    }
    if Fingerprint::of(source)? != before {
        return Err(changed());
    }
    Ok((binary, before))
}

/// Writes `files` to the directory of `version` under `versions`. A directory that is there
/// already keeps each file whose bytes are right.
fn retain_files(files: &Files, versions: &Path, version: &str) -> Result<()> {
    let held = versions.join(version);
    let right = |(name, bytes): &(String, Vec<u8>)| {
        std::fs::read(held.join(name)).is_ok_and(|held| held == *bytes)
    };
    if files.iter().all(right) {
        return Ok(());
    }
    let staged = staged(versions)?;
    open_dir(&staged)?;
    for (name, bytes) in files {
        let path = staged.join(name);
        std::fs::write(&path, bytes)
            .and_then(|()| std::fs::set_permissions(&path, Permissions::from_mode(0o444)))
            .map_err(|error| DaemonError::io("snapshot", &path, error))?;
    }
    // Bytes that are wrong under a version's name are what a host that went down left of it.
    if held.exists() {
        std::fs::remove_dir_all(&held).map_err(|error| DaemonError::io("clear", &held, error))?;
    }
    std::fs::rename(&staged, &held).map_err(|error| DaemonError::io("snapshot", &held, error))
}

#[cfg(test)]
#[path = "versions.test.rs"]
mod tests;
