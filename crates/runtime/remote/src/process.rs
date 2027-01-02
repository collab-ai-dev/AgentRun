//! The remote process's unit: its start order, its runtimes, what it runs while it serves, and
//! its stop. The `agentrund` binary composes it: it takes the descriptors systemd kept, sends
//! `READY=1` when [`RemoteProcess::start`] says the socket is bound, and feeds the watchdog.
//!
//! Start order (the binary's share in brackets):
//! 1. [take the kept descriptors];
//! 2. the thread bound against `kernel.pid_max`, `kernel.threads-max` and every `pids.max` of
//!    its cgroup and their ancestors ([`ThreadBound::check`]);
//! 3. `<run_dir>/remote.lock`, a POSIX record lock: another holder refuses the start
//!    ([`ProcessLock`]);
//! 4. the descriptor limit raised to what it needs and its table sized for them; an I/O flusher
//!    ([`raise_descriptor_limit`], [`size_descriptor_table`],
//!    [`mark_io_flusher`]);
//! 5. two runtimes: serving and background ([`Runtimes`]);
//! 6. a live backing record of another channel major refuses the start;
//! 7. the socket bound, mode 0600 ([`bind_socket`]) [and `READY=1`]; the channel answers from
//!    then on, first as recovering;
//! 8. the peer endpoint, which is tried again by itself where it cannot be bound;
//! 9. every backing an earlier process left reopened, then serving.
//!
//! On a stop it ends its fetches (at most 2 s for all of them), closes the device stock (its
//! devices stay in the kernel) and leaves every device started for the next process, closing
//! the block devices it holds (at most 2 s).

use std::fs::{File, OpenOptions};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::ObjectDigest;
use agentrun_node_channel::records::discovery::{POLICY_RECORD, Policy};
use agentrun_remote_reads::{Engine, Holder, PeerEndpoint};
use serde::Deserialize;
use snafu::ResultExt;
use tokio::net::{TcpListener, UnixListener};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use crate::backing::{BackingKind, Recovered};
use crate::bound::{
    BACKGROUND_BLOCKING, BoundSettings, DEVICE_READS_BLOCKING, MemoryBound, ThreadBound,
};
use crate::channel::server::{ChannelServer, ChannelSettings};
use crate::clock::{unix_millis, unix_secs};
use crate::error::{IoSnafu, Result, StartSnafu};
use crate::fill::StoreDirs;
use crate::metrics::METRICS;
use crate::peer::{MemberView, PeerServer, ProviderAdmission};
use crate::records::{self, FileStamp, Loaded};
use crate::service::{RemoteService, ServiceParts};

/// The lock file under the run directory.
pub const LOCK_FILE: &str = "remote.lock";
/// The channel's socket under the run directory.
pub const SOCKET_FILE: &str = "remote.sock";
/// The lowest descriptors, which the process keeps for the block devices it serves.
pub const BLOCK_DEVICE_SLOTS: u32 = 16_384;
/// Descriptors for each sandbox the node admits.
pub const DESCRIPTORS_PER_SANDBOX: u64 = 128;
/// Descriptors besides.
pub const DESCRIPTORS_BESIDES: u64 = 4_096;
/// How often the shared state is probed.
pub const PROBE_INTERVAL: Duration = Duration::from_secs(1);
/// How often discovery records are reloaded with no wake of their directory.
pub const DISCOVERY_RELOAD: Duration = Duration::from_secs(2);
/// How long a stop gives fetches: one wait for all of the process's tasks.
pub const STOP_FETCHES: Duration = Duration::from_secs(2);
/// How long a stop gives the backings to close the block devices they hold.
pub const STOP_LEAVE: Duration = Duration::from_secs(2);

/// The unit's paths.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteUnit {
    pub run_dir: PathBuf,
    pub system_dir: PathBuf,
}

impl RemoteUnit {
    /// The channel's socket.
    pub fn socket(&self) -> PathBuf {
        self.run_dir.join(SOCKET_FILE)
    }

    /// The lock.
    pub fn lock_path(&self) -> PathBuf {
        self.run_dir.join(LOCK_FILE)
    }

    /// The range identity's default path.
    pub fn range_identity(&self) -> PathBuf {
        self.system_dir.join("range-identity.key")
    }
}

