//! The node's mount plane as the control process composes it: the providers the node file
//! names, the mount ledger over the node store, the plane's settings, the engine's adapter over
//! the plane, and the plane's reconciliation at start.
//!
//! - Host directories, external sockets and the scratch bases (`scratch-bases/` of the first
//!   data directory) are registered always; the exporter where `vmm.virtiofsd` names a binary;
//!   one live mount provider per `mounts.providers.<name>`, each served by the node's mount
//!   server ([`ServerProviders`]).
//! - The ledger is the node store's `mount_sessions` and `mount_attachments`, bound to the
//!   store once the engine over it exists ([`NodeMounts::bind`]).
//! - Each sandbox's scratch deltas go to `scratch-deltas/` of the first data directory; no scratch
//!   disk is larger than the guest volume the node sells.
//! - Reconciliation runs after inventory and before the settling phase ([`NodeMounts::start`]):
//!   a session's outcome depends on whether a VM still holds its device. A failed pass runs again
//!   after 1 s doubling to 60 s; until one reads the whole ledger, a start that declares a device
//!   mount is refused, retryable.
//! - A release that failed, and the sessions reconciliation finds no sandbox for, are finished
//!   by a thread of the plane that runs while something is left.
//! - A thread waits for the end of the mount server ([`NodeMounts::watch_server`]) and starts it
//!   again with the live mounts of every sandbox that runs.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_domain::ProviderName;
use agentrun_identity::SandboxId;
use agentrun_mount_server::client::{Client, Watched};
use agentrun_mounts::credential::Credentials;
use agentrun_mounts::declaration::ScratchFs;
use agentrun_mounts::provider::{AcquireDisposition, AcquireRequest, Health, Release};
use agentrun_mounts::reconcile::{ReconcileReport, reconcile_retry_delay};
use agentrun_mounts::scratch::{
    BaseFormatter, MkfsFormatter, SCRATCH_BASES_DIR, ScratchBases, SparseDeltas,
};
use agentrun_mounts::{
    Endpoint, LiveProviderSpec, MountError, PlaneSettings, Provider, Providers, SessionIdentity,
    SessionRecord,
};
use agentrun_node::subsystems::{MountPlane, PlaneMounts, StoreLedger};
use agentrun_node::{Engine, EngineSettings, InventoryReport, SettleReport, progress};
use agentrun_node_config::{MountProvider, NodeConfiguration};
use agentrun_vmm_driver::Driver;
use agentrun_vmm_ir::{Backend, HostPath};

use crate::error::{DaemonError, Result, boxed};

/// The directory of each sandbox's scratch deltas, under the first data directory.
pub const SCRATCH_DELTAS_DIR: &str = "scratch-deltas";

/// The live mount providers a build serves: the provider of each `mounts.providers.<name>`.
pub trait LiveProviders: Send + Sync {
    /// The provider `name` that `settings` configure; none where this build serves no provider
    /// of its kind.
    fn provider(&self, name: &ProviderName, settings: &MountProvider) -> Option<Arc<dyn Provider>>;

    /// The client of the mount server that serves the providers built so far; none where no
    /// server does.
    fn server(&self) -> Option<Arc<Client>> {
        None
    }
}

/// No live mount provider: a provider the node file names is not registered, and a start that
/// names it is refused as infeasible before any side effect, which placement remembers.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoLiveProviders;

impl LiveProviders for NoLiveProviders {
    fn provider(
        &self,
        _name: &ProviderName,
        _settings: &MountProvider,
    ) -> Option<Arc<dyn Provider>> {
        None
    }
}

/// The live mount providers of this build: each `mounts.providers.<name>` of kind `s3` is served
/// by the node's mount server (`<system_dir>/mount-server`), one daemon for every provider, started
/// from the first provider's `server` binary (`agentrund mount-server`) where none answers.
#[derive(Debug)]
pub struct ServerProviders {
    dir: PathBuf,
    group: Option<PathBuf>,
    client: std::sync::OnceLock<Arc<Client>>,
}

impl ServerProviders {
    /// The providers whose daemon serves `dir`.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        ServerProviders {
            dir: dir.into(),
            group: None,
            client: std::sync::OnceLock::new(),
        }
    }

    /// Has the daemon run in the cgroup at `group`.
    #[must_use]
    pub fn in_group(mut self, group: Option<PathBuf>) -> Self {
        self.group = group;
        self
    }
}

