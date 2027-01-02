//! The remote process (`agentrund remote --config FILE`): its start order ([`START_ORDER`]) over
//! `agentrun-remote`, `READY=1` once the channel socket is bound, the socket kept in the unit's
//! descriptor store so a dial waits in the backlog across a restart, a watchdog fed while the
//! process makes progress, and a stop that ends fetches and leaves every device started
//! for the next process: the rings serve them until the process ends, which tears nothing down.
//!
//! The process is composed by [`agentrun_remote::compose`]: the durable origin client and the
//! publication steps over it, the peer endpoint, and the backings' driver over the ublk device
//! plane, which runs on a Linux host that qualifies ublk; elsewhere (and embedded) no plane runs
//! and a backing open is refused as unsupported. A managed node's publications ask its cell which
//! copies are present ([`RemoteCell`]).

use std::os::fd::AsFd;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use agentrun_error::BoxError;
use agentrun_node_config::NodeConfiguration;
use agentrun_remote::channel::PeerCheck;
use agentrun_remote::compose::{Composed, Composition, compose, origin_config};
use agentrun_remote::copies::CellCalls;
use agentrun_remote::driver::LeftGuests;
use agentrun_remote::process::{
    ProcessLock, RemoteProcess, Runtimes, bind_socket, check_threads, descriptor_need,
    forbid_dumps, give_up_tracing, mark_io_flusher, raise_descriptor_limit,
    reserve_block_descriptors, size_descriptor_table, state_memory,
};
use agentrun_remote::service::{Phase, RemoteService};
use agentrun_remote::settings::ProcessSettings;
use agentrun_tls::{HopIdentity, IdentityFiles};
use bytes::Bytes;
use parking_lot::Mutex;
use tokio_util::sync::CancellationToken;

use crate::cell::CellClient;
use crate::error::{DaemonError, Result, boxed};
use crate::start::{LANDLOCK, Progress, RunMode, Step, step};
use crate::systemd::Manager;

/// The remote process's start order.
pub const START_ORDER: &[Step] = &[
    step("take the descriptors systemd kept"),
    step("check the thread bound against the host's limits"),
    step("claim the stores for this boot of the host"),
    step("take the guests an earlier process paged; give up tracing"),
    step(LANDLOCK),
    step("lock the remote lock"),
    step("raise the descriptor limit and mark an I/O flusher"),
    step("reserve the lowest descriptors for block devices"),
    step("build the serving and background runtimes"),
    step("refuse a live backing of another channel major"),
    step("mint the device mark"),
    step("bind the channel socket or take the kept one; send READY=1"),
    step("bind the peer endpoint, or try again beside the rest"),
    step("reopen every backing an earlier process left"),
    step("serve"),
    step("stop: end fetches, leave every device for the next process"),
];

/// The channel socket's name in the unit's descriptor store.
pub const CHANNEL_SOCKET: &str = "remote";

/// How long a serving stall the watchdog tolerates before it starves.
pub const SERVING_STALL: Duration = Duration::from_secs(8);

/// How long the watchdog tolerates that no further backing of an earlier process is reopened: one
/// may wait for its chain at an origin that answers late, and a restart would only begin again.
pub const REOPENING_STALL: Duration = Duration::from_secs(300);

/// Whether the process makes progress, for which its watchdog is fed. The service manager counts
/// from `READY=1`, which stands before the backings are reopened, so the judge does too.
#[derive(Debug)]
struct Progressing {
    /// The backings reopened when their count last moved, and when that was.
    moved: Mutex<(u64, tokio::time::Instant)>,
}

impl Progressing {
    fn new() -> Self {
        Progressing {
            moved: Mutex::new((0, tokio::time::Instant::now())),
        }
    }

    /// Of a process that serves, whether its shared state answers its probe; of one that reopens
    /// its backings, whether their count moves.
    fn judge(&self, phase: Phase, unanswered_ms: u64, reopened: u64) -> bool {
        match phase {
            Phase::Serving | Phase::Stopping => {
                u128::from(unanswered_ms) < SERVING_STALL.as_millis()
            }
            Phase::Recovering => {
                let mut moved = self.moved.lock();
                if moved.0 != reopened {
                    *moved = (reopened, tokio::time::Instant::now());
                }
                moved.1.elapsed() < REOPENING_STALL
            }
        }
    }

