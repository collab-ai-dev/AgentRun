//! An egress worker (`agentrund egress --settings FILE --id UUID --socket PATH`): a confined
//! child of the worker supervisor, run as a transient systemd service under the network account.
//! It serves one group's admissions from `agentrun-egress` on a current-thread runtime with at
//! most six blocking threads, binds its management socket and, beside it, its metrics socket
//! ([`metrics_socket`], mode 0600), sends `READY=1`, and feeds its watchdog while its runtime
//! turns.
//!
//! [`WorkerUnit`] is the transient unit the supervisor starts a group as (`systemd-run` with the
//! worker's properties), and [`WorkerLauncher`] the way it starts and stops one. The engine's
//! supervisor ([`agentrun_node::egress::EgressSupervisor`]) starts its groups through
//! [`UnitLauncher`], which renders each group's unit and starts it with [`SystemdRun`];
//! [`retain`] keeps the installed executable once by its digest and snapshots the worker's
//! settings as a version; [`first_group`] gives a starting node a place for a networked create
//! before it is ready.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agentrun_egress::{
    AuditLog, Denials, HubBinder, Resolver, Worker, WorkerIdentity, WorkerSettings, version_digest,
};
use agentrun_identity::Uuid;
use agentrun_node_config::NodeConfiguration;
use snafu::IntoError as _;
use tokio_util::sync::CancellationToken;

use crate::error::{DaemonError, Result};
use crate::start::{LANDLOCK, Progress, RunMode, Step, step};
use crate::systemd::{Manager, without_inherited};

/// An egress worker's start order.
pub const START_ORDER: &[Step] = &[
    step("read the version's settings"),
    step("read the address denials"),
    step(LANDLOCK),
    step("open the audit file"),
    step("bind the management socket"),
    step("send READY=1"),
    step("serve the management connection"),
    step("stop"),
];

/// The exit status of a worker whose version files are gone: the node that installed it was
/// removed, so its unit must not start it again (`RestartPreventExitStatus`).
pub const ORPHANED_EXIT: u8 = 78;

/// The exits a worker's unit never restarts: an orphaned worker's, and the service manager's
/// own when the unit's executable (203, `EXEC`) or the paths its sandbox binds (226,
/// `NAMESPACE`) are gone, as they are once the node's system directory was removed. Every other
/// exit restarts after 200 ms.
pub const FINAL_EXITS: [u8; 3] = [ORPHANED_EXIT, 203, 226];

/// Whether the worker of `settings_path` is an orphan: its version's settings file is gone, as
/// it is once its node's system directory was removed. A file that cannot be read for another
/// reason is no orphan: the unit restarts it.
pub fn orphaned(settings_path: &Path) -> bool {
    matches!(settings_path.try_exists(), Ok(false))
}

/// The control process's account, the one peer the management socket accepts.
pub const CONTROL_UID: u32 = 0;

/// The blocking threads of a worker: two, and four for reads of an export image.
pub const BLOCKING_THREADS: usize = 6;

/// The version a settings file belongs to: the name of its version directory
/// (`versions/<version>/settings.json`), else the digest of the settings and denial files.
pub fn version_of(
    settings_path: &Path,
    settings_json: &[u8],
    deny: &[(String, Vec<u8>)],
) -> String {
    let named = settings_path
        .parent()
        .and_then(Path::file_name)
        .and_then(|name| name.to_str())
        .filter(|name| name.len() == 64 && name.bytes().all(|b| b.is_ascii_hexdigit()));
    match named {
        Some(name) => name.to_owned(),
        None => {
            let files: Vec<(&str, &[u8])> = deny
                .iter()
                .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
                .collect();
            version_digest(settings_json, &files)
        }
    }
}

fn unix_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

fn read_file(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|error| DaemonError::io("read", path, error))
}

/// A worker's management socket, and the lock that makes it the group's one worker.
#[derive(Debug)]
pub struct ManagementSocket {
    /// The socket.
    pub listener: tokio::net::UnixListener,
    /// Held as long as the worker serves.
    _lock: std::fs::File,
}