/// `<run_dir>/remote.lock`, held by a POSIX record lock for the process's life. The kernel drops
/// a record lock as it closes a dead process's descriptor table, before any file's release.
#[derive(Debug)]
pub struct ProcessLock {
    _file: File,
    path: PathBuf,
}

impl ProcessLock {
    /// Takes the lock; another holder refuses the start.
    pub fn take(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).context(IoSnafu {
                what: "create the run directory",
                path: parent,
            })?;
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .context(IoSnafu {
                what: "open the lock",
                path,
            })?;
        match rustix::fs::fcntl_lock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => Ok(ProcessLock {
                _file: file,
                path: path.to_path_buf(),
            }),
            Err(error) => StartSnafu {
                reason: format!(
                    "{} is held by another remote process: {error}",
                    path.display()
                ),
            }
            .fail(),
        }
    }

    /// The lock's path.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// The descriptors the process needs: 16,384 for block devices, 128 per sandbox the node
/// admits, and 4,096 besides.
pub fn descriptor_need(max_sandboxes: u64) -> u64 {
    u64::from(BLOCK_DEVICE_SLOTS) + DESCRIPTORS_PER_SANDBOX * max_sandboxes + DESCRIPTORS_BESIDES
}

/// Raises the descriptor limit to `need`; refused where the kernel refuses.
pub fn raise_descriptor_limit(need: u64) -> Result<()> {
    use rustix::process::{Resource, Rlimit, getrlimit, setrlimit};
    let current = getrlimit(Resource::Nofile);
    if current.current.is_none_or(|n| n >= need) {
        return Ok(());
    }
    let maximum = match current.maximum {
        Some(maximum) if maximum < need => Some(need),
        other => other,
    };
    setrlimit(
        Resource::Nofile,
        Rlimit {
            current: Some(need),
            maximum,
        },
    )
    .map_err(|error| {
        StartSnafu {
            reason: format!("the kernel refuses {need} descriptors: {error}"),
        }
        .build()
    })
}

/// Sizes the descriptor table for `need` descriptors while the process still has one thread:
/// a table that grows later stands every thread still for a grace period of the kernel's
/// read-copy-update, and a ring thread that waits for it holds every queue it serves. The
/// table never shrinks, so the descriptor opened at the top is closed at once.
pub fn size_descriptor_table(need: u64) -> Result<()> {
    let top = i32::try_from(need.saturating_sub(1)).unwrap_or(i32::MAX);
    if top <= 0 {
        return Ok(());
    }
    // Any descriptor serves as the one to duplicate; the duplicate's number is what sizes the
    // table.
    let opened = std::fs::File::open("/dev/null").map_err(|error| {
        StartSnafu {
            reason: format!("the descriptor table is not sized: {error}"),
        }
        .build()
    })?;
    let high = rustix::io::fcntl_dupfd_cloexec(&opened, top).map_err(|error| {
        StartSnafu {
            reason: format!("the descriptor table is not sized to {need}: {error}"),
        }
        .build()
    })?;
    drop(high);
    Ok(())
}

/// Keeps the lowest [`BLOCK_DEVICE_SLOTS`] descriptors for the block devices that the process
/// serves: before it opens a ring or a ublk device. A kill of a process without them can leave it
/// hanging in its own end, with its guests' devices.
pub fn reserve_block_descriptors() -> Result<()> {
    agentrun_ublk::reserve_block_slots(BLOCK_DEVICE_SLOTS).map_err(|error| {
        StartSnafu {
            reason: format!("block devices have no descriptors of their own: {error}"),
        }
        .build()
    })
}

/// Makes the process one that no other may attach to and that leaves no core: a limit of no core
/// does not bind a handler that the kernel pipes one to, and while the kernel writes the memory
/// of a dead server out, its devices stay with it and its guests wait. Nothing off Linux.
pub fn forbid_dumps() -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        use rustix::process::{DumpableBehavior, set_dumpable_behavior};
        set_dumpable_behavior(DumpableBehavior::NotDumpable).map_err(|error| {
            StartSnafu {
                reason: format!("PR_SET_DUMPABLE is refused: {error}"),
            }
            .build()
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        Ok(())
    }
}

