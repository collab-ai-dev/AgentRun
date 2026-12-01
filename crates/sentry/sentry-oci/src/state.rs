//! The container's state directory `<root>/<id>/`: its record `state.json` (written to a temporary
//! file and renamed, with no sync), its lock, and the status a command derives at each read.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write as _};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use rustix::fs::FlockOperation;
use rustix::io::Errno;
use serde::{Deserialize, Serialize};

use crate::cli::SPEC_VERSION;
use crate::error::{Error, IoContext, JsonSnafu, io, missing};
use snafu::IntoError as _;

/// The record's file.
pub const RECORD: &str = "state.json";
/// The record's temporary file.
pub const RECORD_TMP: &str = "state.json.tmp";
/// The lock's file.
pub const LOCK: &str = "lock";
/// The control socket.
pub const SOCKET: &str = "sentry.sock";
/// The sentry's empty root.
pub const SENTRY_ROOT: &str = "root";
/// The mount area.
pub const AREA: &str = "mnt";
/// The sentry's standard error.
pub const SENTRY_LOG: &str = "sentry.log";
/// The compiled seccomp filter and its log byte.
pub const SECCOMP: &str = "seccomp.bpf";

/// The record of a container: `state.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerState {
    pub id: String,
    /// The bundle's canonical path.
    pub bundle: String,
    /// `root.path`, joined to the bundle when relative.
    pub rootfs: String,
    /// The container's PID: the sentry's waiting parent, or the keeper; 0 before one runs.
    pub pid: i32,
    /// That PID's start time in clock ticks, which tells a reused PID apart.
    pub pid_start: u64,
    /// The sentry's ID of the first process; 0 until the sentry answers the `Spawn`.
    pub init: i32,
    pub started: bool,
    /// RFC 3339 in UTC with 9 fraction digits.
    pub created: String,
    /// The cgroup's directory.
    pub cgroup: String,
    pub annotations: BTreeMap<String, String>,
    /// The PID is a keeper and no sentry runs.
    #[serde(default)]
    pub keeper: bool,
    /// The cgroup directory did not exist before `create`.
    #[serde(default)]
    pub own_cgroup: bool,
}

/// Where a `create` is, by the record it wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// No sentry and no keeper yet, or killed before it recorded one.
    Unfinished,
    /// Started its sentry and waits for the hello or the first process.
    Creating,
    Finished,
}

impl ContainerState {
    /// Where the `create` that wrote this record is.
    pub fn phase(&self) -> Phase {
        match (self.pid, self.init, self.keeper) {
            (0, _, _) => Phase::Unfinished,
            (_, 0, false) => Phase::Creating,
            _ => Phase::Finished,
        }
    }
}

/// A container's status, derived at each read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Created,
    Running,
    Paused,
    Stopped,
}

impl Status {
    /// The status's name in the OCI state.
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Created => "created",
            Status::Running => "running",
            Status::Paused => "paused",
            Status::Stopped => "stopped",
        }
    }
}

impl std::fmt::Display for Status {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The OCI state `state` prints.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OciState {
    pub oci_version: String,
    pub id: String,
    pub pid: i32,
    pub status: String,
    pub bundle: String,
    pub rootfs: String,
    pub created: String,
    pub owner: String,
    pub annotations: BTreeMap<String, String>,
}

impl OciState {
    /// The state of a record with its status: PID 0 when stopped.
    pub fn of(record: &ContainerState, status: Status) -> OciState {
        OciState {
            oci_version: SPEC_VERSION.to_owned(),
            id: record.id.clone(),
            pid: if status == Status::Stopped {
                0
            } else {
                record.pid
            },
            status: status.as_str().to_owned(),
            bundle: record.bundle.clone(),
            rootfs: record.rootfs.clone(),
            created: record.created.clone(),
            owner: String::new(),
            annotations: record.annotations.clone(),
        }
    }
}

/// Makes `--root` when it is missing, as mode 0700 set explicitly; an existing one is used as it
/// is.
pub fn make_root(root: &Path) -> Result<(), Error> {
    match fs::DirBuilder::new().mode(0o700).create(root) {
        Ok(()) => fs::set_permissions(root, fs::Permissions::from_mode(0o700))
            .io_context(|| format!("chmod {}", root.display())),
        Err(e) if e.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(e) if e.kind() == ErrorKind::NotFound => {
            fs::DirBuilder::new()
                .mode(0o700)
                .recursive(true)
                .create(root)
                .io_context(|| format!("mkdir {}", root.display()))?;
            fs::set_permissions(root, fs::Permissions::from_mode(0o700))
                .io_context(|| format!("chmod {}", root.display()))
        }
        Err(e) => Err(io(format!("mkdir {}", root.display()), e)),
    }
}

/// A container's state directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StateDir {
    pub id: String,
    pub dir: PathBuf,
}

impl StateDir {
    /// The directory of `id` below `root`; the ID was checked.
    pub fn new(root: &Path, id: &str) -> StateDir {
        StateDir {
            id: id.to_owned(),
            dir: root.join(id),
        }
    }