impl LiveProviders for ServerProviders {
    fn provider(&self, name: &ProviderName, settings: &MountProvider) -> Option<Arc<dyn Provider>> {
        let client = self.client.get_or_init(|| {
            let client = Client::new(self.dir.clone(), settings.server.clone());
            Arc::new(client.in_group(self.group.clone()))
        });
        Some(Arc::new(ServerProvider {
            name: name.clone(),
            settings: settings.clone(),
            client: Arc::clone(client),
        }))
    }

    fn server(&self) -> Option<Arc<Client>> {
        self.client.get().cloned()
    }
}

/// How often the node asks its mount server whether each live mount is served, and what they owe
/// their stores. The server's end is seen at once.
const LOOK_EVERY: Duration = Duration::from_secs(15);

/// The wait before a mount server that ends soon after its start, or a server in it that did not
/// start, is started once more: at first, and at most.
const START_AGAIN: (Duration, Duration) = (Duration::from_secs(1), LOOK_EVERY);

/// How long a mount server serves before its end is no more the last one's trouble.
const STEADY: Duration = Duration::from_secs(60);

/// How the node paces the starts of a mount server that is in trouble.
#[derive(Debug, Default)]
struct Pace {
    /// The looks in a row that found trouble.
    troubled: u32,
    /// When the mount server ended last.
    ended: Option<Instant>,
}

impl Pace {
    /// How long the next look waits for the mount server's end.
    fn look(&self) -> Duration {
        match self.troubled {
            0 => LOOK_EVERY,
            looks => (START_AGAIN.0 * 2u32.saturating_pow(looks.min(16) - 1)).min(START_AGAIN.1),
        }
    }

    /// The mount server ended at `now`: how long its start waits. The first one does not.
    fn ended(&mut self, now: Instant) -> Duration {
        let soon = self.ended.replace(now);
        if soon.is_none_or(|last| now.duration_since(last) >= STEADY) {
            return Duration::ZERO;
        }
        self.troubled += 1;
        self.look()
    }

    /// A look at every live mount left `down` of them unserved.
    fn looked(&mut self, down: usize, now: Instant) {
        let unsteady = (self.ended).is_some_and(|last| now.duration_since(last) < STEADY);
        if down > 0 {
            self.troubled += 1;
        } else if !unsteady {
            self.troubled = 0;
        }
    }
}

/// Where the node's mount server keeps its directory: under the system directory, which survives
/// a node's restart, so a restarted node adopts the daemon and its sessions.
pub fn mount_server_dir(system_dir: &Path) -> PathBuf {
    system_dir.join("mount-server")
}

/// The bound on one probe of a session's server.
const SERVER_PROBE_BOUND: Duration = Duration::from_secs(2);

/// One live mount provider over the node's mount server: a session is one NFS server of the
/// daemon, named by the session's ID; its store is the provider's endpoint, the volume its
/// bucket and the subpath a prefix in it.
#[derive(Debug)]
pub struct ServerProvider {
    name: ProviderName,
    settings: MountProvider,
    client: Arc<Client>,
}

fn provider_failure(reason: impl std::fmt::Display) -> agentrun_error::BoxError {
    agentrun_error::BoxError::new(DaemonError::refused(reason.to_string()))
}

impl ServerProvider {
    fn session_name(
        session: &SessionRecord,
    ) -> std::result::Result<agentrun_mount_server::protocol::SessionName, agentrun_error::BoxError>
    {
        agentrun_mount_server::protocol::SessionName::parse(session.id.as_str())
            .map_err(agentrun_error::BoxError::new)
    }

    fn start_of(
        &self,
        request: &AcquireRequest<'_>,
    ) -> std::result::Result<agentrun_mount_server::protocol::StartSession, agentrun_error::BoxError>
    {
        let SessionIdentity::Provider {
            volume,
            subpath,
            access,
            ..
        } = &request.session.identity
        else {
            return Err(provider_failure(format!(
                "provider {}: session {} is not a provider's",
                self.name, request.session.id
            )));
        };
        let credential = match request.credential {
            Some(credential) => Some(agentrun_mount_server::protocol::Secret::new(
                std::str::from_utf8(credential.expose())
                    .map_err(|_| provider_failure("a live mount's credential is not text"))?,
            )),
            None => None,
        };
        Ok(agentrun_mount_server::protocol::StartSession {
            session: Self::session_name(request.session)?,
            operation: request.operation.to_string(),
            store: agentrun_mount_server::protocol::StoreSpec {
                endpoint: self.settings.endpoint.clone(),
                region: self.settings.region.clone(),
                product: self.settings.product.clone(),
                bucket: volume.as_str().to_owned(),
                prefix: subpath
                    .as_ref()
                    .map(|subpath| format!("{}/", subpath.as_str()))
                    .unwrap_or_default(),
            },
            read_only: *access == agentrun_domain::MountAccess::ReadOnly,
            exclusive: *access == agentrun_domain::MountAccess::Exclusive,
            cache_max_bytes: self.settings.cache_max_bytes,
            file_mode: self.settings.file_mode,
            keep_attributes: self.settings.keep_attributes,
            credential,
        })
    }
}