/// Gives up the right to trace other processes, for good and for every thread that starts later: the
/// process has one thread, and it has taken what it needs of the VMMs. Nothing off Linux.
pub fn give_up_tracing() -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        use rustix::thread::{CapabilitySet, capabilities, set_capabilities};
        let refused = |error: rustix::io::Errno| {
            StartSnafu {
                reason: format!("the right to trace is not given up: {error}"),
            }
            .build()
        };
        let mut sets = capabilities(None).map_err(refused)?;
        for set in [
            &mut sets.effective,
            &mut sets.permitted,
            &mut sets.inheritable,
        ] {
            set.remove(CapabilitySet::SYS_PTRACE);
        }
        set_capabilities(None, sets).map_err(refused)
    }
    #[cfg(not(target_os = "linux"))]
    {
        Ok(())
    }
}

/// Marks the process an I/O flusher, so its writes are not throttled behind the page cache it
/// would clean. Nothing off Linux.
pub fn mark_io_flusher() -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        rustix::process::configure_io_flusher_behavior(true).map_err(|error| {
            StartSnafu {
                reason: format!("PR_SET_IO_FLUSHER is refused: {error}"),
            }
            .build()
        })
    }
    #[cfg(not(target_os = "linux"))]
    {
        Ok(())
    }
}

/// The process's three runtimes: serving, background (10 nice values lower on Linux), and the
/// device reads', whose workers run the memory devices' reads that must fetch and which no
/// fill, fetch or publication shares.
#[derive(Debug)]
pub struct Runtimes {
    pub serving: tokio::runtime::Runtime,
    pub background: tokio::runtime::Runtime,
    pub device_reads: tokio::runtime::Runtime,
}

impl Runtimes {
    /// Builds every runtime of `settings`.
    pub fn build(settings: &BoundSettings) -> Result<Self> {
        let blocking = usize::try_from(settings.blocking_threads()?).unwrap_or(usize::MAX);
        let serving = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(usize::try_from(settings.serving_threads.max(1)).unwrap_or(1))
            .max_blocking_threads(blocking.max(1))
            .thread_name("remote-serving")
            .enable_all()
            .build()
            .map_err(|error| {
                StartSnafu {
                    reason: format!("the serving runtime cannot start: {error}"),
                }
                .build()
            })?;
        let background = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(usize::try_from(settings.background_threads.max(1)).unwrap_or(1))
            .max_blocking_threads(usize::try_from(BACKGROUND_BLOCKING).unwrap_or(1))
            .thread_name("remote-background")
            .on_thread_start(lower_priority)
            .enable_all()
            .build()
            .map_err(|error| {
                StartSnafu {
                    reason: format!("the background runtime cannot start: {error}"),
                }
                .build()
            })?;
        let device_reads = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(usize::try_from(settings.device_read_threads.max(1)).unwrap_or(1))
            .max_blocking_threads(usize::try_from(DEVICE_READS_BLOCKING).unwrap_or(1))
            .thread_name("remote-reads")
            .enable_all()
            .build()
            .map_err(|error| {
                StartSnafu {
                    reason: format!("the device reads' runtime cannot start: {error}"),
                }
                .build()
            })?;
        Ok(Runtimes {
            serving,
            background,
            device_reads,
        })
    }
}

fn lower_priority() {
    #[cfg(target_os = "linux")]
    {
        // A thread's nice value is its own on Linux.
        let _ = rustix::process::setpriority_process(None, 10);
    }
}

/// Binds the channel's socket at `path`, mode 0600, removing a stale one.
pub fn bind_socket(path: &Path) -> Result<UnixListener> {
    match std::fs::remove_file(path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(error).context(IoSnafu {
                what: "remove the stale socket",
                path,
            });
        }
    }
    let listener = UnixListener::bind(path).context(IoSnafu {
        what: "bind the channel's socket",
        path,
    })?;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).context(IoSnafu {
        what: "restrict the channel's socket",
        path,
    })?;
    Ok(listener)
}

#[derive(Deserialize)]
struct VersionOnly {}