    /// As [`Progressing::judge`] for `service`; no further device command goes out of one that
    /// is lost.
    fn is_made_by(&self, service: &RemoteService) -> bool {
        !service.is_lost()
            && self.judge(
                service.phase(),
                service.status().unanswered_ms,
                service.backings().reopened(),
            )
    }
}

/// What the remote process reads of the node file.
pub fn settings(configuration: &NodeConfiguration) -> ProcessSettings {
    ProcessSettings::from_section(
        &configuration.remote(),
        u64::from(configuration.machine.max_vcpus),
    )
}

/// The hydration store's directories: the configured ones, or `hydrated/` in each data
/// directory.
pub fn hydration_dirs(
    configuration: &NodeConfiguration,
    settings: &ProcessSettings,
) -> Vec<PathBuf> {
    if settings.hydration_dirs.is_empty() {
        configuration
            .node
            .data_dirs()
            .into_iter()
            .map(|dir| dir.join("hydrated"))
            .collect()
    } else {
        settings.hydration_dirs.clone()
    }
}

/// The sparse chunk cache's directory: `remote_block.sparse_cache_dir`, else
/// `remote_memory.sparse_cache_dir`, which shares it, else `<system_dir>/sparse-chunks`.
pub fn sparse_cache_dir(configuration: &NodeConfiguration) -> PathBuf {
    configuration
        .remote_block
        .sparse_cache_dir
        .clone()
        .or_else(|| configuration.remote_memory.sparse_cache_dir.clone())
        .unwrap_or_else(|| configuration.node.system_dir.join("sparse-chunks"))
}

/// The process's start time in clock ticks since boot, field 22 of a `/proc/<pid>/stat` text.
pub fn start_time_of(stat: &str) -> Option<u64> {
    // The command name may hold spaces and parentheses: fields count from its last `)`.
    let after = &stat[stat.rfind(')')? + 1..];
    after.split_whitespace().nth(19)?.parse().ok()
}

/// This process's start time in clock ticks since boot; 0 where `/proc` is not.
pub fn own_start_time() -> u64 {
    std::fs::read_to_string("/proc/self/stat")
        .ok()
        .as_deref()
        .and_then(start_time_of)
        .unwrap_or(0)
}

/// The ublk device plane of a Linux host that qualifies ublk: the host's capabilities decided
/// for the remote process, the driver's features read, the mark minted in
/// `pool.ublk.mark_directory`, its starts supplied by the device stock (`pool.ublk`).
/// Without `probes` (embedded, with no host qualification) no plane runs, and neither does one on a
/// host without the driver whose guests may be paged.
#[cfg(target_os = "linux")]
fn device_plane(
    configuration: &NodeConfiguration,
    settings: &ProcessSettings,
    probes: Option<agentrun_capability::ProbeContext>,
) -> Result<
    Option<
        agentrun_remote::driver::stocked::StockedPlane<agentrun_remote::driver::ublk::UblkPlane>,
    >,