impl Provider for ServerProvider {
    fn acquire(
        &self,
        request: &AcquireRequest<'_>,
    ) -> std::result::Result<Endpoint, agentrun_error::BoxError> {
        let start = self.start_of(request)?;
        let bound = request
            .deadline
            .saturating_duration_since(std::time::Instant::now());
        let (port, adopted) = self
            .client
            .start(start, bound)
            .map_err(agentrun_error::BoxError::new)?;
        if adopted {
            tracing::info!(provider = %self.name, session = %request.session.id, "a live mount server adopted what its cache owed");
        }
        Ok(Endpoint::NfsServer { port })
    }

    fn disposition(
        &self,
        session: &SessionRecord,
    ) -> std::result::Result<AcquireDisposition, agentrun_error::BoxError> {
        use agentrun_mount_server::protocol::SessionState;
        Ok(match self.client.status(&Self::session_name(session)?) {
            Ok(SessionState::Running { port }) => {
                AcquireDisposition::Applied(Endpoint::NfsServer { port })
            }
            // A stopped session's cache is adopted by the next acquire of its identity.
            Ok(SessionState::Stopped { .. } | SessionState::Absent) => {
                AcquireDisposition::NotApplied
            }
            // The start whose caller gave up goes on in the daemon.
            Ok(SessionState::Changing) => AcquireDisposition::Underway,
            Err(error) => {
                tracing::warn!(provider = %self.name, %error, "the mount server cannot say what an acquire did");
                AcquireDisposition::Unknown
            }
        })
    }

    fn probe(
        &self,
        session: &SessionRecord,
    ) -> std::result::Result<Health, agentrun_error::BoxError> {
        use agentrun_mount_server::protocol::SessionState;
        let state = self
            .client
            .status(&Self::session_name(session)?)
            .map_err(agentrun_error::BoxError::new)?;
        Ok(match (state, &session.endpoint) {
            (SessionState::Running { port }, Some(Endpoint::NfsServer { port: recorded }))
                if port == *recorded =>
            {
                if agentrun_mount_server::client::probe(port, SERVER_PROBE_BOUND) {
                    Health::Healthy
                } else {
                    Health::Stale
                }
            }
            (SessionState::Running { .. } | SessionState::Changing, _) => Health::Stale,
            (SessionState::Stopped { .. } | SessionState::Absent, _) => Health::Missing,
        })
    }

    fn reacquire(
        &self,
        request: &AcquireRequest<'_>,
    ) -> std::result::Result<Endpoint, agentrun_error::BoxError> {
        self.acquire(request)
    }

    fn flush(
        &self,
        session: &SessionRecord,
        deadline: std::time::Instant,
    ) -> std::result::Result<u64, agentrun_error::BoxError> {
        self.client
            .flush(&Self::session_name(session)?, deadline)
            .map_err(agentrun_error::BoxError::new)
    }

    fn is_away(&self) -> bool {
        self.client.is_away()
    }

    fn release(
        &self,
        session: &SessionRecord,
        deadline: std::time::Instant,
    ) -> std::result::Result<Release, agentrun_error::BoxError> {
        use agentrun_mount_server::client::Stopped;
        let stopped = self
            .client
            .stop(
                &Self::session_name(session)?,
                &session.operation.to_string(),
                deadline,
            )
            .map_err(agentrun_error::BoxError::new)?;
        Ok(match stopped {
            Stopped::Sent(uploaded) => {
                tracing::info!(provider = %self.name, session = %session.id, uploaded, "a live mount server stopped");
                Release::Done
            }
            Stopped::Owes(changes) => Release::Owes { changes },
        })
    }
}