/// Binds the management socket at `path`, mode 0600, replacing a stale one. Refused while
/// another process holds the lock beside it (`management.lock`): that one serves the group, and
/// its socket is not taken from it.
pub fn bind_management(path: &Path) -> Result<ManagementSocket> {
    use std::os::unix::fs::PermissionsExt;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|error| DaemonError::io("create", dir, error))?;
    }
    let lock_path = path.with_extension("lock");
    let lock = std::fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lock_path)
        .map_err(|error| DaemonError::io("open", &lock_path, error))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => {
            return Err(DaemonError::refused(format!(
                "another worker holds {}",
                lock_path.display()
            )));
        }
        Err(std::fs::TryLockError::Error(error)) => {
            return Err(DaemonError::io("lock", &lock_path, error));
        }
    }
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(DaemonError::io("remove the stale socket", path, error)),
    }
    let listener = tokio::net::UnixListener::bind(path)
        .map_err(|error| DaemonError::io("bind the management socket", path, error))?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .map_err(|error| DaemonError::io("restrict", path, error))?;
    Ok(ManagementSocket {
        listener,
        _lock: lock,
    })
}

/// The worker's registry: its families and the log events it dropped.
static REGISTRY: agentrun_metrics::Registry = agentrun_metrics::Registry::new();

/// The metrics socket beside the management socket `socket`: its name with the extension
/// `metrics` (`management.sock` serves its metrics at `management.metrics`).
pub fn metrics_socket(socket: &Path) -> PathBuf {
    socket.with_extension("metrics")
}

/// Binds `GET /metrics` at the private socket `path` and serves it until its token is cancelled.
/// None where the socket cannot bind: a worker's admissions never wait on its metrics.
async fn serve_metrics(path: &Path) -> Option<(CancellationToken, tokio::task::JoinHandle<()>)> {
    REGISTRY.register_collection(&agentrun_egress::METRICS);
    REGISTRY.register(&agentrun_telemetry::LOG_EVENTS_DROPPED);
    let address = agentrun_telemetry::MetricsAddress::Unix(path.to_path_buf());
    let access = agentrun_telemetry::MetricsAccess::default();
    match agentrun_telemetry::MetricsListener::bind(address, &access, &REGISTRY).await {
        Ok(listener) => {
            let stop = CancellationToken::new();
            let served = tokio::spawn(listener.serve(stop.clone().cancelled_owned()));
            Some((stop, served))
        }
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "the worker serves no metrics");
            None
        }
    }
}

