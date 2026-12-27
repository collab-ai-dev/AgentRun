//! The exporter: a node-owned virtiofsd over a directory session, so a host directory reaches a
//! guest as a live filesystem. An acquire starts the daemon (`--socket-path`, `--shared-dir`, the
//! cache preset's flags, `--readonly` for a read-only mount), writes an owner manifest with its
//! pid and start time, and waits until its socket is bound. The daemon is identified by pid and
//! start time, so a reused pid is never stopped, and it outlives the control process: a restart
//! adopts it by its manifest.
//!
//! The daemon's socket, manifest and log live in one directory of the run directory, named by the
//! session's kind and the first [`NAME_DIGITS`] digits of its digest: `exp-<digits>.sock`,
//! `.json`, `.log`, so the socket's path stays within what a Unix socket's address holds. The
//! manifest names the whole session: files another session's manifest claims are never its.
//! Nothing connects to the socket to probe it, since a virtiofsd serves the first frontend that
//! connects.

use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use agentrun_domain::MountAccess;
use agentrun_error::BoxError;
use agentrun_identity::{MountSessionId, MountSessionKind};
use agentrun_vmm_ir::HostPath;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::declaration::{CachePreset, MAX_SOCKET_PATH_BYTES};
use crate::error::{
    DescriptionSnafu, EndpointSnafu, IoSnafu, MisplacedSnafu, Result, SocketPathSnafu, TimeoutSnafu,
};
use crate::provider::{AcquireDisposition, AcquireRequest, Health, Provider, Release, wrong_kind};
use crate::session::{Endpoint, SessionIdentity, SessionRecord, prove_socket};

/// The longest an acquire waits for the daemon's socket, within the sandbox's budget.
pub const READY_WITHIN: Duration = Duration::from_secs(10);
/// How long a release waits for the daemon to end after `SIGTERM`, before `SIGKILL`.
pub const STOP_WITHIN: Duration = Duration::from_secs(2);
/// How often a wait looks again.
const POLL: Duration = Duration::from_millis(5);
/// The digits of a session's digest that name its daemon's files.
pub const NAME_DIGITS: usize = 16;
/// The bytes of a daemon socket's name: `exp-`, the digits, `.sock`.
pub const SOCKET_NAME_BYTES: usize = "exp-".len() + NAME_DIGITS + ".sock".len();

/// The name a session's daemon files take: its kind up to the dash and the first
/// [`NAME_DIGITS`] digits.
fn short_name(session: &MountSessionId) -> String {
    let text = session.to_string();
    match text.split_once('-') {
        Some((kind, digits)) => {
            format!("{kind}-{}", digits.get(..NAME_DIGITS).unwrap_or(digits))
        }
        None => text,
    }
}

/// What identifies one daemon of the exporter.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExporterManifest {
    pub session: MountSessionId,
    pub pid: u32,
    /// The process's start time in clock ticks: a pid of another start is another process.
    pub start_ticks: u64,
    pub socket: HostPath,
    pub shared_dir: HostPath,
}

/// The daemon's arguments for one session.
pub fn virtiofsd_args(
    socket: &HostPath,
    shared_dir: &HostPath,
    access: MountAccess,
    cache: CachePreset,
) -> Vec<String> {
    let mut args = vec![
        format!("--socket-path={socket}"),
        format!("--shared-dir={shared_dir}"),
    ];
    args.extend(cache.virtiofsd_args().iter().map(|arg| (*arg).to_owned()));
    if access == MountAccess::ReadOnly {
        args.push("--readonly".to_owned());
    }
    args
}

/// The node's exporter: one virtiofsd for each exporter session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exporter {
    binary: PathBuf,
    dir: PathBuf,
}

/// Whether the process `pid` runs, started at `start_ticks`, and is not a zombie.
#[cfg(target_os = "linux")]
fn runs(pid: u32, start_ticks: u64) -> bool {
    let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return false;
    };
    let zombie = stat
        .rfind(')')
        .and_then(|end| stat.get(end + 1..))
        .and_then(|after| after.split_ascii_whitespace().next())
        .is_some_and(|state| state == "Z" || state == "X");
    !zombie && agentrun_vmm_driver::discovery::parse_start_ticks(&stat) == Some(start_ticks)
}

/// A host without `/proc` shows no process of the exporter.
#[cfg(not(target_os = "linux"))]
fn runs(_pid: u32, _start_ticks: u64) -> bool {
    false
}

/// The start time of the process `pid`.
#[cfg(target_os = "linux")]
fn start_ticks(pid: u32) -> Option<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    agentrun_vmm_driver::discovery::parse_start_ticks(&stat)
}

#[cfg(not(target_os = "linux"))]
fn start_ticks(_pid: u32) -> Option<u64> {
    None
}

fn signal(pid: u32, signal: rustix::process::Signal) {
    let pid = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw);
    if let Some(pid) = pid {
        let _ = rustix::process::kill_process(pid, signal);
    }
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn is_socket(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_socket())
}