/// The base of a scratch disk on a backend whose guests mount none (the simulated one): a sparse
/// file of the size, which nothing formats.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnformattedBases;

impl BaseFormatter for UnformattedBases {
    fn format(&self, _fs: ScratchFs, _file: &Path) -> std::result::Result<(), String> {
        Ok(())
    }
}

/// What the mount plane is composed of beside the node file.
#[derive(Clone, Debug)]
pub struct MountInputs<'a> {
    /// The node file.
    pub configuration: &'a NodeConfiguration,
    /// What the node's backend serves.
    pub matrix: &'a agentrun_vmm_ir::CapabilityMatrix,
    /// The first data directory.
    pub data_dir: &'a Path,
    /// The guest volume the node sells, in bytes.
    pub sellable_disk_bytes: u64,
}

/// The node's mount plane, the ledger it writes, and the engine's adapter over it.
#[derive(Debug)]
pub struct NodeMounts {
    plane: Arc<agentrun_mounts::MountPlane>,
    ledger: Arc<StoreLedger>,
    adapter: Arc<PlaneMounts>,
    /// The mount server of the live mounts, where the node has a provider of them.
    server: Option<Arc<Client>>,
}

/// The cgroup of the mount server, beside the VMMs' under the node's: it has a memory limit of its
/// own, so a large volume ends neither the control process nor, ended itself, its guests. None
/// where no provider needs a server or the node keeps no cgroups.
fn server_group(configuration: &NodeConfiguration, backend: Backend) -> Option<PathBuf> {
    let mib = configuration.mounts.held_memory_mib();
    if mib == 0 || backend == Backend::Simulated || !cfg!(target_os = "linux") {
        return None;
    }
    let node = &configuration.node;
    let tree = agentrun_vmm_driver::jail::cgroup::CgroupTree::new(
        Path::new(crate::backend::CGROUP_MOUNT),
        &node.node_id,
        &node.system_dir,
    );
    tree.make_beside("mount-server", mib.saturating_mul(1 << 20))
        .inspect_err(|error| {
            tracing::warn!(%error, "the mount server gets no memory limit of its own");
        })
        .ok()
}

fn host_path(path: &Path) -> Result<HostPath> {
    HostPath::from_path(path).map_err(boxed("name a directory of the mount plane"))
}

impl NodeMounts {
    /// The mount plane of the node `driver` runs on, over the settings the engine is built with.
    pub fn compose<D: Driver>(
        configuration: &NodeConfiguration,
        driver: &D,
        data_dir: &Path,
        settings: &EngineSettings,
    ) -> Result<NodeMounts> {
        NodeMounts::compose_with(
            &MountInputs {
                configuration,
                matrix: driver.capabilities(),
                data_dir,
                sellable_disk_bytes: settings.ceiling.disk_mib().saturating_mul(1 << 20),
            },
            &ServerProviders::new(mount_server_dir(&configuration.node.system_dir))
                .in_group(server_group(configuration, driver.capabilities().backend)),
        )
    }