/// Runs the worker of group `id` until `stop`, or a stop signal where `mode` follows them.
pub fn run(
    settings_path: &Path,
    id: Uuid,
    socket: &Path,
    manager: Arc<Manager>,
    stop: CancellationToken,
    mode: RunMode,
) -> Result<()> {
    let mut progress = Progress::new("egress", START_ORDER, &manager);
    progress.enter("read the version's settings");
    let json = read_file(settings_path)?;
    let settings = WorkerSettings::from_json(&json).map_err(|error| {
        crate::error::ConfigSnafu {
            path: settings_path,
        }
        .into_error(agentrun_error::BoxError::new(error))
    })?;
    let mut deny = Vec::new();
    for path in &settings.deny_files {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        deny.push((name, read_file(path)?));
    }
    let version = version_of(settings_path, &json, &deny);

    progress.enter("read the address denials");
    let denials = Denials::read(&settings)
        .map_err(|reason| DaemonError::refused(format!("the address denials: {reason}")))?;

    if mode.qualify_host {
        progress.enter(LANDLOCK);
        if let Some(dir) = socket.parent() {
            std::fs::create_dir_all(dir).map_err(|error| DaemonError::io("create", dir, error))?;
        }
        crate::restrict::restrict("egress worker", settings.landlock, |abi| {
            Ok(crate::restrict::egress(
                abi,
                socket,
                settings.audit_file.as_deref(),
            ))
        })?;
    }
    agentrun_telemetry::start_log_writer().map_err(crate::error::boxed("start the log writer"))?;

    let runtime = tokio::runtime::Builder::new_current_thread()
        .max_blocking_threads(BLOCKING_THREADS)
        .enable_all()
        .build()
        .map_err(|error| DaemonError::refused(format!("the runtime cannot start: {error}")))?;
    let shared = &manager;
    runtime.block_on(async move {
        let manager = shared;
        progress.enter("open the audit file");
        let worker_name = id.to_string();
        let audit = match &settings.audit_file {
            Some(file) => Some(Arc::new(
                AuditLog::open(
                    file,
                    &worker_name,
                    settings.audit_rotate_mib << 20,
                    settings.audit_queue_records as usize,
                )
                .map_err(|error| DaemonError::io("open the audit file", file, error))?,
            )),
            None => None,
        };
        let resolver = Arc::new(Resolver::new(settings.dns_resolver, settings.dns_timeout()));
        let binder = HubBinder::new(
            Arc::new(settings.clone()),
            resolver,
            audit,
            tokio::runtime::Handle::current(),
        );
        let identity = WorkerIdentity {
            id: id.as_bytes().to_vec(),
            version,
            pid: i32::try_from(std::process::id()).unwrap_or(i32::MAX),
            start_time: crate::remote::own_start_time(),
            started_at: unix_millis() / 1_000,
        };
        let mut worker = Worker::new(settings, identity, Arc::new(denials), binder);

        progress.enter("bind the management socket");
        let management = bind_management(socket)?;
        let metrics = serve_metrics(&metrics_socket(socket)).await;

        progress.enter("send READY=1");
        manager.ready(&format!("group {worker_name} serves"));
        let watchdog = CancellationToken::new();
        {
            let manager = Arc::clone(manager);
            let stop = watchdog.clone();
            // The runtime has one thread: a feed that runs is a runtime that turns. A loop that
            // waits, for a control process that reads nothing say, ends no flow: the beats it
            // owes are what tells that process of it.
            tokio::spawn(async move { manager.feed_watchdog(|| true, stop).await });
        }

        progress.enter("serve the management connection");
        let control_uid = mode.qualify_host.then_some(CONTROL_UID);
        let stopping = crate::remote::stopped(stop, mode.signals);
        tokio::pin!(stopping);
        loop {
            let accepted = tokio::select! {
                () = &mut stopping => break,
                accepted = management.listener.accept() => accepted,
            };
            let stream = match accepted {
                Ok((stream, _)) => stream,
                Err(error) => {
                    tracing::warn!(%error, "an accept failed");
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    continue;
                }
            };
            // One management connection at a time: a newer one replaces a lost one.
            tokio::select! {
                () = &mut stopping => break,
                served = agentrun_egress::channel::serve_management(
                    stream,
                    &mut worker,
                    control_uid,
                    unix_millis,
                ) => {
                    if let Err(error) = served {
                        tracing::info!(%error, "the management connection ended");
                    }
                }
            }
        }

        progress.enter("stop");
        manager.stopping("the group's flows end");
        watchdog.cancel();
        if let Some((stop, served)) = metrics {
            stop.cancel();
            let _ = served.await;
        }
        Ok(())
    })
}

/// One group's transient unit, as the supervisor starts it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerUnit {
    /// The group.
    pub id: Uuid,
    /// The unit's name.
    pub unit: String,
    /// The retained executable.
    pub executable: PathBuf,
    /// The version's settings.
    pub settings: PathBuf,
    /// The worker's directory, which holds its sockets.
    pub worker_dir: PathBuf,
    /// The management socket.
    pub socket: PathBuf,
    /// The account: a numeric ID, or the network account's name.
    pub user: String,
    /// `MemoryMax`, in MiB.
    pub memory_max_mib: u64,
    /// Directories covered by an empty read-only file system: the system directory and each
    /// data directory.
    pub hidden: Vec<PathBuf>,
    /// The retained executables and versions, bound back read-only.
    pub cache: Vec<PathBuf>,
    /// Secret files made inaccessible.
    pub secrets: Vec<PathBuf>,
    /// Files and directories the worker reads that a hidden directory would cover.
    pub read_only: Vec<PathBuf>,
    /// The audit file's directory, where the worker audits.
    pub audit_dir: Option<PathBuf>,
}