> {
    use agentrun_capability::{CAPABILITY_ENABLED, HostCapabilities, HostProber, Process};
    use agentrun_remote::driver::ahead::{AheadPlane, AheadSettings, StartedAhead};
    use agentrun_remote::driver::stock::{PlaneStock, StockSettings};
    use agentrun_remote::driver::stocked::StockedPlane;
    use agentrun_remote::driver::ublk::{HostDevices, UblkPlane};
    let Some(probes) = probes else {
        return Ok(None);
    };
    let wanted = crate::backend::decided_capabilities(Process::Remote, None, configuration);
    let prober = HostProber::new(probes);
    let host = HostCapabilities::decide(Process::Remote, &wanted, &prober, &CAPABILITY_ENABLED)
        .map_err(boxed("qualify the host"))?;
    let workers = configuration.remote.device_control_workers;
    let devices = UblkPlane::on_host(
        u32::try_from(settings.bounds.device_ring_threads).unwrap_or(u32::MAX),
        u32::try_from(settings.bounds.device_io_threads).unwrap_or(u32::MAX),
        (workers > 0).then_some(workers),
        &host,
        &configuration.pool.ublk.mark_directory,
        &settings.unit.system_dir,
    )
    .map_err(boxed("start the ublk device plane"))?;
    let plane = match devices {
        HostDevices::Served(plane) => std::sync::Arc::new(plane),
        HostDevices::None { why } => {
            goes_without_devices(configuration.remote_memory.userfaultfd, &why)?;
            return Ok(None);
        }
    };
    let pool = &configuration.pool.ublk;
    let stock_settings =
        StockSettings::new(pool, configuration.remote_memory.device_queues, settings);
    let ahead_settings = AheadSettings::new(pool, &stock_settings, &plane.caps());
    let stock = PlaneStock::open(
        plane.stock_parts(&settings.unit.run_dir),
        stock_settings.without_started(&ahead_settings),
    );
    let ahead = StartedAhead::open(
        std::sync::Arc::clone(&plane) as std::sync::Arc<dyn AheadPlane>,
        std::sync::Arc::clone(&stock),
        ahead_settings,
    );
    Ok(Some(StockedPlane::new(plane, stock, ahead)))
}

/// Whether the remote process of a host that serves no block device, for the reason `why`, starts
/// all the same: only where the node lets a pager serve its guests' memory instead. Everywhere else
/// the missing driver is a fault of the host's set-up, and the start is refused.
#[cfg(any(target_os = "linux", test))]
fn goes_without_devices(pager: agentrun_node_config::Choice, why: &str) -> Result<()> {
    if pager == agentrun_node_config::Choice::Off {
        return Err(DaemonError::refused(format!(
            "this host serves no block device of the remote process ({why}): it needs the ublk \
             driver, or remote_memory.userfaultfd for a pager of its guests' memory"
        )));
    }
    tracing::warn!(
        why,
        "this host serves no block device: guests' memory comes from a pager, and disks are laid out whole"
    );
    Ok(())
}

/// The remote process's calls to its cell: a client of the API servers at
/// `node.control_plane_url` with the node's identity token (`node.node_token_file`) and its
/// `[tls]` identity, each call bounded by `node.control_request_timeout_secs`. The token and the
/// identity are read at the start, by each call while they cannot be (no guest's device waits for
/// the cell, so they keep the process from no start), and the token again when the cell answers
/// `401`, so a rotation needs no restart.
pub struct RemoteCell {
    url: String,
    token_file: PathBuf,
    identity: Option<IdentityFiles>,
    timeout: Duration,
    current: Mutex<Option<Connected>>,
}

/// The client in use, and what it was made of.
#[derive(Clone)]
struct Connected {
    token: String,
    identity: Option<HopIdentity>,
    client: CellClient,
}

impl std::fmt::Debug for RemoteCell {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteCell")
            .field("url", &self.url)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

fn read_token(path: &std::path::Path) -> Result<String> {
    agentrun_tls::read_secret_file(path)
        .map(|bytes| String::from_utf8_lossy(&bytes).trim().to_owned())
        .map_err(boxed("read node.node_token_file"))
}

impl RemoteCell {
    /// The calls of a managed node; none on a standalone node, whose publications ask no cell.
    pub fn of(configuration: &NodeConfiguration) -> Result<Option<RemoteCell>> {
        let node = &configuration.node;
        if !node.managed {
            return Ok(None);
        }
        let (Some(url), Some(token_file)) = (&node.control_plane_url, &node.node_token_file) else {
            return Err(DaemonError::refused(
                "a managed node names node.control_plane_url and node.node_token_file",
            ));
        };
        let cell = RemoteCell {
            url: url.clone(),
            token_file: token_file.clone(),
            identity: configuration.tls.as_ref().map(|tls| IdentityFiles {
                certificate: tls.cert_file.clone(),
                key: tls.key_file.clone(),
                ca: tls.ca_file.clone(),
            }),
            timeout: Duration::from_secs(node.control_request_timeout_secs.max(1)),
            current: Mutex::new(None),
        };
        if let Err(error) = cell.client() {
            tracing::error!(error = ?error, "no client of the cell yet: each call to it tries again");
        }
        Ok(Some(cell))
    }