    /// The mount plane of `inputs`, its live mount providers built by `live`.
    pub fn compose_with(inputs: &MountInputs<'_>, live: &dyn LiveProviders) -> Result<NodeMounts> {
        let configuration = inputs.configuration;
        let simulated = inputs.matrix.backend == Backend::Simulated;
        let formatter: Arc<dyn BaseFormatter> = if simulated {
            Arc::new(UnformattedBases)
        } else {
            Arc::new(MkfsFormatter::default())
        };
        let bases = ScratchBases::new(
            host_path(&inputs.data_dir.join(SCRATCH_BASES_DIR))?,
            formatter,
        );
        let mut providers = Providers::new(Arc::new(bases));
        if let Some(virtiofsd) = &configuration.vmm.virtiofsd {
            let exporter = agentrun_mounts::exporter::Exporter::new(
                virtiofsd.clone(),
                exporter_dir(&configuration.node.run_dir),
            );
            let bytes = exporter.socket_path_bytes();
            let most = agentrun_mounts::declaration::MAX_SOCKET_PATH_BYTES;
            if bytes > most {
                tracing::warn!(
                    dir = %exporter.dir().display(),
                    bytes,
                    most,
                    "an exporter's socket path is past what a Unix socket holds: a host directory \
                     mount is refused on this node; shorten node.run_dir"
                );
            }
            providers = providers.with_exporter(Arc::new(exporter));
        }
        for (name, settings) in &configuration.mounts.providers {
            let name = ProviderName::parse(name).map_err(boxed("read mounts.providers"))?;
            match live.provider(&name, settings) {
                Some(provider) => {
                    providers = providers.with_live(
                        name,
                        LiveProviderSpec {
                            driver: provider_driver(settings).to_owned(),
                            max_mounts: settings.max_mounts,
                            node_local: false,
                        },
                        provider,
                    );
                }
                None => tracing::warn!(
                    provider = %name,
                    "this build serves no live mount provider of the kind the node file names; \
                     a start that names it is refused as infeasible"
                ),
            }
        }
        let mut plane_settings = PlaneSettings::new(
            host_path(&inputs.data_dir.join(SCRATCH_DELTAS_DIR))?,
            inputs.sellable_disk_bytes,
        );
        plane_settings.host_paths = (configuration.mounts.host_paths.iter())
            .map(|path| host_path(path))
            .collect::<Result<_>>()?;
        let ledger = Arc::new(StoreLedger::new());
        let plane = Arc::new(agentrun_mounts::MountPlane::new(
            Arc::clone(&ledger) as _,
            providers,
            Credentials::new(configuration.mounts.credentials_dir.clone()),
            Arc::new(SparseDeltas),
            inputs.matrix.clone(),
            plane_settings,
        ));
        plane.finish_in_background();
        let adapter = Arc::new(PlaneMounts::new(Arc::clone(&plane)));
        Ok(NodeMounts {
            plane,
            ledger,
            adapter,
            server: live.server(),
        })
    }

    /// The engine's mount plane.
    pub fn engine_plane(&self) -> Arc<dyn MountPlane> {
        Arc::clone(&self.adapter) as _
    }

    /// The node's mount plane.
    pub fn plane(&self) -> &Arc<agentrun_mounts::MountPlane> {
        &self.plane
    }