/// The worker supervisor's directory under the system directory.
pub fn workers_dir(system_dir: &Path) -> PathBuf {
    system_dir.join("egress-workers")
}

impl WorkerUnit {
    /// The unit of group `id`, running the executable retained as `binary` (its SHA-256 in
    /// hex) with the settings of `version`.
    pub fn of(configuration: &NodeConfiguration, id: Uuid, binary: &str, version: &str) -> Self {
        let node = &configuration.node;
        let network = &configuration.network;
        let workers = workers_dir(&node.system_dir);
        let simple = id.to_string();
        let worker_dir = node.run_dir.join("net").join("e").join(&simple);
        let mut hidden = vec![node.system_dir.clone()];
        for dir in node.data_dirs() {
            if !hidden.contains(&dir) {
                hidden.push(dir);
            }
        }
        let auth = &configuration.auth;
        let secrets: Vec<PathBuf> = [
            auth.ticket_seed_file.as_ref(),
            auth.admin_token_file.as_ref(),
            auth.control_token_file.as_ref(),
            node.node_token_file.as_ref(),
        ]
        .into_iter()
        .flatten()
        .cloned()
        .collect();
        let read_only = [
            network.native.policy_directory.as_ref(),
            network.deny_always_file.as_ref(),
            network.internal_allow_file.as_ref(),
        ]
        .into_iter()
        .flatten()
        .filter(|path| hidden.iter().any(|dir| path.starts_with(dir)))
        .cloned()
        .collect();
        WorkerUnit {
            id,
            unit: format!("agentrun-egress-{simple}.service"),
            executable: workers.join("objects").join(binary).join("agentrund"),
            settings: workers.join("versions").join(version).join("settings.json"),
            socket: worker_dir.join("management.sock"),
            worker_dir,
            user: network
                .native
                .net_uid
                .map_or_else(|| crate::net::NET_ACCOUNT.to_owned(), |uid| uid.to_string()),
            memory_max_mib: network.native.workers.memory_max_mib,
            hidden,
            cache: vec![workers.join("objects"), workers.join("versions")],
            secrets,
            read_only,
            audit_dir: network
                .audit
                .file
                .as_ref()
                .and_then(|file| file.parent())
                .map(Path::to_path_buf),
        }
    }