    /// The client in use, made now where there is none.
    fn client(&self) -> Result<CellClient> {
        let mut current = self.current.lock();
        if let Some(connected) = current.as_ref() {
            return Ok(connected.client.clone());
        }
        let identity = (self.identity.as_ref())
            .map(HopIdentity::load)
            .transpose()
            .map_err(boxed("load the node's TLS identity"))?;
        let token = read_token(&self.token_file)?;
        let client = CellClient::new(&self.url, token.clone(), identity.clone(), self.timeout)?;
        *current = Some(Connected {
            token,
            identity,
            client: client.clone(),
        });
        Ok(client)
    }

    /// The client of the token the file holds now, where it changed since the last read.
    fn reread(&self) -> Option<CellClient> {
        let token = match read_token(&self.token_file) {
            Ok(token) => token,
            Err(error) => {
                tracing::warn!(%error, "the node token is not read again");
                return None;
            }
        };
        let mut current = self.current.lock();
        let connected = current.as_mut()?;
        if connected.token == token {
            return None;
        }
        let identity = connected.identity.clone();
        match CellClient::new(&self.url, token.clone(), identity, self.timeout) {
            Ok(client) => {
                connected.token = token;
                connected.client = client.clone();
                Some(client)
            }
            Err(error) => {
                tracing::warn!(%error, "no client of the cell for the new node token");
                None
            }
        }
    }
}

/// A node-to-cell call's answer in flight: its status and its body.
type CellAnswer<'a> = std::pin::Pin<
    Box<dyn std::future::Future<Output = std::result::Result<(u16, Bytes), BoxError>> + Send + 'a>,
>;

impl CellCalls for RemoteCell {
    fn post<'a>(&'a self, path: &'a str, body: &'a serde_json::Value) -> CellAnswer<'a> {
        Box::pin(async move {
            let client = self.client().map_err(BoxError::new)?;
            let (status, answer) = client.post(path, body).await?;
            if status == http::StatusCode::UNAUTHORIZED
                && let Some(client) = self.reread()
            {
                let (status, answer) = client.post(path, body).await?;
                return Ok((status.as_u16(), answer));
            }
            Ok((status.as_u16(), answer))
        })
    }
}

/// What the composition takes of the node file beside the process's settings.
pub fn composition(
    configuration: &NodeConfiguration,
    settings: &ProcessSettings,
    pid: i32,
    start_time: u64,
    channel: PeerCheck,
) -> Result<Composition> {
    let node = &configuration.node;
    let node_id = if node.node_id.is_empty() {
        "node1"
    } else {
        &node.node_id
    };
    // The control process keeps the incarnation in the run directory for the host's boot.
    let instance = crate::control::host_boot(&node.run_dir, node.instance_uid.as_deref())?;
    Ok(Composition {
        pid,
        start_time,
        hydration_dirs: hydration_dirs(configuration, settings),
        template_dirs: configuration.template.object_dirs(),
        artifact_root: configuration.artifact_root(),
        sparse_cache_dir: sparse_cache_dir(configuration),
        origin: configuration
            .artifact_storage
            .origin
            .as_ref()
            .map(origin_config),
        node_instance: format!("{node_id}/{}", instance.instance),
        producer: node_id.to_owned(),
        channel,
        cell: RemoteCell::of(configuration)?.map(|cell| Arc::new(cell) as Arc<dyn CellCalls>),
        // The runtimes are handed over where the process builds them.
        device_reads: None,
        background: None,
        left_guests: Arc::default(),
    })
}

/// The remote process's registry: every collection it serves.
static REGISTRY: agentrun_metrics::Registry = agentrun_metrics::Registry::new();