impl Exporter {
    /// The exporter that runs `binary` (`vmm.virtiofsd`), its daemons' files in `dir`.
    pub fn new(binary: PathBuf, dir: PathBuf) -> Self {
        Exporter { binary, dir }
    }

    /// The directory of the daemons' files.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    fn file(&self, session: &MountSessionId, extension: &str) -> PathBuf {
        self.dir
            .join(format!("{}.{extension}", short_name(session)))
    }

    /// The bytes of a daemon socket's path in this exporter's directory.
    pub fn socket_path_bytes(&self) -> usize {
        self.dir
            .as_os_str()
            .len()
            .saturating_add(1)
            .saturating_add(SOCKET_NAME_BYTES)
    }

    /// The socket of a session's daemon; refused where its path is past what a Unix socket's
    /// address holds, before anything starts.
    pub fn socket(&self, session: &MountSessionId) -> Result<HostPath> {
        let path = self.file(session, "sock");
        let bytes = path.as_os_str().len();
        if bytes > MAX_SOCKET_PATH_BYTES {
            return SocketPathSnafu {
                path: path.display().to_string(),
                bytes,
                most: MAX_SOCKET_PATH_BYTES,
            }
            .fail();
        }
        HostPath::from_path(&path).context(DescriptionSnafu {
            what: "an exporter's socket path",
        })
    }

    /// The manifest written under a session's name, whichever session it names.
    fn written(&self, session: &MountSessionId) -> Option<ExporterManifest> {
        let bytes = fs::read(self.file(session, "json")).ok()?;
        serde_json::from_slice::<ExporterManifest>(&bytes).ok()
    }

    /// The owner manifest of a session's daemon, where one is written.
    pub fn manifest(&self, session: &MountSessionId) -> Option<ExporterManifest> {
        self.written(session)
            .filter(|manifest| manifest.session == *session)
    }

    /// Whether another session's manifest claims the files of this session's name.
    fn taken_by_another(&self, session: &MountSessionId) -> bool {
        self.written(session)
            .is_some_and(|manifest| manifest.session != *session)
    }

    /// The endpoint of a session's daemon that runs as its manifest says, with its socket bound.
    fn adopt(&self, session: &MountSessionId) -> Option<Endpoint> {
        let manifest = self.manifest(session)?;
        if !runs(manifest.pid, manifest.start_ticks) {
            return None;
        }
        prove_socket(&manifest.socket).ok()
    }

    /// Stops a session's daemon, where its manifest names one that runs, and removes its files;
    /// files another session claims are left.
    pub fn stop(&self, session: &MountSessionId) -> Result<()> {
        if self.taken_by_another(session) {
            return Ok(());
        }
        if let Some(manifest) = self.manifest(session)
            && runs(manifest.pid, manifest.start_ticks)
        {
            signal(manifest.pid, rustix::process::Signal::TERM);
            let until = Instant::now() + STOP_WITHIN;
            while runs(manifest.pid, manifest.start_ticks) && Instant::now() < until {
                std::thread::sleep(POLL);
            }
            if runs(manifest.pid, manifest.start_ticks) {
                signal(manifest.pid, rustix::process::Signal::KILL);
            }
        }
        for extension in ["sock", "json", "log"] {
            let path = self.file(session, extension);
            remove(&path).context(IoSnafu {
                what: format!("remove the exporter's {}", path.display()),
            })?;
        }
        Ok(())
    }

    fn identity(
        session: &SessionRecord,
    ) -> std::result::Result<(MountAccess, CachePreset), BoxError> {
        match &session.identity {
            SessionIdentity::Exporter { access, cache, .. } => Ok((*access, *cache)),
            _ => Err(BoxError::new(wrong_kind(
                session,
                MountSessionKind::Exporter,
            ))),
        }
    }

    /// Starts the daemon of `session` over `shared_dir`, or answers the one that runs.
    fn start(
        &self,
        session: &MountSessionId,
        shared_dir: &HostPath,
        access: MountAccess,
        cache: CachePreset,
        deadline: Instant,
    ) -> Result<Endpoint> {
        if let Some(endpoint) = self.adopt(session) {
            return Ok(endpoint);
        }
        if self.taken_by_another(session) {
            return MisplacedSnafu {
                what: session.to_string(),
                reason: "another session's daemon holds the files of the exporter's name",
            }
            .fail();
        }
        self.stop(session)?;
        if !cfg!(target_os = "linux") {
            return crate::error::node_infeasible(
                "an exporter",
                "a node-owned virtiofsd runs on Linux alone",
            );
        }
        let io = |what: &str| IoSnafu {
            what: format!("{what} the exporter of session {session}"),
        };
        fs::create_dir_all(&self.dir).context(io("make the directory of"))?;
        let socket = self.socket(session)?;
        let log = fs::File::create(self.file(session, "log")).context(io("open the log of"))?;
        let mut child = Command::new(&self.binary)
            .args(virtiofsd_args(&socket, shared_dir, access, cache))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(log)
            // Its own process group: a signal to the control process's group never reaches it.
            .process_group(0)
            .spawn()
            .context(io("start"))?;
        let pid = child.id();
        let Some(ticks) = start_ticks(pid) else {
            let _ = child.kill();
            let _ = child.wait();
            return EndpointSnafu {
                endpoint: socket.to_string(),
                reason: "the daemon's start time cannot be read",
            }
            .fail();
        };
        let manifest = ExporterManifest {
            session: session.clone(),
            pid,
            start_ticks: ticks,
            socket: socket.clone(),
            shared_dir: shared_dir.clone(),
        };
        let written = serde_json::to_vec(&manifest)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
            .and_then(|bytes| {
                let staged = self.file(session, "json.tmp");
                fs::write(&staged, bytes)?;
                fs::rename(&staged, self.file(session, "json"))
            });
        if let Err(error) = written {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error).context(io("write the owner manifest of"));
        }
        let until = deadline.min(Instant::now() + READY_WITHIN);
        let ready = loop {
            if is_socket(socket.as_path()) {
                break true;
            }
            match child.try_wait() {
                Ok(Some(_)) | Err(_) => break false,
                Ok(None) if Instant::now() >= until => break false,
                Ok(None) => std::thread::sleep(POLL),
            }
        };
        // The daemon is this process's child until it ends: a thread reaps it.
        let reaped = std::thread::Builder::new()
            .name("virtiofsd-reap".to_owned())
            .spawn(move || {
                let _ = child.wait();
            });
        if reaped.is_err() {
            tracing::warn!(%session, "no thread reaps the exporter's daemon");
        }
        if !ready {
            let _ = self.stop(session);
            return TimeoutSnafu {
                what: format!("the exporter of session {session} binding its socket"),
                budget: READY_WITHIN,
            }
            .fail();
        }
        tracing::info!(%session, pid, shared = %shared_dir, "an exporter's daemon started");
        // The daemon made its socket under the mask this process inherited, which may leave it
        // writable by the group (a login's 0002): the node's own daemon's socket is the node's
        // to narrow, before the proof every socket endpoint takes.
        if let Ok(metadata) = fs::symlink_metadata(socket.as_path())
            && metadata.file_type().is_socket()
            && metadata.permissions().mode() & 0o022 != 0
        {
            let narrowed = metadata.permissions().mode() & 0o7755;
            fs::set_permissions(socket.as_path(), fs::Permissions::from_mode(narrowed))
                .context(io("narrow the socket of"))?;
        }
        prove_socket(&socket)
    }
}