/// Refuses the start where a live backing record of another channel major exists: two majors
/// would serve one address space twice.
pub fn refuse_other_major(system_dir: &Path) -> Result<()> {
    for kind in [BackingKind::Memory, BackingKind::Rootfs] {
        let Ok(dirs) = std::fs::read_dir(system_dir.join(kind.dir_name())) else {
            continue;
        };
        for dir in dirs.flatten() {
            let (spec, owner) = match kind {
                BackingKind::Memory => (
                    records::backing::MEMORY_SPEC,
                    records::backing::MEMORY_OWNER,
                ),
                BackingKind::Rootfs => (records::backing::ROOT_SPEC, records::backing::ROOT_OWNER),
            };
            // Without an owner nobody was answered that it is open, and one that ended holds no
            // guest: both only wait for their close.
            let owner = dir.path().join(owner);
            if !owner.exists() || records::has_ended(&owner) {
                continue;
            }
            if let Loaded::OtherMajor(version) =
                records::load::<VersionOnly>(&dir.path().join(spec))
            {
                return StartSnafu {
                    reason: format!(
                        "{} is a live backing of channel major {}",
                        dir.path().display(),
                        version.major
                    ),
                }
                .fail();
            }
        }
    }
    Ok(())
}

/// The discovery records the control process writes for this process, reloaded on a wake of
/// their directory and every 2 s, and the directory where this process states its own.
#[derive(Debug, Clone)]
pub struct DiscoveryRecords {
    /// The run directory.
    pub run_dir: PathBuf,
    /// `remote.range-members.json`.
    pub members: PathBuf,
    /// `remote.range-policy.json`.
    pub policy: PathBuf,
    /// `remote.range-hints.json`.
    pub hints: PathBuf,
}

impl DiscoveryRecords {
    /// The records under `run_dir`.
    pub fn under(run_dir: &Path) -> Self {
        DiscoveryRecords {
            run_dir: run_dir.to_owned(),
            members: run_dir.join("remote.range-members.json"),
            policy: run_dir.join(POLICY_RECORD),
            hints: run_dir.join("remote.range-hints.json"),
        }
    }
}

#[derive(Deserialize)]
struct HintsRecord {
    #[serde(default)]
    manifests: std::collections::BTreeMap<String, Vec<HintEntry>>,
    #[serde(default)]
    roots: std::collections::BTreeMap<String, Vec<HintEntry>>,
    #[serde(default)]
    documents: std::collections::BTreeMap<String, Vec<HintEntry>>,
}

#[derive(Deserialize)]
struct HintEntry {
    endpoint: String,
    node_instance: String,
    #[serde(default)]
    direct_addresses: Vec<std::net::SocketAddr>,
    #[serde(default)]
    read_permits: u32,
    expires_at: u64,
}

fn parse_digest(text: &str) -> Option<ObjectDigest> {
    ObjectDigest::parse(text)
        .ok()
        .or_else(|| ObjectDigest::parse(&format!("sha256:{text}")).ok())
}

/// Applies the hints record's bytes to `engine`'s discovery; answers the digests hinted.
pub fn apply_hints(engine: &Engine, bytes: &[u8]) -> usize {
    let Ok(record) = serde_json::from_slice::<HintsRecord>(bytes) else {
        return 0;
    };
    let now = tokio::time::Instant::now();
    let now_secs = unix_secs();
    let mut applied = 0;
    let mut discovery = engine.discovery().lock();
    for (digest, entries) in record
        .manifests
        .iter()
        .chain(&record.roots)
        .chain(&record.documents)
    {
        let Some(digest) = parse_digest(digest) else {
            continue;
        };
        let holders: Vec<Holder> = entries
            .iter()
            .filter(|h| h.expires_at > now_secs)
            .filter_map(|h| {
                let endpoint =
                    PeerEndpoint::parse(&h.endpoint, &h.node_instance, h.direct_addresses.clone())
                        .ok()?;
                let ahead = Duration::from_secs((h.expires_at - now_secs).min(125));
                Some(Holder {
                    endpoint,
                    weight: h.read_permits.max(1),
                    expires: now + ahead,
                })
            })
            .collect();
        discovery.apply_hints(digest, holders, now);
        applied += 1;
    }
    applied
}

/// The wait before the peer endpoint is bound again; it doubles up to [`BIND_AGAIN_MOST`].
const BIND_AGAIN: Duration = Duration::from_secs(1);
/// The longest of those waits.
const BIND_AGAIN_MOST: Duration = Duration::from_secs(60);

/// The provider of the node's bytes, and where its peers reach it.
#[derive(Debug)]
pub struct PeerProvider {
    pub server: Arc<PeerServer>,
    /// The address it binds.
    pub bind: std::net::SocketAddr,
    /// The record from which the control process states the endpoint to its cell.
    pub record: PathBuf,
}