    /// Makes the worker directory the unit writes (`ReadWritePaths`), which must exist before
    /// the service manager sets the unit's namespace up: mode 0700, the network account's
    /// (`net_uid`) where the process may give it.
    pub fn prepare(&self, net_uid: Option<u32>) -> Result<()> {
        use std::os::unix::fs::PermissionsExt;
        let dir = &self.worker_dir;
        std::fs::create_dir_all(dir).map_err(|error| DaemonError::io("create", dir, error))?;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))
            .map_err(|error| DaemonError::io("restrict", dir, error))?;
        if let Some(uid) = net_uid
            && rustix::process::geteuid().is_root()
        {
            std::os::unix::fs::chown(dir, Some(uid), None)
                .map_err(|error| DaemonError::io("give", dir, error))?;
        }
        Ok(())
    }

    /// The unit's properties, as `systemd-run --property` takes them.
    pub fn properties(&self) -> Vec<String> {
        let paths = |paths: &[PathBuf], suffix: &str, prefix: &str| -> String {
            paths
                .iter()
                .map(|path| format!("{prefix}{}{suffix}", path.display()))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let capabilities = "CAP_NET_RAW CAP_SYS_ADMIN CAP_NET_BIND_SERVICE";
        let mut properties = vec![
            format!("User={}", self.user),
            "Restart=always".to_owned(),
            "RestartSec=200ms".to_owned(),
            format!(
                "RestartPreventExitStatus={}",
                FINAL_EXITS.map(|status| status.to_string()).join(" ")
            ),
            "WatchdogSec=20s".to_owned(),
            "TimeoutStartSec=20s".to_owned(),
            "TimeoutStopSec=10s".to_owned(),
            "StartLimitIntervalSec=0".to_owned(),
            "LimitNOFILE=1048576".to_owned(),
            // The threads a worker starts are 16: its loops, the resolver's, the log's and the
            // audit's. A thread that cannot start is a worker that ends.
            "TasksMax=32".to_owned(),
            format!("MemoryMax={}M", self.memory_max_mib),
            format!("CapabilityBoundingSet={capabilities}"),
            format!("AmbientCapabilities={capabilities}"),
            "NoNewPrivileges=yes".to_owned(),
            "ProtectSystem=strict".to_owned(),
            "ProtectHome=yes".to_owned(),
            "PrivateTmp=yes".to_owned(),
            "PrivateDevices=yes".to_owned(),
            "ProtectControlGroups=yes".to_owned(),
            "ProtectKernelTunables=yes".to_owned(),
            "ProtectKernelModules=yes".to_owned(),
            "RestrictNamespaces=net".to_owned(),
            "RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6".to_owned(),
            "RestrictSUIDSGID=yes".to_owned(),
            "LockPersonality=yes".to_owned(),
            format!("TemporaryFileSystem={}", paths(&self.hidden, ":ro", "")),
            format!("BindReadOnlyPaths={}", paths(&self.cache, "", "")),
            format!("ReadWritePaths={}", self.worker_dir.display()),
        ];
        if !self.secrets.is_empty() {
            properties.push(format!(
                "InaccessiblePaths={}",
                paths(&self.secrets, "", "-")
            ));
        }
        if !self.read_only.is_empty() {
            properties.push(format!(
                "BindReadOnlyPaths={}",
                paths(&self.read_only, "", "")
            ));
        }
        if let Some(dir) = &self.audit_dir {
            properties.push(format!("ReadWritePaths={}", dir.display()));
        }
        properties
    }

    /// The worker's own command line.
    pub fn worker_command(&self) -> Vec<OsString> {
        vec![
            self.executable.clone().into_os_string(),
            "egress".into(),
            "--settings".into(),
            self.settings.clone().into_os_string(),
            "--id".into(),
            self.id.to_string().into(),
            "--socket".into(),
            self.socket.clone().into_os_string(),
        ]
    }

    /// `systemd-run`'s arguments that start the unit.
    pub fn systemd_run(&self) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec![
            "--quiet".into(),
            "--collect".into(),
            format!("--unit={}", self.unit).into(),
            "--service-type=notify".into(),
        ];
        for property in self.properties() {
            args.push(format!("--property={property}").into());
        }
        args.push("--".into());
        args.extend(self.worker_command());
        args
    }
}

/// How the supervisor starts and stops a group's unit.
pub trait WorkerLauncher: Send + Sync + std::fmt::Debug {
    /// Starts `unit`; answers once its worker said that it serves.
    fn start(&self, unit: &WorkerUnit) -> Result<()>;
    /// Stops the unit named `unit`; answers once its process is gone.
    fn stop(&self, unit: &str) -> Result<()>;
    /// Whether the unit named `unit` has no process and is started no more. One that cannot be
    /// told of may live.
    fn is_gone(&self, unit: &str) -> bool;
}

/// Starts each group as a transient unit through `systemd-run`, stops it through `systemctl`.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemdRun;

/// How long a client of the service manager may take. The unit's own `TimeoutStartSec` and
/// `TimeoutStopSec` end a start and a stop before that: a client still there then waits for a
/// service manager that does not answer.
const CLIENT_WAIT: Duration = Duration::from_secs(25);