impl Provider for Exporter {
    fn acquire(&self, request: &AcquireRequest<'_>) -> std::result::Result<Endpoint, BoxError> {
        let (access, cache) = Exporter::identity(request.session)?;
        let Some(Endpoint::Directory { path }) = request.inner else {
            return Err(BoxError::new(
                MisplacedSnafu {
                    what: request.session.id.to_string(),
                    reason: "an exporter stands on a directory session's endpoint",
                }
                .build(),
            ));
        };
        // A socket's path past its bound is refused before anything starts.
        self.socket(&request.session.id).map_err(BoxError::new)?;
        self.start(&request.session.id, path, access, cache, request.deadline)
            .map_err(BoxError::new)
    }

    fn disposition(
        &self,
        session: &SessionRecord,
    ) -> std::result::Result<AcquireDisposition, BoxError> {
        Exporter::identity(session)?;
        Ok(match self.adopt(&session.id) {
            Some(endpoint) => AcquireDisposition::Applied(endpoint),
            None => {
                self.stop(&session.id).map_err(BoxError::new)?;
                AcquireDisposition::NotApplied
            }
        })
    }

    fn probe(&self, session: &SessionRecord) -> std::result::Result<Health, BoxError> {
        Exporter::identity(session)?;
        let Some(manifest) = self.manifest(&session.id) else {
            return Ok(Health::Missing);
        };
        if !runs(manifest.pid, manifest.start_ticks) {
            return Ok(Health::Missing);
        }
        Ok(match prove_socket(&manifest.socket) {
            Ok(endpoint) if session.endpoint.as_ref().is_none_or(|e| *e == endpoint) => {
                Health::Healthy
            }
            _ => Health::Stale,
        })
    }

    fn reacquire(&self, request: &AcquireRequest<'_>) -> std::result::Result<Endpoint, BoxError> {
        self.stop(&request.session.id).map_err(BoxError::new)?;
        self.acquire(request)
    }

    fn release(
        &self,
        session: &SessionRecord,
        _deadline: Instant,
    ) -> std::result::Result<Release, BoxError> {
        Exporter::identity(session)?;
        self.stop(&session.id).map_err(BoxError::new)?;
        Ok(Release::Done)
    }
}

#[cfg(test)]
#[path = "exporter.test.rs"]
mod tests;