impl PeerProvider {
    /// Binds the endpoint and writes its record; where it cannot be bound, no record stays that
    /// names it.
    pub async fn listen(&self) -> Result<TcpListener> {
        let listener = match TcpListener::bind(self.bind).await {
            Ok(listener) => listener,
            Err(error) => {
                METRICS.peer_endpoint_up.set(0);
                let _ = std::fs::remove_file(&self.record);
                return Err(error).context(IoSnafu {
                    what: "bind the peer endpoint at",
                    path: PathBuf::from(self.bind.to_string()),
                });
            }
        };
        METRICS.peer_endpoint_up.set(1);
        if let Ok(bound) = listener.local_addr() {
            let record = records::peer::PeerEndpointRecord {
                endpoint: self.server.endpoint().to_owned(),
                bound,
            };
            if let Err(error) = records::store(&self.record, &record) {
                tracing::warn!(%error, "the peer endpoint's record was not written");
            }
        }
        Ok(listener)
    }

    /// Serves until `stop`, from `listener` or, where the endpoint was not bound, from the try
    /// that binds it. No guest waits for it: the node reads its peers without an endpoint.
    pub(crate) async fn serve(self, listener: Result<TcpListener>, stop: CancellationToken) {
        let mut wait = BIND_AGAIN;
        let mut listener = listener;
        let listener = loop {
            let error = match listener {
                Ok(listener) => break listener,
                Err(error) => crate::error::chain_text(&error),
            };
            tracing::error!(
                error,
                again_secs = wait.as_secs(),
                "the peer endpoint is not bound: no peer reads from this node"
            );
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                () = stop.cancelled() => return,
            }
            wait = (wait * 2).min(BIND_AGAIN_MOST);
            listener = self.listen().await;
        };
        self.server.serve(listener, stop).await;
    }
}

/// What a remote process runs, beyond its service's parts.
#[derive(Debug)]
pub struct ProcessParts {
    pub service: ServiceParts,
    pub channel: ChannelSettings,
    /// The provider, where the node serves its peers.
    pub provider: Option<PeerProvider>,
    /// The provider's members and admission, reloaded from the discovery records.
    pub members: Option<Arc<MemberView>>,
    pub admission: Option<ProviderAdmission>,
    pub discovery: Option<DiscoveryRecords>,
    /// Where the node keeps what its provider serves, which the inventory states.
    pub held: crate::held_dirs::HeldDirs,
    /// The stores whose filesystems are measured, and how often.
    pub measured: Vec<Arc<StoreDirs>>,
    pub measure_every: Duration,
    /// The process's decoded block cache, aged and reported while it serves.
    pub decoded: Option<Arc<crate::decoded::DecodedCache>>,
    /// The startup floor following the origin, where it follows one.
    pub floor: Option<crate::floor::FloorFollow>,
}

/// A running remote process.
#[derive(Debug)]
pub struct RemoteProcess {
    service: Arc<RemoteService>,
    server: Arc<ChannelServer>,
    stop: CancellationToken,
    tasks: Vec<JoinHandle<()>>,
    recovered: Recovered,
}