/// Runs `program` for at most `wait` and answers what it wrote; an error where it refused.
fn run_for(wait: Duration, program: &str, args: &[OsString]) -> Result<String> {
    use std::io::Read as _;
    use std::process::Stdio;
    let mut command = std::process::Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped());
    let mut child = without_inherited(&mut command)
        .spawn()
        .map_err(|error| DaemonError::io("start", program, error))?;
    let until = Instant::now() + wait;
    let status = loop {
        let ended = child
            .try_wait()
            .map_err(|error| DaemonError::io("wait for", program, error))?;
        if let Some(status) = ended {
            break status;
        }
        if Instant::now() >= until {
            let _ = child.kill();
            let _ = child.wait();
            return Err(DaemonError::refused(format!(
                "{program} did not end within {} ms",
                wait.as_millis()
            )));
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    if !status.success() {
        return Err(DaemonError::refused(format!("{program} answered {status}")));
    }
    let mut text = String::new();
    if let Some(mut out) = child.stdout.take() {
        out.read_to_string(&mut text)
            .map_err(|error| DaemonError::io("read the answer of", program, error))?;
    }
    Ok(text)
}

impl WorkerLauncher for SystemdRun {
    fn start(&self, unit: &WorkerUnit) -> Result<()> {
        run_for(CLIENT_WAIT, "systemd-run", &unit.systemd_run()).map(|_| ())
    }

    fn stop(&self, unit: &str) -> Result<()> {
        let stopped = run_for(CLIENT_WAIT, "systemctl", &["stop".into(), unit.into()]);
        gone_is_stopped(stopped, || self.is_gone(unit))
    }

    fn is_gone(&self, unit: &str) -> bool {
        let args = ["show", "--property=ActiveState", "--value", unit].map(OsString::from);
        run_for(CLIENT_WAIT, "systemctl", &args)
            .inspect_err(|error| tracing::warn!(unit, %error, "the service manager does not tell of an egress worker's unit"))
            .is_ok_and(|state| is_gone_state(state.trim()))
    }
}

/// A stop refused of a unit that has no process is done: the service manager forgets a transient
/// unit as it ends, and refuses to stop one that it does not know.
fn gone_is_stopped(stopped: Result<String>, is_gone: impl FnOnce() -> bool) -> Result<()> {
    match stopped {
        Err(error) if !is_gone() => Err(error),
        _ => Ok(()),
    }
}

/// Whether a unit in `state` (`ActiveState`) has no process and none coming: one that waits for
/// its restart is `activating`, and one the service manager never heard of is `inactive`.
fn is_gone_state(state: &str) -> bool {
    matches!(state, "inactive" | "failed")
}

/// The supervisor's launcher: each group's transient unit rendered from the node file, started
/// and stopped through `launcher` ([`SystemdRun`] on a host).
#[derive(Debug)]
pub struct UnitLauncher<L: WorkerLauncher = SystemdRun> {
    configuration: NodeConfiguration,
    launcher: L,
}

impl<L: WorkerLauncher> UnitLauncher<L> {
    /// Units of `configuration`'s node started through `launcher`.
    pub fn new(configuration: NodeConfiguration, launcher: L) -> Self {
        UnitLauncher {
            configuration,
            launcher,
        }
    }
}

impl<L: WorkerLauncher> agentrun_node::egress::WorkerLauncher for UnitLauncher<L> {
    fn unit_of(&self, id: &Uuid) -> String {
        format!("agentrun-egress-{id}.service")
    }

    fn start(
        &self,
        group: &agentrun_node::egress::WorkerGroup,
    ) -> std::result::Result<(), agentrun_error::BoxError> {
        let unit = WorkerUnit::of(&self.configuration, group.id, &group.binary, &group.version);
        unit.prepare(self.configuration.network.native.net_uid)
            .map_err(agentrun_error::BoxError::new)?;
        self.launcher
            .start(&unit)
            .map_err(agentrun_error::BoxError::new)
    }

    fn stop(&self, unit: &str) -> std::result::Result<(), agentrun_error::BoxError> {
        self.launcher
            .stop(unit)
            .map_err(agentrun_error::BoxError::new)
    }

    fn is_gone(&self, unit: &str) -> bool {
        self.launcher.is_gone(unit)
    }
}

/// The bytes a retention reads at once.
const RETAIN_CHUNK: usize = 1 << 20;

/// A file's fingerprint: what must not change while it is retained.
fn fingerprint(path: &Path) -> Result<(u64, u64, i64, i64)> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path).map_err(|error| DaemonError::io("read", path, error))?;
    Ok((meta.ino(), meta.len(), meta.mtime(), meta.mtime_nsec()))
}