/// Binds `GET /metrics` at `listen` and serves it until its token is cancelled. None where the
/// listener cannot bind: a guest's reads never wait on metrics.
async fn serve_metrics(
    listen: std::net::SocketAddr,
    access: &agentrun_telemetry::MetricsAccess,
) -> Option<(CancellationToken, tokio::task::JoinHandle<()>)> {
    for collection in agentrun_remote::metrics::collections() {
        REGISTRY.register_collection(*collection);
    }
    REGISTRY.register(&agentrun_capability::CAPABILITY_ENABLED);
    agentrun_tls::register_metrics(&REGISTRY);
    let listener = agentrun_telemetry::MetricsListener::bind(
        agentrun_telemetry::MetricsAddress::Tcp(listen),
        access,
        &REGISTRY,
    )
    .await;
    match listener {
        Ok(listener) => {
            tracing::info!(address = %listen, "the remote process serves its metrics");
            let stop = CancellationToken::new();
            let served = tokio::spawn(listener.serve(stop.clone().cancelled_owned()));
            Some((stop, served))
        }
        Err(error) => {
            tracing::warn!(address = %listen, %error, "the process serves no metrics");
            None
        }
    }
}

/// Waits for `stop`, or (with `signals`) for `SIGTERM` or `SIGINT`.
pub async fn stopped(stop: CancellationToken, signals: bool) {
    if !signals {
        stop.cancelled().await;
        return;
    }
    use tokio::signal::unix::{SignalKind, signal};
    let (Ok(mut terminate), Ok(mut interrupt)) = (
        signal(SignalKind::terminate()),
        signal(SignalKind::interrupt()),
    ) else {
        tracing::warn!("no signal handler: the process stops only when asked");
        stop.cancelled().await;
        return;
    };
    tokio::select! {
        () = stop.cancelled() => {}
        _ = terminate.recv() => {}
        _ = interrupt.recv() => {}
    }
}