impl RemoteProcess {
    /// Starts serving on `listener`: the channel answers at once, first as recovering;
    /// `bound` is called with the service once the socket serves (the binary sends `READY=1`, and
    /// feeds its watchdog from then on); then every
    /// backing an earlier process left is reopened and the process serves.
    pub async fn start(
        parts: ProcessParts,
        listener: UnixListener,
        bound: impl FnOnce(&Arc<RemoteService>),
    ) -> Result<Self> {
        let system_dir = parts.service.backings.paths().kind_dir(BackingKind::Memory);
        if let Some(system) = system_dir.parent() {
            refuse_other_major(system)?;
        }
        let engine = parts.service.engine.clone();
        let service = RemoteService::new(parts.service);
        let server = ChannelServer::new(Arc::clone(&service), parts.channel);
        let stop = CancellationToken::new();
        let mut tasks = Vec::new();
        tasks.push(tokio::spawn(
            Arc::clone(&server).serve(listener, stop.clone()),
        ));
        bound(&service);
        if let Some(provider) = parts.provider {
            let listener = provider.listen().await;
            tasks.push(tokio::spawn(provider.serve(listener, stop.clone())));
        }
        let recovered = service.backings().recover().await;
        tracing::info!(
            reopened = recovered.reopened.len(),
            ended = recovered.ended.len(),
            removed = recovered.removed.len(),
            left = recovered.left.len(),
            "the backings of an earlier process are taken back"
        );
        service.set_serving();
        tasks.push(tokio::spawn(probe(Arc::clone(&service), stop.clone())));
        if let Some(decoded) = parts.decoded {
            tasks.push(tokio::spawn(age_decoded(decoded, stop.clone())));
        }
        if let Some(floor) = parts.floor {
            tasks.push(floor.spawn(stop.clone()));
        }
        if !parts.measured.is_empty() {
            tasks.push(tokio::spawn(measure(
                parts.measured,
                parts.measure_every,
                stop.clone(),
            )));
        }
        if let Some(records) = parts.discovery {
            let generation = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |since| {
                    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
                });
            tasks.push(tokio::spawn(crate::inventory::state(
                crate::inventory::InventoryParts {
                    service: Arc::clone(&service),
                    engine: engine.clone(),
                    admission: parts.admission.clone(),
                    held: parts.held,
                    run_dir: records.run_dir.clone(),
                    generation,
                },
                stop.clone(),
            )));
            tasks.push(tokio::spawn(reload(
                records,
                parts.members,
                parts.admission,
                engine,
                stop.clone(),
            )));
        }
        Ok(RemoteProcess {
            service,
            server,
            stop,
            tasks,
            recovered,
        })
    }

    /// The service.
    pub fn service(&self) -> &Arc<RemoteService> {
        &self.service
    }

    /// The channel's server.
    pub fn server(&self) -> &Arc<ChannelServer> {
        &self.server
    }

    /// What the start's reopening came to.
    pub fn recovered(&self) -> &Recovered {
        &self.recovered
    }

    /// Stops: no connection is accepted, fetches get 2 s between them, the device stock's
    /// refills end (its devices stay in the kernel), and every backing leaves its devices
    /// started for the next process, closing the block devices it holds within 2 s. Each step
    /// is bounded, so a stop ends within the unit's stop timeout whatever its tasks do.
    pub async fn stop(self) {
        self.service.set_stopping();
        // First: a member that leaves from here on takes no device with it.
        self.service.backings().driver().stopping();
        self.stop.cancel();
        end_within(self.tasks, STOP_FETCHES).await;
        self.service.close_stock().await;
        let left = tokio::time::timeout(STOP_LEAVE, self.service.backings().leave_all()).await;
        if left.is_err() {
            // What was not closed in time is closed by the process's end.
            tracing::warn!("the backings did not leave their block devices in 2 s");
        }
    }
}

/// Waits for every task of `tasks` until one deadline `wait` from now, then ends those still
/// running: the tasks end side by side, so a stop waits `wait` at most, not `wait` for each.
async fn end_within(tasks: Vec<JoinHandle<()>>, wait: Duration) {
    let deadline = tokio::time::Instant::now() + wait;
    for mut task in tasks {
        if tokio::time::timeout_at(deadline, &mut task).await.is_err() {
            task.abort();
        }
    }
}

async fn probe(service: Arc<RemoteService>, stop: CancellationToken) {
    let mut every = tokio::time::interval(PROBE_INTERVAL);
    every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let failures = service.backings().driver().failures().unwrap_or_default();
    loop {
        tokio::select! {
            _ = every.tick() => {}
            // A guest whose device failed waits for no tick.
            () = failures.notified() => {}
            () = stop.cancelled() => return,
        }
        // The probe takes the shared state's locks as a request would, and ends every shared
        // device that failed: its members are told before it stops.
        let _ = service.backings().serving();
        service.backings().driver().check_devices();
        let _ = service.held_manifests().len();
        service.probe_answered(unix_millis());
    }
}

/// How often the decoded block cache's gauges are set.
const DECODED_REPORT_EVERY: Duration = Duration::from_secs(5);