/// Retains the executable `source` once by its SHA-256 at
/// `<system_dir>/egress-workers/objects/<sha256>/agentrund` (mode 0555, never replaced) and
/// snapshots the worker's settings and address-denial files at `versions/<version>/`; answers
/// the version the supervisor offers.
pub fn retain(
    configuration: &NodeConfiguration,
    source: &Path,
) -> Result<agentrun_node::egress::WorkerVersion> {
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    use std::os::unix::fs::PermissionsExt;
    let workers = workers_dir(&configuration.node.system_dir);
    let objects = workers.join("objects");
    let versions = workers.join("versions");
    for dir in [&workers, &objects, &versions] {
        std::fs::create_dir_all(dir).map_err(|error| DaemonError::io("create", dir, error))?;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755))
            .map_err(|error| DaemonError::io("restrict", dir, error))?;
    }
    let before = fingerprint(source)?;
    let staged = objects.join(format!(".retain-{}", std::process::id()));
    let mut input =
        std::fs::File::open(source).map_err(|error| DaemonError::io("read", source, error))?;
    let mut output =
        std::fs::File::create(&staged).map_err(|error| DaemonError::io("stage", &staged, error))?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; RETAIN_CHUNK];
    loop {
        let read = input
            .read(&mut buffer)
            .map_err(|error| DaemonError::io("read", source, error))?;
        let Some(chunk) = buffer.get(..read).filter(|chunk| !chunk.is_empty()) else {
            break;
        };
        hasher.update(chunk);
        output
            .write_all(chunk)
            .map_err(|error| DaemonError::io("stage", &staged, error))?;
    }
    drop(output);
    if fingerprint(source)? != before {
        let _ = std::fs::remove_file(&staged);
        return Err(DaemonError::refused(
            "worker executable changed while being retained",
        ));
    }
    let binary = hex::encode(hasher.finalize());
    let held = objects.join(&binary);
    let target = held.join("agentrund");
    std::fs::create_dir_all(&held).map_err(|error| DaemonError::io("create", &held, error))?;
    std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o555))
        .map_err(|error| DaemonError::io("restrict", &staged, error))?;
    // Never replaced: a link that finds the executable there leaves it.
    match std::fs::hard_link(&staged, &target) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => {
            let _ = std::fs::remove_file(&staged);
            return Err(DaemonError::io("retain the executable at", &target, error));
        }
    }
    let _ = std::fs::remove_file(&staged);

    let settings = WorkerSettings {
        landlock: configuration.node.landlock,
        ..WorkerSettings::from_network(&configuration.network)
    };
    let json = settings.to_json().map_err(|error| {
        DaemonError::refused(format!("the worker's settings do not encode: {error}"))
    })?;
    let mut deny = Vec::new();
    for path in &settings.deny_files {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        deny.push((name, read_file(path)?));
    }
    let files: Vec<(&str, &[u8])> = deny
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    let version = version_digest(&json, &files);
    let dir = versions.join(&version);
    std::fs::create_dir_all(&dir).map_err(|error| DaemonError::io("create", &dir, error))?;
    std::fs::write(dir.join("settings.json"), &json)
        .map_err(|error| DaemonError::io("snapshot the settings in", &dir, error))?;
    for (name, bytes) in &deny {
        std::fs::write(dir.join(name), bytes)
            .map_err(|error| DaemonError::io("snapshot a denial file in", &dir, error))?;
    }
    Ok(agentrun_node::egress::WorkerVersion { version, binary })
}