    /// A file of the directory.
    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// Makes the directory, mode 0700 set explicitly; an existing one is
    /// `container with id exists: <id>`.
    pub fn make(&self) -> Result<(), Error> {
        match fs::DirBuilder::new().mode(0o700).create(&self.dir) {
            Ok(()) => fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700))
                .io_context(|| format!("chmod {}", self.dir.display())),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => Err(crate::error::state(format!(
                "container with id exists: {}",
                self.id
            ))),
            Err(e) => Err(io(format!("mkdir {}", self.dir.display()), e)),
        }
    }

    /// Whether the directory exists.
    pub fn exists(&self) -> bool {
        self.dir.is_dir()
    }

    /// Reads the record: `None` when there is none (the directory may still exist).
    pub fn read(&self) -> Result<Option<ContainerState>, Error> {
        let path = self.path(RECORD);
        let bytes = match fs::read(&path) {
            Ok(b) => b,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(io(format!("read {}", path.display()), e)),
        };
        serde_json::from_slice(&bytes).map(Some).map_err(|e| {
            JsonSnafu {
                what: format!("parse {}", path.display()),
            }
            .into_error(e)
        })
    }

    /// Reads the record; no record is `container <id> does not exist`.
    pub fn load(&self) -> Result<ContainerState, Error> {
        self.read()?.ok_or_else(|| missing(&self.id))
    }

    /// Writes the record to its temporary file and renames it over the record, with no sync.
    pub fn write(&self, record: &ContainerState) -> Result<(), Error> {
        let tmp = self.path(RECORD_TMP);
        let bytes = serde_json::to_vec(record).map_err(|e| {
            JsonSnafu {
                what: "encode the record".to_owned(),
            }
            .into_error(e)
        })?;
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&tmp)
            .io_context(|| format!("open {}", tmp.display()))?;
        file.write_all(&bytes)
            .io_context(|| format!("write {}", tmp.display()))?;
        drop(file);
        let path = self.path(RECORD);
        fs::rename(&tmp, &path).io_context(|| format!("rename {}", path.display()))
    }

    /// Opens the lock file (mode 0600), making it when missing.
    pub fn open_lock(&self) -> Result<Lock, Error> {
        let path = self.path(LOCK);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&path)
            .io_context(|| format!("open {}", path.display()))?;
        Ok(Lock { file, held: false })
    }

    /// Removes the directory's known files and its empty directories; never a recursive removal,
    /// so nothing below a mount that is still attached is touched. A missing file is fine.
    pub fn remove(&self) -> Result<(), Error> {
        for name in [RECORD, RECORD_TMP, SOCKET, SENTRY_LOG, SECCOMP, LOCK] {
            let path = self.path(name);
            match fs::remove_file(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(io(format!("remove {}", path.display()), e)),
            }
        }
        for name in [SENTRY_ROOT, AREA] {
            let path = self.path(name);
            match fs::remove_dir(&path) {
                Ok(()) => {}
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(io(format!("remove {}", path.display()), e)),
            }
        }
        match fs::remove_dir(&self.dir) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(io(format!("remove {}", self.dir.display()), e)),
        }
    }
}

/// The container's lock: an exclusive `flock` on `<root>/<id>/lock`. Dropping it releases it.
#[derive(Debug)]
pub struct Lock {
    file: File,
    held: bool,
}

impl Lock {
    /// Takes the lock, waiting for it.
    pub fn take(&mut self) -> Result<(), Error> {
        loop {
            match rustix::fs::flock(&self.file, FlockOperation::LockExclusive) {
                Ok(()) => {
                    self.held = true;
                    return Ok(());
                }
                Err(Errno::INTR) => continue,
                Err(e) => return Err(io("lock the container", e.into())),
            }
        }
    }

    /// Takes the lock without a wait: `false` when another holds it.
    pub fn try_take(&mut self) -> Result<bool, Error> {
        match rustix::fs::flock(&self.file, FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => {
                self.held = true;
                Ok(true)
            }
            Err(Errno::WOULDBLOCK) => Ok(false),
            Err(e) => Err(io("lock the container", e.into())),
        }
    }

    /// Whether this handle holds the lock.
    pub fn held(&self) -> bool {
        self.held
    }

    /// Releases the lock.
    pub fn release(&mut self) {
        if self.held {
            let _ = rustix::fs::flock(&self.file, FlockOperation::Unlock);
            self.held = false;
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        self.release();
    }
}

/// The time now in RFC 3339, UTC, with 9 fraction digits and `Z`.
pub fn now_rfc3339() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    rfc3339(now.as_secs(), now.subsec_nanos())
}

/// A time since the epoch in RFC 3339, UTC, with 9 fraction digits and `Z`.
pub fn rfc3339(secs: u64, nanos: u32) -> String {
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // Days to a civil date (Howard Hinnant's algorithm), for days since 1970-01-01.
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{d:02}T{h:02}:{m:02}:{s:02}.{nanos:09}Z")
}

#[cfg(test)]
#[path = "state.test.rs"]
mod tests;