/// Sets the decoded block cache's gauges every 5 s, and ages it every
/// [`crate::decoded::AGE_INTERVAL`], releasing the blocks no read touched for two ages.
async fn age_decoded(cache: Arc<crate::decoded::DecodedCache>, stop: CancellationToken) {
    let mut tick = tokio::time::interval(DECODED_REPORT_EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut aged = tokio::time::Instant::now();
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            () = stop.cancelled() => return,
        }
        let due = aged.elapsed() >= crate::decoded::AGE_INTERVAL;
        let released = if due {
            aged = tokio::time::Instant::now();
            let cache = Arc::clone(&cache);
            tokio::task::spawn_blocking(move || cache.age(crate::decoded::IDLE_AGES))
                .await
                .unwrap_or_default()
        } else {
            crate::decoded::Released::default()
        };
        cache.publish(&crate::metrics::METRICS, released);
        if due {
            let report = cache.report();
            tracing::debug!(
                blocks = report.blocks,
                held_bytes = report.held_bytes,
                hits = report.hits,
                misses = report.misses,
                released_blocks = released.blocks,
                "the decoded block cache aged"
            );
        }
    }
}

async fn measure(stores: Vec<Arc<StoreDirs>>, every: Duration, stop: CancellationToken) {
    let mut tick = tokio::time::interval(every.max(Duration::from_millis(100)));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            () = stop.cancelled() => return,
        }
        let stores = stores.clone();
        let _ = tokio::task::spawn_blocking(move || {
            for store in &stores {
                store.measure();
            }
        })
        .await;
    }
}

async fn reload(
    records: DiscoveryRecords,
    members: Option<Arc<MemberView>>,
    admission: Option<ProviderAdmission>,
    engine: Option<Arc<Engine>>,
    stop: CancellationToken,
) {
    let mut stamps = [FileStamp::default(); 3];
    let mut tick = tokio::time::interval(DISCOVERY_RELOAD);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let names: Vec<String> = [&records.members, &records.policy, &records.hints]
        .iter()
        .filter_map(|path| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let mut wake = crate::wake::DirWake::new(&records.run_dir, &names);
    loop {
        tokio::select! {
            _ = tick.tick() => {}
            () = wake.woken() => {}
            () = stop.cancelled() => return,
        }
        let paths = [
            records.members.clone(),
            records.policy.clone(),
            records.hints.clone(),
        ];
        let read = tokio::task::spawn_blocking(move || {
            paths
                .iter()
                .map(|path| (FileStamp::of(path), std::fs::read(path).ok()))
                .collect::<Vec<_>>()
        })
        .await;
        let Ok(read) = read else { continue };
        for (index, (stamp, bytes)) in read.into_iter().enumerate() {
            if stamps[index] == stamp {
                continue;
            }
            stamps[index] = stamp;
            let Some(bytes) = bytes else { continue };
            match index {
                0 => {
                    if let Some(members) = &members {
                        members.load_record(&bytes);
                    }
                }
                1 => {
                    if let (Some(admission), Ok(policy)) =
                        (&admission, serde_json::from_slice::<Policy>(&bytes))
                    {
                        admission.set_leaving(policy.leaving);
                        admission.set_draining(policy.draining);
                    }
                }
                _ => {
                    if let Some(engine) = &engine {
                        let hinted = apply_hints(engine, &bytes);
                        if hinted > 0 {
                            tracing::info!(hinted, "the range hints are applied");
                        }
                    }
                }
            }
        }
    }
}

/// The thread bound of `settings`, checked against the host's limits.
pub fn check_threads(settings: &BoundSettings) -> Result<ThreadBound> {
    let bound = ThreadBound::of(settings)?;
    bound.check(&crate::bound::host_thread_limits())?;
    Ok(bound)
}

/// Logs and serves the most memory `settings` let the process use. A host with less is only
/// warned of: no load has every term of the bound full at once.
pub fn state_memory(settings: &BoundSettings) -> Result<()> {
    let bound = MemoryBound::of(settings)?;
    let total = bound.total();
    (METRICS.memory_bound_bytes).set(i64::try_from(total).unwrap_or(i64::MAX));
    (METRICS.disk_chain_index_bound_bytes)
        .set(i64::try_from(settings.chain_index_bytes()).unwrap_or(i64::MAX));
    let terms = bound
        .terms
        .iter()
        .map(|(name, bytes)| format!("{name} {} MiB", bytes >> 20))
        .collect::<Vec<_>>()
        .join(", ");
    match crate::bound::host_memory().filter(|host| *host < total) {
        Some(host) => tracing::warn!(
            bound_mib = total >> 20,
            host_mib = host >> 20,
            terms,
            "the settings let this process use more memory than the host has"
        ),
        None => tracing::info!(bound_mib = total >> 20, terms, "the most memory it may use"),
    }
    Ok(())
}

#[cfg(test)]
#[path = "process.test.rs"]
mod tests;