/// Runs the remote process until `stop`, or a stop signal where `mode` follows them.
pub fn run(
    configuration: &NodeConfiguration,
    manager: Arc<Manager>,
    stop: CancellationToken,
    mode: RunMode,
) -> Result<()> {
    let mut progress = Progress::new("remote", START_ORDER, &manager);
    // Embedded, the process is a test runner's.
    if mode.qualify_host {
        forbid_dumps().map_err(boxed("forbid dumps of the process"))?;
    }
    progress.enter("take the descriptors systemd kept");
    let kept = manager.take_inherited(CHANNEL_SOCKET);
    let settings = settings(configuration);

    progress.enter("check the thread bound against the host's limits");
    match check_threads(&settings.bounds) {
        Ok(_) => {}
        // Embedded, the host's limits are a test runner's.
        Err(error) if !mode.qualify_host => tracing::warn!(%error, "the thread bound is not held"),
        Err(error) => return Err(boxed("check the thread bound")(error)),
    }
    state_memory(&settings.bounds).map_err(boxed("state the memory bound"))?;

    // Before the ruleset: a store is moved aside in the directory it stands in, which may be out
    // of the process's reach later. A second process that runs meanwhile finds them claimed.
    progress.enter("claim the stores for this boot of the host");
    let node = &configuration.node;
    let host = crate::control::host_boot(&node.run_dir, node.instance_uid.as_deref())?;
    crate::boot_stores::claim_for_remote(configuration, &host.boot_id)?;

    // What the probes know of the host's accounts, which the ruleset leaves out.
    let probes = mode
        .qualify_host
        .then(|| crate::backend::probe_context(Some(configuration)));
    let mut left_guests = LeftGuests::default();
    if mode.qualify_host {
        // Before the ruleset: a process that it holds traces none outside it. The records are of
        // this boot, for the stores are claimed.
        progress.enter("take the guests an earlier process paged; give up tracing");
        if settings.driver.pager.is_some_and(|terms| terms.takes_over) {
            left_guests = agentrun_remote::driver::left_guests(&settings.unit.system_dir);
        }
        give_up_tracing().map_err(boxed("give up tracing"))?;
        progress.enter(LANDLOCK);
        crate::restrict::restrict("remote process", configuration.node.landlock, |abi| {
            crate::restrict::remote(abi, configuration, &settings)
        })?;
    }

    progress.enter("lock the remote lock");
    let lock = ProcessLock::take(&settings.unit.lock_path()).map_err(boxed("take the lock"))?;

    progress.enter("raise the descriptor limit and mark an I/O flusher");
    let descriptors = descriptor_need(configuration.node.max_sandboxes);
    match raise_descriptor_limit(descriptors) {
        Ok(()) => {}
        // Embedded, the limit is the host's.
        Err(error) if !mode.qualify_host => tracing::warn!(%error, "the limit stays"),
        Err(error) => return Err(boxed("raise the descriptor limit")(error)),
    }
    // The table is sized while the process has one thread, and after the limit is raised (a
    // descriptor at or above the soft limit cannot be made): a ring thread that waits for the
    // table to grow holds every queue it serves.
    if let Err(error) = size_descriptor_table(descriptors) {
        tracing::warn!(%error, "the descriptor table keeps its size");
    }
    match mark_io_flusher() {
        Ok(()) => {}
        // Embedded, the process may lack the privilege; its unit runs as root.
        Err(error) if !mode.qualify_host => tracing::warn!(%error, "not an I/O flusher"),
        Err(error) => return Err(boxed("mark an I/O flusher")(error)),
    }

    progress.enter("reserve the lowest descriptors for block devices");
    match reserve_block_descriptors() {
        Ok(()) => {}
        // Embedded, the limit of descriptors may be below them.
        Err(error) if !mode.qualify_host => tracing::warn!(%error, "no descriptor is reserved"),
        Err(error) => return Err(boxed("reserve the lowest descriptors")(error)),
    }

    progress.enter("build the serving and background runtimes");
    let runtimes = Runtimes::build(&settings.bounds).map_err(boxed("build the runtimes"))?;
    let metrics_access = agentrun_telemetry::MetricsAccess {
        token_file: configuration.remote.metrics_token_file.clone(),
        is_open: configuration.remote.metrics_open,
    };
    let device_reads = runtimes.device_reads.handle().clone();
    let background = runtimes.background.handle().clone();
    let watched = background.clone();
    let shared = &manager;
    let served: Result<()> = runtimes.serving.block_on(async move {
        let manager = shared;
        // Bound before the channel socket, so a process that can be dialled answers its
        // scrapes. A listener that cannot bind is logged and the process serves on without it.
        // No step of the start order: the order is the one a restart is read against.
        let metrics = serve_metrics(settings.metrics_listen, &metrics_access).await;
        progress.enter("bind the channel socket or take the kept one; send READY=1");
        let listener = match kept {
            Some(fd) => {
                let socket = std::os::unix::net::UnixListener::from(fd);
                socket
                    .set_nonblocking(true)
                    .map_err(|error| DaemonError::io("serve", settings.unit.socket(), error))?;
                tokio::net::UnixListener::from_std(socket)
                    .map_err(|error| DaemonError::io("serve", settings.unit.socket(), error))?
            }
            None => {
                let listener =
                    bind_socket(&settings.unit.socket()).map_err(boxed("bind the channel"))?;
                manager.store(CHANNEL_SOCKET, listener.as_fd());
                listener
            }
        };
        let watchdog = CancellationToken::new();
        let mut fed = None;
        let ready = |service: &Arc<RemoteService>| {
            manager.ready("the channel answers; reopening backings");
            let (manager, service) = (Arc::clone(manager), Arc::clone(service));
            let (progressing, stop) = (Progressing::new(), watchdog.clone());
            fed = Some(tokio::spawn(async move {
                let alive = move || progressing.is_made_by(&service);
                manager.feed_watchdog(alive, stop).await;
            }));
        };
        let mut own = own_composition(configuration, &settings)?;
        own.device_reads = Some(device_reads);
        own.background = Some(background);
        own.left_guests = Arc::new(left_guests);
        let process = start(configuration, &settings, own, listener, ready, probes).await?;

        progress.enter("serve");
        manager.status("serving");
        tokio::spawn(agentrun_tls::keep_identities(
            watchdog.clone().cancelled_owned(),
        ));
        tokio::spawn(agentrun_remote::lag::watch(watched, watchdog.clone()));
        stopped(stop, mode.signals).await;

        progress.enter("stop: end fetches, leave every device for the next process");
        manager.stopping("ending fetches; devices stay for the next process");
        watchdog.cancel();
        if let Some(fed) = fed {
            let _ = fed.await;
        }
        // The listener takes no new scrape; one a scraper still reads is not waited for, so
        // it cannot hold the stop.
        if let Some((stop_metrics, _)) = metrics {
            stop_metrics.cancel();
        }
        process.stop().await;
        Ok(())
    });
    if mode.qualify_host {
        // The devices stay started and their rings serve them until the process ends. The
        // runtimes are left as they are: taking them down would wait for every blocking read,
        // and would drop the reads handed to them, which the rings would answer as failed
        // where the kernel hands an unanswered read to the next process.
        std::mem::forget(runtimes);
        // The next process may take the devices once this one is gone, and no sooner.
        std::mem::forget(lock);
    }
    served
}