    /// Binds the ledger to the node store of `engine`, which is built over this plane, and reads
    /// back the mounts each sandbox holds, before inventory ends a run.
    pub fn bind<D: Driver + 'static>(&self, engine: &Engine<D>) -> Result<()> {
        if !self.ledger.bind(engine) {
            return Err(DaemonError::refused(
                "the mount ledger is bound to another engine",
            ));
        }
        if let Err(error) = self.adapter.recover() {
            // The pass that reads the whole ledger reads them back.
            tracing::warn!(%error, "the mounts sandboxes hold were not read back yet");
        }
        Ok(())
    }

    /// One reconciliation pass against the VMs `engine` holds after inventory; a pass that read
    /// the whole ledger reads back the mounts each sandbox holds.
    pub fn reconcile<D: Driver + 'static>(
        &self,
        engine: &Engine<D>,
    ) -> std::result::Result<ReconcileReport, MountError> {
        let holding: HashSet<SandboxId> = engine
            .live_vms()
            .into_iter()
            .map(|(sandbox, _, _)| sandbox)
            .chain(
                engine
                    .launches_held()
                    .into_iter()
                    .map(|(_, sandbox)| sandbox),
            )
            .collect();
        let report = self
            .plane
            .reconcile(&|sandbox: &SandboxId| holding.contains(sandbox))?;
        if let Err(error) = self.adapter.recover() {
            tracing::warn!(%error, "the mounts sandboxes hold were not read back");
        }
        Ok(report)
    }

    /// Reconciles once; where the pass fails, runs it again on a thread of its own after 1 s
    /// doubling to 60 s until one reads the whole ledger or the engine halts. Answers whether the
    /// first pass did.
    pub fn reconcile_at_start<D: Driver + 'static>(self: &Arc<Self>, engine: &Engine<D>) -> bool {
        match self.reconcile(engine) {
            Ok(report) => {
                tracing::info!(?report, "mount sessions reconciled");
                return true;
            }
            Err(error) => tracing::warn!(%error, "a mount reconciliation pass failed"),
        }
        let mounts = Arc::clone(self);
        let engine = engine.clone();
        let spawned = std::thread::Builder::new()
            .name("mount-reconcile".to_owned())
            .spawn(move || {
                let mut failures = 1u32;
                while engine.is_alive() && !mounts.plane.is_reconciled() {
                    std::thread::sleep(reconcile_retry_delay(failures));
                    match mounts.reconcile(&engine) {
                        Ok(report) => tracing::info!(?report, "mount sessions reconciled"),
                        Err(error) => {
                            failures = failures.saturating_add(1);
                            tracing::warn!(%error, failures, "a mount reconciliation pass failed");
                        }
                    }
                }
            });
        if let Err(error) = spawned {
            tracing::error!(%error, "no thread runs the mount reconciliation again");
        }
        false
    }

    /// Has the live mounts of the node served for as long as `engine` lives. When the mount server
    /// ends, by a crash or by the host's hand, each session that a sandbox holds is started again
    /// at once: the guests' calls wait meanwhile and then go on. Where a server listens on another
    /// port then, the networks of its guests are to follow.
    pub fn watch_server<D: Driver + 'static>(self: &Arc<Self>, engine: &Engine<D>) {
        let Some(server) = self.server.clone() else {
            return;
        };
        let (mounts, engine) = (Arc::clone(self), engine.clone());
        let watched = std::thread::Builder::new()
            .name("mount-server-watch".into())
            .spawn(move || {
                let mut pace = Pace::default();
                while engine.is_alive() {
                    let watched = server.await_end(pace.look());
                    if watched == Watched::Ended {
                        std::thread::sleep(pace.ended(Instant::now()));
                    }
                    pace.looked(mounts.serve_all(&engine), Instant::now());
                    match server.owing() {
                        Some(owing) => {
                            let metrics = &agentrun_mounts::METRICS;
                            metrics.set_owed(owing.changes, owing.bytes, owing.oldest_secs);
                        }
                        // No live mount needs one, or it does not start.
                        None => await_server(&server, pace.look()),
                    }
                }
            });
        if let Err(error) = watched {
            tracing::error!(%error, "nothing starts the mount server again should it end");
        }
    }

    /// Starts each live mount's server that does not serve again; how many still do not.
    fn serve_all<D: Driver + 'static>(&self, engine: &Engine<D>) -> usize {
        let down = match self.plane.revive_servers() {
            Ok(revival) => revival.down,
            Err(error) => {
                tracing::warn!(%error, "the live mounts' servers were not looked at");
                1
            }
        };
        engine.live_servers_moved(self.plane.take_moved());
        down
    }

    /// The engine's recovery with the mount plane's reconciliation in its place: inventory
    /// (which takes back the stock a previous process left), the reconciliation of the mount
    /// sessions, the VMM pool's refill, then the settling phase within its deadline.
    pub fn start<D: Driver + 'static>(
        self: &Arc<Self>,
        engine: &Engine<D>,
    ) -> agentrun_node::Result<(InventoryReport, SettleReport)> {
        let inventory = engine.recover()?;
        engine
            .progress()
            .moved(progress::RECOVERY, "reconcile the mount sessions");
        self.reconcile_at_start(engine);
        self.watch_server(engine);
        refill_started(engine.driver().start_pool_refill());
        let settled = engine.settle(engine.settings().settle_deadline);
        Ok((inventory, settled))
    }
}

/// How often the node looks whether a mount server runs by now. A look opens a socket that is not
/// there.
const SERVER_LOOK: Duration = Duration::from_secs(1);

/// Waits until a mount server runs, at most `bound`: one that a create just started may end as
/// soon as any other.
fn await_server(server: &Client, bound: Duration) {
    let until = Instant::now() + bound;
    while server.await_end(Duration::ZERO) == Watched::Absent {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        std::thread::sleep(left.min(SERVER_LOOK));
    }
}

/// Whether the VMM pool's refill started: a driver with no pool (`unsupported`) starts none and
/// says nothing; any other failure is logged, and starts then spawn their VMMs inline.
pub fn refill_started(started: agentrun_vmm_driver::Result<()>) -> bool {
    match started {
        Ok(()) => true,
        Err(agentrun_vmm_driver::DriverError::Unsupported { .. }) => false,
        Err(error) => {
            tracing::warn!(%error, "the VMM pool's refill did not start");
            false
        }
    }
}

/// Where the exporter's daemons keep their sockets and owner manifests: the run directory, which
/// a host reboot clears as the node store forgets the mount ledger.
pub fn exporter_dir(run_dir: &Path) -> PathBuf {
    run_dir.join("virtiofsd")
}

/// The driver a provider's sessions name.
fn provider_driver(settings: &MountProvider) -> &'static str {
    match settings.kind {
        agentrun_node_config::ProviderKind::S3 => "s3",
    }
}

#[cfg(test)]
#[path = "mounts.test.rs"]
mod tests;