fn new_supervisor(
    configuration: &NodeConfiguration,
    boot_id: &str,
    launcher: Arc<dyn agentrun_node::egress::WorkerLauncher>,
) -> agentrun_node::egress::EgressSupervisor {
    let workers = &configuration.network.native.workers;
    agentrun_node::egress::EgressSupervisor::new(
        workers_dir(&configuration.node.system_dir),
        agentrun_node::egress::SupervisorSettings {
            max_executions: usize::try_from(workers.max_executions).unwrap_or(usize::MAX),
            max_processes: usize::try_from(workers.max_processes).unwrap_or(usize::MAX),
            spare_groups: usize::try_from(
                workers.spares(configuration.node.max_concurrent_restores),
            )
            .unwrap_or(usize::MAX),
        },
        boot_id,
        launcher,
    )
}

/// What a start did to have a place for a networked create before the node is ready.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FirstGroup {
    /// The groups an earlier process of this boot recorded, taken back.
    pub taken: usize,
    /// What was found of their workers.
    pub found: agentrun_node::egress::Verified,
    /// Whether a group was started; else a version taken back had a place.
    pub started: bool,
    /// How long retaining the installed executable took.
    pub retained: Duration,
    /// How long the whole preparation took.
    pub took: Duration,
}

/// The supervisor of a node with native networking, ready for a networked create before the
/// node is: its groups of the host's boot `boot_id` taken back and their workers asked, each one
/// whose process is gone started again, the installed executable `source` retained and offered, and,
/// where no version taken back has a place, one group of the candidate started, which makes the
/// candidate active. The other spare groups are left to the background, off the start's path.
///
/// Refused where no version takes an execution after that (the group did not start, the
/// executable was not retained, or the process bound is reached): such a node would take
/// networked creates it can only fail. A failed candidate is remembered by this process only,
/// so the start the service manager makes next offers it again; a node that holds networked
/// sandboxes took their groups back and never waits here.
pub fn first_group(
    configuration: &NodeConfiguration,
    boot_id: &str,
    source: &Path,
    launcher: Arc<dyn agentrun_node::egress::WorkerLauncher>,
) -> Result<(agentrun_node::egress::EgressSupervisor, FirstGroup)> {
    let began = Instant::now();
    let supervisor = new_supervisor(configuration, boot_id, launcher);
    let taken = supervisor.recover();
    let run_dir = &configuration.node.run_dir;
    let found = supervisor.verify(&|group| crate::native::feed::answers(run_dir, group));
    let retaining = Instant::now();
    let not_retained = match retain(configuration, source) {
        Ok(version) => {
            supervisor.offer_version(version);
            None
        }
        Err(error) => Some(error),
    };
    let retained = retaining.elapsed();
    let started = if supervisor.has_place() {
        false
    } else {
        supervisor
            .prepare()
            .map_err(|error| DaemonError::component("start the first egress worker group", error))?
    };
    if !supervisor.has_place() {
        return Err(not_retained.unwrap_or_else(|| {
            DaemonError::refused(
                "no egress worker group can take an execution: network.native.workers.max_processes is reached",
            )
        }));
    }
    if let Some(error) = not_retained {
        tracing::warn!(%error, "the worker executable is not retained: the groups taken back serve");
    }
    let first = FirstGroup {
        taken,
        found,
        started,
        retained,
        took: began.elapsed(),
    };
    tracing::info!(
        taken,
        ?found,
        started,
        retain_ms = u64::try_from(first.retained.as_millis()).unwrap_or(u64::MAX),
        took_ms = u64::try_from(first.took.as_millis()).unwrap_or(u64::MAX),
        "an egress worker group takes executions"
    );
    Ok((supervisor, first))
}

#[cfg(test)]
#[path = "egress.test.rs"]
mod tests;