/// What this process is composed of under `configuration`.
fn own_composition(
    configuration: &NodeConfiguration,
    settings: &ProcessSettings,
) -> Result<Composition> {
    let pid = i32::try_from(std::process::id()).unwrap_or(i32::MAX);
    // Each end of the channel checks its peer: the control process runs as this account.
    let peer = PeerCheck::only(rustix::process::getuid().as_raw());
    composition(configuration, settings, pid, own_start_time(), peer)
}

async fn start(
    configuration: &NodeConfiguration,
    settings: &ProcessSettings,
    composition: Composition,
    listener: tokio::net::UnixListener,
    ready: impl FnOnce(&Arc<RemoteService>),
    probes: Option<agentrun_capability::ProbeContext>,
) -> Result<RemoteProcess> {
    #[cfg(target_os = "linux")]
    let composed = compose(
        settings,
        composition,
        device_plane(configuration, settings, probes)?,
    )
    .await;
    #[cfg(not(target_os = "linux"))]
    let composed = {
        let _ = (configuration, probes);
        compose::<agentrun_remote::compose::NoPlane>(settings, composition, None).await
    };
    let Composed {
        parts,
        endpoint,
        serves_devices,
    } = composed.map_err(boxed("compose the remote process"))?;
    tracing::info!(endpoint, serves_devices, "the remote process is composed");
    RemoteProcess::start(parts, listener, ready)
        .await
        .map_err(boxed("start the remote process"))
}

/// What `remote-ask close-backings` did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClosedBackings {
    /// Each backing closed, named by its kind and incarnation.
    pub closed: Vec<String>,
    /// The stocked devices the release deleted.
    pub released: u64,
}

/// Whether the remote process on `socket` serves: it answers its hello and is past recovery.
pub fn ask_serving(socket: &std::path::Path) -> std::result::Result<bool, String> {
    let status = agentrun_node::subsystems::RemoteChannel::new(socket)
        .hello()
        .map_err(|error| error.to_string())?;
    Ok(status.phase == agentrun_node_channel::remote::v1::Phase::Serving as i32)
}

/// Closes every backing the remote process on `socket` lists, each named by the backing it
/// lists so one that has since replaced it is left alone, then releases its stock: a node
/// stopped for good leaves no device on the host. The first refusal ends it.
pub fn close_backings(socket: &std::path::Path) -> std::result::Result<ClosedBackings, String> {
    let channel = agentrun_node::subsystems::RemoteChannel::new(socket);
    let mut closed = ClosedBackings::default();
    for backing in channel.list().map_err(|error| error.to_string())? {
        let kind = agentrun_node_channel::remote::v1::BackingKind::try_from(backing.kind)
            .map_err(|_| format!("a backing of no kind: {backing:?}"))?;
        let sandbox = agentrun_identity::SandboxId::parse(&backing.sandbox)
            .map_err(|error| format!("{:?}: {error}", backing.sandbox))?;
        channel
            .close(kind, sandbox, backing.execution, Some(backing.backing))
            .map_err(|error| format!("closing {}: {error}", backing.incarnation))?;
        closed
            .closed
            .push(format!("{} {}", kind.as_str_name(), backing.incarnation));
    }
    closed.released = channel.release_stock().map_err(|error| error.to_string())?;
    Ok(closed)
}

#[cfg(test)]
#[path = "remote.test.rs"]
mod tests;
