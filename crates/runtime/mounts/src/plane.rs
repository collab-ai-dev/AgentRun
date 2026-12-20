//! The mount plane: one orchestrator that records each step in the mount ledger before it acts,
//! so a restart replays a half-done mount or teardown.
//!
//! The create flow: [`MountPlane::admit`] merges and checks the mounts and takes the live mount
//! count; [`MountPlane::prepare`] writes one `prepared` row per mount; [`MountPlane::acquire`]
//! acquires each session (8 at once per sandbox, 32 provider workers per node, 30 s for one
//! sandbox's mounts) and records its endpoint and binding; [`MountPlane::arm`] moves each row
//! to `armed` and answers the drives, devices, forwards and guest mounts; and
//! [`MountPlane::activate`] records that the guest proved them.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agentrun_domain::{GuestPath, MountAccess, ProviderName};
use agentrun_error::ErrorExt;
use agentrun_identity::{MountSessionId, OperationId, SandboxId};
use agentrun_vmm_ir::{
    Backend, CapabilityMatrix, DataDisk, FsAttachment, GuestOs, HostPath, VmDescription, VmSpec,
};
use parking_lot::{Condvar, Mutex};
use snafu::ResultExt;

use crate::attachment::{AttachmentPhase, AttachmentRecord, Binding};
use crate::capture::{
    CaptureKind, LiveFsCapture, Verdict, check_capture, check_create, live_facts,
};
use crate::credential::{Credential, Credentials};
use crate::declaration::{
    Declaration, MountName, MountSet, ScratchFs, ScratchMode, ScratchOwner, Source, SourceKind,
};
use crate::domain::MountDomain;
use crate::error::{
    DescriptionSnafu, InfeasibleSnafu, IoSnafu, LedgerSnafu, MountError, NoExporterSnafu,
    ProviderSnafu, QuarantinedSnafu, Result, TimeoutSnafu, UnreconciledSnafu, conflict,
};
use crate::ledger::MountLedger;
use crate::live::{
    Forward, GuestLiveMount, LiveRoom, RemountGeneration, gateway_port, nfs_options,
};
use crate::metrics::{METRICS, MountMetrics};
use crate::provider::{AcquireDisposition, AcquireRequest, Provider, Providers};
use crate::scratch::{ScratchDeltas, ScratchShape, admit_scratch, scratch_data_disk};
use crate::session::{Endpoint, SessionIdentity, SessionPhase, SessionRecord};
use crate::support::{StartKind, check_backend, check_start};

/// The most mounts of one sandbox acquired at once.
pub const ACQUIRE_PARALLELISM: usize = 8;
/// The most provider calls of the node at once.
pub const PROVIDER_WORKERS: usize = 32;
/// The time one sandbox's mounts have to be acquired.
pub const ACQUIRE_BUDGET: Duration = Duration::from_secs(30);
/// The time reconciliation gives each session.
pub const RECONCILE_BUDGET: Duration = Duration::from_secs(30);

/// The plane's settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaneSettings {
    /// Where each sandbox's scratch deltas go: `<dir>/<sandbox>/<mount>.delta`.
    pub scratch_deltas_dir: HostPath,
    /// The guest volume the node sells, in bytes: no scratch disk is larger.
    pub sellable_disk_bytes: u64,
    pub acquire_parallelism: usize,
    pub provider_workers: usize,
    pub acquire_budget: Duration,
    pub reconcile_budget: Duration,
}

impl PlaneSettings {
    /// The settings of a node with the design's bounds.
    pub fn new(scratch_deltas_dir: HostPath, sellable_disk_bytes: u64) -> Self {
        PlaneSettings {
            scratch_deltas_dir,
            sellable_disk_bytes,
            acquire_parallelism: ACQUIRE_PARALLELISM,
            provider_workers: PROVIDER_WORKERS,
            acquire_budget: ACQUIRE_BUDGET,
            reconcile_budget: RECONCILE_BUDGET,
        }
    }
}

/// What a start asks of the mount plane at admission.
#[derive(Clone, Copy, Debug)]
pub struct AdmissionRequest<'a> {
    /// The sandbox; its tenant mints the mount domain.
    pub sandbox: SandboxId,
    pub start: StartKind,
    /// The template's mounts, which every start carries.
    pub template: &'a [Declaration],
    /// The request's mounts, live mounts already bound to the version's slots.
    pub request: &'a [Declaration],
    /// The `live_fs` capture policy.
    pub live_fs: Option<LiveFsCapture>,
    pub os: GuestOs,
    /// Whether the VM has the native network a live mount is served over.
    pub networked: bool,
    /// Whether the create asks `on_expiry: pause`.
    pub on_expiry_pause: bool,
    /// Whether the create asks a replication period.
    pub replication: bool,
}

/// The mounts a start was admitted with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Admitted {
    pub set: MountSet,
    pub domain: MountDomain,
    /// What the scratch disks charge the guest volume while the guest runs.
    pub scratch_bytes: u64,
    /// Whether a live filesystem forces a copy restore.
    pub copy_restore: bool,
    /// The mounts accepted with a warning (in-band).
    pub warned: Vec<MountName>,
}

/// A scratch disk as the guest mounts it after readiness.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GuestScratch {
    pub name: MountName,
    pub guest_path: GuestPath,
    /// The data disk's position in the VM specification.
    pub data_disk: usize,
    pub fs: ScratchFs,
    pub owner: Option<ScratchOwner>,
    pub mode: Option<ScratchMode>,
}

/// A live filesystem as the readiness barrier mounts it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct GuestFilesystem {
    pub tag: String,
    pub guest_path: GuestPath,
    pub read_only: bool,
}

/// What the guest mounts, in order: the filesystems at the readiness barrier; then, before the
/// environment, the SDK daemon or the application, each scratch disk, the placeholder of each
/// slot, and each live mount.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct GuestMountPlan {
    pub filesystems: Vec<GuestFilesystem>,
    pub scratch: Vec<GuestScratch>,
    pub live: Vec<GuestLiveMount>,
}

/// What arming a sandbox's mounts gives its start.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ArmedMounts {
    /// The scratch disks, in name order: drives after the root's.
    pub data_disks: Vec<DataDisk>,
    pub filesystems: Vec<FsAttachment>,
    /// The forwards the network admission opens.
    pub forwards: Vec<Forward>,
    pub guest: GuestMountPlan,
}

impl ArmedMounts {
    /// The VM description of `spec` with these drives and devices joined.
    pub fn describe(&self, mut spec: VmSpec) -> Result<VmDescription> {
        spec.data_disks.extend(self.data_disks.iter().cloned());
        spec.filesystems.extend(self.filesystems.iter().cloned());
        VmDescription::new(spec).context(DescriptionSnafu {
            what: "the VM description with its mounts",
        })
    }
}

/// Which of a sandbox's mounts a release ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReleaseScope {
    /// Every mount: the sandbox ends.
    All,
    /// The live mounts alone: after a capture, the servers stop and the count stays.
    Live,
}

/// What a teardown did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Teardown {
    /// The attachments removed.
    pub detached: Vec<MountName>,
    /// The attachments kept in `releasing`: a per-sandbox file could not be removed.
    pub kept: Vec<MountName>,
    /// The sessions released.
    pub released: Vec<MountSessionId>,
    /// The sessions whose release failed: kept in `releasing` for reconciliation.
    pub failed: Vec<MountSessionId>,
}

struct Workers {
    free: Mutex<usize>,
    freed: Condvar,
}

struct Permit<'a>(&'a Workers);

impl Workers {
    fn take(&self, deadline: Instant) -> Option<Permit<'_>> {
        let mut free = self.free.lock();
        while *free == 0 {
            if self.freed.wait_until(&mut free, deadline).timed_out() && *free == 0 {
                return None;
            }
        }
        *free -= 1;
        Some(Permit(self))
    }
}

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        *self.0.free.lock() += 1;
        self.0.freed.notify_one();
    }
}

/// The mount plane of a node.
pub struct MountPlane {
    pub(crate) ledger: Arc<dyn MountLedger>,
    pub(crate) providers: Providers,
    pub(crate) credentials: Credentials,
    pub(crate) deltas: Arc<dyn ScratchDeltas>,
    pub(crate) matrix: CapabilityMatrix,
    pub(crate) settings: PlaneSettings,
    pub(crate) reconciled: AtomicBool,
    pub(crate) room: LiveRoom,
    workers: Workers,
    session_locks: Mutex<HashMap<MountSessionId, Arc<Mutex<()>>>>,
    pub(crate) metrics: &'static MountMetrics,
}

impl std::fmt::Debug for MountPlane {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MountPlane")
            .field("backend", &self.matrix.backend)
            .field("reconciled", &self.is_reconciled())
            .field("providers", &self.providers)
            .finish_non_exhaustive()
    }
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

impl MountPlane {
    /// The plane over a ledger, with the node's providers, credentials, scratch deltas and
    /// backend. No device mount is admitted before [`MountPlane::reconcile`] has read the
    /// whole ledger.
    pub fn new(
        ledger: Arc<dyn MountLedger>,
        providers: Providers,
        credentials: Credentials,
        deltas: Arc<dyn ScratchDeltas>,
        matrix: CapabilityMatrix,
        settings: PlaneSettings,
    ) -> Self {
        let room = LiveRoom::new(
            providers
                .live_providers()
                .map(|(name, live)| (name.clone(), live.spec.max_mounts)),
        );
        let workers = Workers {
            free: Mutex::new(settings.provider_workers.max(1)),
            freed: Condvar::new(),
        };
        MountPlane {
            ledger,
            providers,
            credentials,
            deltas,
            matrix,
            settings,
            reconciled: AtomicBool::new(false),
            room,
            workers,
            session_locks: Mutex::new(HashMap::new()),
            metrics: &METRICS,
        }
    }

    /// The plane, reporting to `metrics` instead of the process's.
    pub fn with_metrics(mut self, metrics: &'static MountMetrics) -> Self {
        self.metrics = metrics;
        self
    }

    /// Whether a reconciliation pass has read the whole ledger since the process started: one
    /// atomic load.
    pub fn is_reconciled(&self) -> bool {
        self.reconciled.load(Ordering::Acquire)
    }

    /// The live mount room.
    pub fn room(&self) -> &LiveRoom {
        &self.room
    }

    /// The providers.
    pub fn providers(&self) -> &Providers {
        &self.providers
    }

    /// The ledger.
    pub fn ledger(&self) -> &Arc<dyn MountLedger> {
        &self.ledger
    }

    /// What the node's backend serves.
    pub fn matrix(&self) -> &CapabilityMatrix {
        &self.matrix
    }

    /// The plane's settings.
    pub fn settings(&self) -> &PlaneSettings {
        &self.settings
    }

    // ---------------------------------------------------------------- admission

    /// Admits a start's mounts before any side effect: merges the template's with the
    /// request's, checks what the start may carry, the backend, each scratch disk's size, the
    /// ledger's reconciliation for a device mount, each live mount's provider and capture
    /// policy, and takes the sandbox's live mount count. The count is held until
    /// [`MountPlane::teardown`], which a failed start runs as an ended sandbox does.
    pub fn admit(&self, request: &AdmissionRequest<'_>) -> Result<Admitted> {
        let set = MountSet::merge(request.template, request.request)?;
        check_start(request.start, request.request)?;
        let warned = check_backend(&set, &self.matrix, request.os, request.networked)?
            .into_iter()
            .map(|d| d.name().clone())
            .collect();
        let scratch_bytes = admit_scratch(&set, self.settings.sellable_disk_bytes)?;
        if set.has_device_mount() && !self.is_reconciled() {
            return UnreconciledSnafu.fail();
        }
        let mut providers: Vec<ProviderName> = Vec::new();
        for live in set.live().filter_map(Declaration::live) {
            if self.providers.live(&live.provider).is_none() {
                return InfeasibleSnafu {
                    provider: live.provider.to_string(),
                    reason: "the node does not register the provider",
                }
                .fail();
            }
            providers.push(live.provider.clone());
        }
        let node_local = |name: &ProviderName| {
            self.providers
                .live(name)
                .is_some_and(|live| live.spec.node_local)
        };
        check_create(
            &set,
            request.live_fs,
            &node_local,
            request.on_expiry_pause,
            request.replication,
        )?;
        self.room.admit(request.sandbox, &providers)?;
        Ok(Admitted {
            copy_restore: set.forces_copy_restore(),
            domain: MountDomain::of_sandbox(&request.sandbox),
            set,
            scratch_bytes,
            warned,
        })
    }

    /// The verdict of a capture of a sandbox with these mounts under `policy`, each live mount's
    /// locality read from its provider. A refusal is `not_capturable` naming its reason.
    pub fn check_capture(
        &self,
        set: &MountSet,
        policy: LiveFsCapture,
        capture: CaptureKind,
    ) -> Result<Verdict> {
        let node_local = |name: &ProviderName| {
            self.providers
                .live(name)
                .is_some_and(|live| live.spec.node_local)
        };
        check_capture(policy, &live_facts(set, &node_local), capture)
    }

    // ---------------------------------------------------------------- the ledger rows

    /// The sessions a mount takes: its own, and the directory session an exporter stands on.
    pub fn session_identities(
        &self,
        sandbox: SandboxId,
        declaration: &Declaration,
    ) -> Result<Option<(SessionIdentity, Option<SessionIdentity>)>> {
        let domain = MountDomain::of_sandbox(&sandbox);
        Ok(Some(match declaration.source() {
            Source::HostDirectory(directory) => {
                let inner = SessionIdentity::Directory {
                    path: directory.path.clone(),
                    access: directory.access,
                    domain,
                };
                let cache = declaration
                    .device_profile()
                    .map_or(crate::declaration::CachePreset::SharedConservative, |p| {
                        p.cache()
                    });
                // One daemon per frontend: the exporter names its sandbox.
                let exporter = SessionIdentity::Exporter {
                    inner: inner.id(),
                    access: directory.access,
                    cache,
                    holder: sandbox,
                };
                (exporter, Some(inner))
            }
            Source::ExternalSocket(socket) => (
                SessionIdentity::Socket {
                    path: socket.socket_path.clone(),
                    access: socket.access,
                    domain,
                },
                None,
            ),
            Source::Ephemeral(spec) => (
                SessionIdentity::ScratchBase {
                    shape: ScratchShape::of(spec)?,
                },
                None,
            ),
            Source::Provider(live) => {
                let Some(registered) = self.providers.live(&live.provider) else {
                    return InfeasibleSnafu {
                        provider: live.provider.to_string(),
                        reason: "the node does not register the provider",
                    }
                    .fail();
                };
                (
                    SessionIdentity::Provider {
                        provider: live.provider.clone(),
                        driver: registered.spec.driver.clone(),
                        volume: live.volume.clone(),
                        subpath: live.subpath.clone(),
                        access: live.access,
                        credential: live.secret_ref.clone(),
                        domain,
                        holder: (live.access == MountAccess::Exclusive).then_some(sandbox),
                    },
                    None,
                )
            }
            Source::InBand(_) => return Ok(None),
        }))
    }

    /// Writes one `prepared` row per mount, the declaration frozen. In-band mounts take no
    /// host resource and no row. A replay finds its rows and writes nothing; a row of another
    /// declaration is a conflict.
    pub fn prepare(&self, sandbox: SandboxId, set: &MountSet) -> Result<()> {
        let domain = MountDomain::of_sandbox(&sandbox);
        for declaration in set {
            let Some((session, _)) = self.session_identities(sandbox, declaration)? else {
                continue;
            };
            let record =
                AttachmentRecord::prepared(sandbox, domain, declaration.clone(), session.id());
            if self
                .ledger
                .insert_attachment(&record)
                .context(LedgerSnafu {
                    verb: "write an attachment",
                })?
            {
                continue;
            }
            let stored = self
                .ledger
                .attachment(&sandbox, declaration.name())
                .context(LedgerSnafu {
                    verb: "read an attachment",
                })?;
            match stored {
                Some(stored)
                    if stored.declaration == *declaration && stored.session == record.session => {}
                _ => {
                    return conflict(
                        format!("mount `{}` of sandbox {sandbox}", declaration.name()),
                        "the ledger holds another declaration of the mount",
                    );
                }
            }
        }
        Ok(())
    }

    // ---------------------------------------------------------------- acquire

    /// Acquires each prepared mount of a sandbox and records its endpoint and binding, the row
    /// still `prepared`: up to 8 at once, each taking one of the node's provider workers,
    /// within the budget of one sandbox's mounts. A replayed acquire finds the endpoint in the
    /// row and builds nothing. The first failure is answered once every started acquire ended.
    pub fn acquire(&self, sandbox: SandboxId, operation: OperationId) -> Result<()> {
        let rows: Vec<AttachmentRecord> = self
            .ledger
            .attachments_of(&sandbox)
            .context(LedgerSnafu {
                verb: "list a sandbox's attachments",
            })?
            .into_iter()
            .filter(|row| row.phase == AttachmentPhase::Prepared && row.binding.is_none())
            .collect();
        if rows.is_empty() {
            return Ok(());
        }
        let deadline = Instant::now() + self.settings.acquire_budget;
        let next = AtomicUsize::new(0);
        let failures: Mutex<Vec<(usize, MountError)>> = Mutex::new(Vec::new());
        let workers = self.settings.acquire_parallelism.clamp(1, rows.len());
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(row) = rows.get(i) else {
                            break;
                        };
                        if let Err(error) = self.acquire_one(row, operation, deadline) {
                            failures.lock().push((i, error));
                        }
                    }
                });
            }
        });
        let mut failures = failures.into_inner();
        failures.sort_by_key(|(i, _)| *i);
        match failures.into_iter().next() {
            Some((_, error)) => Err(error),
            None => Ok(()),
        }
    }

    fn acquire_one(
        &self,
        row: &AttachmentRecord,
        operation: OperationId,
        deadline: Instant,
    ) -> Result<()> {
        let declaration = &row.declaration;
        let Some((identity, inner)) = self.session_identities(row.sandbox, declaration)? else {
            return Ok(());
        };
        if identity.id() != row.session {
            return conflict(
                format!("mount `{}` of sandbox {}", declaration.name(), row.sandbox),
                "the mount's session identity changed since its row was written",
            );
        }
        let mut row = row.clone();
        let (endpoint, binding) = match declaration.source() {
            Source::HostDirectory(_) => {
                if !self.providers.has_exporter() {
                    return NoExporterSnafu.fail();
                }
                let Some(inner) = inner else {
                    return conflict(declaration.name().to_string(), "no directory session");
                };
                let directory = self.session_ready(&inner, operation, None, None, deadline)?;
                let endpoint =
                    self.session_ready(&identity, operation, None, Some(&directory), deadline)?;
                let binding = filesystem_binding(declaration, &endpoint)?;
                (endpoint, binding)
            }
            Source::ExternalSocket(_) => {
                let endpoint = self.session_ready(&identity, operation, None, None, deadline)?;
                let binding = filesystem_binding(declaration, &endpoint)?;
                (endpoint, binding)
            }
            Source::Ephemeral(spec) => {
                let shape = ScratchShape::of(spec)?;
                let endpoint = self.session_ready(&identity, operation, None, None, deadline)?;
                let Endpoint::ScratchBase { path: base, .. } = &endpoint else {
                    return conflict(declaration.name().to_string(), "not a scratch base");
                };
                if self.matrix.backend != Backend::Simulated {
                    // The drive names the shared base: the VM's local assembly lays the
                    // sandbox's copy-on-write delta over it, so the plane makes none.
                    let binding = Binding::ScratchDisk {
                        delta: base.clone(),
                        size_bytes: shape.size_bytes(),
                    };
                    let recorded = AttachmentRecord {
                        endpoint: Some(endpoint.clone()),
                        binding: Some(binding),
                        ..row
                    };
                    return self.swap_attachment(AttachmentPhase::Prepared, &recorded);
                }
                let delta = self.delta_path(&row.sandbox, declaration.name())?;
                if !row.files.contains(&delta) {
                    // The row names the file before it is made.
                    let mut named = row.clone();
                    named.files.push(delta.clone());
                    self.swap_attachment(AttachmentPhase::Prepared, &named)?;
                    row = named;
                }
                self.deltas
                    .create(base, shape.size_bytes(), &delta)
                    .context(IoSnafu {
                        what: format!("make the scratch delta {delta}"),
                    })?;
                let binding = Binding::ScratchDisk {
                    delta,
                    size_bytes: shape.size_bytes(),
                };
                (endpoint, binding)
            }
            Source::Provider(live) => {
                let credential = match &live.secret_ref {
                    Some(secret) => Some(self.credentials.read(row.domain, secret)?),
                    None => None,
                };
                let endpoint =
                    self.session_ready(&identity, operation, credential.as_ref(), None, deadline)?;
                let Endpoint::NfsServer { port } = endpoint else {
                    return conflict(declaration.name().to_string(), "not an NFS server");
                };
                (endpoint, Binding::LiveMount { server_port: port })
            }
            Source::InBand(_) => return Ok(()),
        };
        let recorded = AttachmentRecord {
            endpoint: Some(endpoint),
            binding: Some(binding),
            ..row
        };
        self.swap_attachment(AttachmentPhase::Prepared, &recorded)
    }

    fn delta_path(&self, sandbox: &SandboxId, mount: &MountName) -> Result<HostPath> {
        self.settings
            .scratch_deltas_dir
            .join(&format!("{sandbox}/{mount}.delta"))
            .context(DescriptionSnafu {
                what: "a scratch delta's path",
            })
    }

    pub(crate) fn session_lock(&self, id: &MountSessionId) -> Arc<Mutex<()>> {
        let mut locks = self.session_locks.lock();
        locks.retain(|_, lock| Arc::strong_count(lock) > 1);
        Arc::clone(locks.entry(id.clone()).or_default())
    }

    pub(crate) fn provider_of(&self, identity: &SessionIdentity) -> Result<Arc<dyn Provider>> {
        match self.providers.for_identity(identity) {
            Some(provider) => Ok(provider),
            None => match identity {
                SessionIdentity::Exporter { .. } => NoExporterSnafu.fail(),
                _ => InfeasibleSnafu {
                    provider: Providers::label(identity),
                    reason: "the node does not register the provider",
                }
                .fail(),
            },
        }
    }

    /// The endpoint of a ready session, acquiring it first where the ledger holds none. Under
    /// the session's lock, so two sandboxes that share it acquire it once.
    fn session_ready(
        &self,
        identity: &SessionIdentity,
        operation: OperationId,
        credential: Option<&Credential>,
        inner: Option<&Endpoint>,
        deadline: Instant,
    ) -> Result<Endpoint> {
        let id = identity.id();
        let lock = self.session_lock(&id);
        let _held = lock.lock();
        let provider = self.provider_of(identity)?;
        // A releasing or freed session is gone after one turn, so two turns decide.
        for _ in 0..2 {
            let stored = self.ledger.session(&id).context(LedgerSnafu {
                verb: "read a session",
            })?;
            match stored {
                Some(session) => match session.phase {
                    SessionPhase::Ready => {
                        return match session.endpoint {
                            Some(endpoint) => Ok(endpoint),
                            None => conflict(id.to_string(), "a ready session without endpoint"),
                        };
                    }
                    SessionPhase::Quarantined => {
                        return QuarantinedSnafu {
                            session: id.to_string(),
                            reason: "its provider could not say what an acquire did",
                        }
                        .fail();
                    }
                    SessionPhase::Releasing => self.finish_release(&session, &*provider)?,
                    SessionPhase::Acquiring => {
                        if let Some(endpoint) = self.settle(&session, &*provider)? {
                            return Ok(endpoint);
                        }
                    }
                },
                None => {
                    if Instant::now() >= deadline {
                        return TimeoutSnafu {
                            what: format!("the acquire of session {id}"),
                            budget: self.settings.acquire_budget,
                        }
                        .fail();
                    }
                    let Some(_permit) = self.workers.take(deadline) else {
                        return TimeoutSnafu {
                            what: "a provider worker".to_string(),
                            budget: self.settings.acquire_budget,
                        }
                        .fail();
                    };
                    let session = SessionRecord::acquiring(identity.clone(), operation, now_ms());
                    self.insert_session(&session)?;
                    let request = AcquireRequest {
                        session: &session,
                        operation,
                        credential,
                        inner,
                        deadline,
                    };
                    let failure = match provider.acquire(&request) {
                        Ok(endpoint) => {
                            self.swap_session(
                                SessionPhase::Acquiring,
                                &session.ready(endpoint.clone()),
                            )?;
                            return Ok(endpoint);
                        }
                        Err(error) => provider_error(identity, "acquire", &error, credential),
                    };
                    tracing::warn!(session = %id, error = %failure, "an acquire failed; asking its disposition");
                    return match self.settle(&session, &*provider) {
                        Ok(Some(endpoint)) => Ok(endpoint),
                        Ok(None) | Err(_) => Err(failure),
                    };
                }
            }
        }
        conflict(id.to_string(), "the session changed under the acquire")
    }

    /// Settles an acquire whose outcome the ledger does not hold: the endpoint where it was
    /// applied, none where it was not (the identity is free), and a quarantine where the
    /// provider cannot say.
    pub(crate) fn settle(
        &self,
        session: &SessionRecord,
        provider: &dyn Provider,
    ) -> Result<Option<Endpoint>> {
        match provider.disposition(session) {
            Ok(AcquireDisposition::Applied(endpoint)) => {
                self.swap_session(session.phase, &session.ready(endpoint.clone()))?;
                Ok(Some(endpoint))
            }
            Ok(AcquireDisposition::NotApplied) => {
                self.delete_session(&session.id, session.phase)?;
                Ok(None)
            }
            Ok(AcquireDisposition::Unknown) | Err(_) => {
                if session.phase != SessionPhase::Quarantined {
                    self.swap_session(
                        session.phase,
                        &session.with_phase(SessionPhase::Quarantined),
                    )?;
                }
                QuarantinedSnafu {
                    session: session.id.to_string(),
                    reason: "its provider could not say what an acquire did",
                }
                .fail()
            }
        }
    }

    // ---------------------------------------------------------------- arm and activate

    /// Arms each acquired row of a sandbox: the scratch disks and filesystem devices join the
    /// VM specification, the network admission forwards each live mount's port. Answers what
    /// the start needs, the guest's live mounts at `generation`.
    pub fn arm(&self, sandbox: SandboxId, generation: RemountGeneration) -> Result<ArmedMounts> {
        let rows = self.ledger.attachments_of(&sandbox).context(LedgerSnafu {
            verb: "list a sandbox's attachments",
        })?;
        let mut armed = ArmedMounts::default();
        let mounts_scratch = self.matrix.backend != Backend::Simulated;
        let mut live_index = 0usize;
        for row in rows {
            let declaration = &row.declaration;
            if row.binding.is_none() {
                return conflict(
                    format!("mount `{}` of sandbox {sandbox}", declaration.name()),
                    "the mount is not acquired",
                );
            }
            match row.phase {
                AttachmentPhase::Prepared | AttachmentPhase::Degraded => {
                    self.swap_attachment(row.phase, &row.with_phase(AttachmentPhase::Armed))?;
                }
                AttachmentPhase::Armed | AttachmentPhase::Active => {}
                AttachmentPhase::Releasing | AttachmentPhase::Quarantined => {
                    return conflict(
                        format!("mount `{}` of sandbox {sandbox}", declaration.name()),
                        "the mount is being released",
                    );
                }
            }
            match (&row.binding, declaration.source()) {
                (Some(Binding::ScratchDisk { delta, .. }), Source::Ephemeral(spec)) => {
                    let shape = ScratchShape::of(spec)?;
                    if mounts_scratch {
                        armed.guest.scratch.push(GuestScratch {
                            name: declaration.name().clone(),
                            guest_path: declaration.guest_path().clone(),
                            data_disk: armed.data_disks.len(),
                            fs: spec.fs,
                            owner: spec.owner.clone(),
                            mode: spec.mode,
                        });
                    }
                    armed.data_disks.push(scratch_data_disk(delta, shape));
                }
                (Some(Binding::Filesystem { tag, socket }), _) => {
                    let profile = declaration
                        .device_profile()
                        .unwrap_or(crate::declaration::DeviceProfile::DEFAULT);
                    armed.filesystems.push(FsAttachment {
                        tag: tag.clone(),
                        socket: socket.clone(),
                        num_queues: profile.request_queues(),
                        queue_size: profile.queue_size(),
                    });
                    armed.guest.filesystems.push(GuestFilesystem {
                        tag: tag.clone(),
                        guest_path: declaration.guest_path().clone(),
                        read_only: declaration.read_only(),
                    });
                }
                (Some(Binding::LiveMount { server_port }), Source::Provider(_)) => {
                    let port = gateway_port(live_index)?;
                    live_index += 1;
                    armed.forwards.push(Forward {
                        mount: declaration.name().clone(),
                        gateway_port: port,
                        server_port: *server_port,
                    });
                    let cache = declaration.live_cache();
                    // A bound goes to the guest only where the declaration names it: an agent
                    // that knows none still mounts a mount that names none.
                    armed.guest.live.push(GuestLiveMount {
                        name: declaration.name().clone(),
                        guest_path: declaration.guest_path().clone(),
                        gateway_port: port,
                        read_only: declaration.read_only(),
                        cached: cache.is_some(),
                        cache_secs: cache.and(declaration.fields().cache_secs),
                        cache_lookups: cache.and(declaration.fields().cache_lookups),
                        options: nfs_options(declaration.read_only(), cache),
                        generation,
                    });
                }
                _ => {
                    return conflict(
                        format!("mount `{}` of sandbox {sandbox}", declaration.name()),
                        "the row's binding is not its source's",
                    );
                }
            }
        }
        Ok(armed)
    }

    /// Records that the guest proved each armed mount works.
    pub fn activate(&self, sandbox: SandboxId) -> Result<()> {
        for row in self.ledger.attachments_of(&sandbox).context(LedgerSnafu {
            verb: "list a sandbox's attachments",
        })? {
            if row.phase == AttachmentPhase::Armed {
                self.swap_attachment(
                    AttachmentPhase::Armed,
                    &row.with_phase(AttachmentPhase::Active),
                )?;
            }
        }
        Ok(())
    }

    /// Records that the backend died under a live device: the attachment is degraded and never
    /// remounted.
    pub fn degrade(&self, sandbox: SandboxId, mount: &MountName) -> Result<()> {
        let Some(row) = self
            .ledger
            .attachment(&sandbox, mount)
            .context(LedgerSnafu {
                verb: "read an attachment",
            })?
        else {
            return conflict(
                format!("mount `{mount}` of sandbox {sandbox}"),
                "no such row",
            );
        };
        match row.phase {
            AttachmentPhase::Degraded => Ok(()),
            AttachmentPhase::Armed | AttachmentPhase::Active => {
                self.swap_attachment(row.phase, &row.with_phase(AttachmentPhase::Degraded))
            }
            _ => conflict(
                format!("mount `{mount}` of sandbox {sandbox}"),
                "no live device to degrade",
            ),
        }
    }

    // ---------------------------------------------------------------- teardown

    /// Ends a sandbox's mounts: each attachment moves to `releasing`, its per-sandbox files are
    /// deleted, and its row is deleted; then each session with no holder and no dependent
    /// session is released and deleted, an exporter's directory session after it. The sandbox
    /// gives its live mount count back. A failed release is logged and kept.
    pub fn teardown(&self, sandbox: SandboxId) -> Result<Teardown> {
        let teardown = self.release(sandbox, ReleaseScope::All)?;
        self.room.give_back(&sandbox);
        Ok(teardown)
    }

    /// Releases a sandbox's live mounts after a capture: each server uploads what it holds and
    /// stops. The sandbox keeps its count, so its resume here finds room.
    pub fn release_live(&self, sandbox: SandboxId) -> Result<Teardown> {
        self.release(sandbox, ReleaseScope::Live)
    }

    /// Acquires a sandbox's live mounts again from their frozen declarations under the count it
    /// holds: a resume, before the network. What an interrupted resume left is released first.
    pub fn resume_live(
        &self,
        sandbox: SandboxId,
        live: &[Declaration],
        operation: OperationId,
    ) -> Result<()> {
        if live.iter().any(|d| d.kind() != SourceKind::Provider) {
            return conflict(
                format!("the live mounts of sandbox {sandbox}"),
                "a resume acquires live mounts alone",
            );
        }
        self.release(sandbox, ReleaseScope::Live)?;
        self.prepare(sandbox, &MountSet::new(live.to_vec())?)?;
        self.acquire(sandbox, operation)
    }

    fn release(&self, sandbox: SandboxId, scope: ReleaseScope) -> Result<Teardown> {
        let rows = self.ledger.attachments_of(&sandbox).context(LedgerSnafu {
            verb: "list a sandbox's attachments",
        })?;
        let mut teardown = Teardown::default();
        let mut sessions: BTreeSet<MountSessionId> = BTreeSet::new();
        for row in rows {
            if scope == ReleaseScope::Live && row.declaration.kind() != SourceKind::Provider {
                continue;
            }
            sessions.insert(row.session.clone());
            if self.finish_attachment(&row)? {
                teardown.detached.push(row.name().clone());
            } else {
                teardown.kept.push(row.name().clone());
            }
        }
        for session in sessions {
            self.release_if_unheld(&session, &mut teardown)?;
        }
        Ok(teardown)
    }

    /// Moves a row to `releasing`, deletes its files and the row; `false` where a file could
    /// not be deleted and the row is kept in `releasing`.
    pub(crate) fn finish_attachment(&self, row: &AttachmentRecord) -> Result<bool> {
        let releasing = row.with_phase(AttachmentPhase::Releasing);
        if row.phase != AttachmentPhase::Releasing {
            self.swap_attachment(row.phase, &releasing)?;
        }
        for file in &row.files {
            if let Err(error) = self.deltas.remove(file) {
                tracing::warn!(%file, %error, sandbox = %row.sandbox, mount = %row.name(),
                    "a mount's file could not be deleted; the row is kept");
                return Ok(false);
            }
        }
        if !self
            .ledger
            .delete_attachment(&row.sandbox, row.name(), AttachmentPhase::Releasing)
            .context(LedgerSnafu {
                verb: "delete an attachment",
            })?
        {
            return conflict(
                format!("mount `{}` of sandbox {}", row.name(), row.sandbox),
                "the row left `releasing` under the teardown",
            );
        }
        Ok(true)
    }

    fn release_if_unheld(&self, id: &MountSessionId, teardown: &mut Teardown) -> Result<()> {
        let lock = self.session_lock(id);
        let inner = {
            let _held = lock.lock();
            let Some(session) = self.ledger.session(id).context(LedgerSnafu {
                verb: "read a session",
            })?
            else {
                return Ok(());
            };
            if self.ledger.holders(id).context(LedgerSnafu {
                verb: "count a session's holders",
            })? > 0
                || self.has_dependents(id)?
            {
                return Ok(());
            }
            let provider = match self.provider_of(&session.identity) {
                Ok(provider) => provider,
                Err(error) => {
                    tracing::warn!(session = %id, %error, "a session's provider is missing; its release waits");
                    teardown.failed.push(id.clone());
                    return Ok(());
                }
            };
            match self.finish_release(&session, &*provider) {
                Ok(()) => teardown.released.push(id.clone()),
                Err(error) => {
                    tracing::warn!(session = %id, %error, "a session's release failed; it is kept");
                    teardown.failed.push(id.clone());
                    return Ok(());
                }
            }
            session.identity.inner().cloned()
        };
        if let Some(inner) = inner {
            self.release_if_unheld(&inner, teardown)?;
        }
        Ok(())
    }

    pub(crate) fn has_dependents(&self, id: &MountSessionId) -> Result<bool> {
        Ok(self
            .ledger
            .sessions()
            .context(LedgerSnafu {
                verb: "list sessions",
            })?
            .iter()
            .any(|s| s.identity.inner() == Some(id)))
    }

    /// Moves a session to `releasing`, calls its provider's release, and deletes it. A failed
    /// release keeps the row in `releasing`.
    pub(crate) fn finish_release(
        &self,
        session: &SessionRecord,
        provider: &dyn Provider,
    ) -> Result<()> {
        let releasing = session.with_phase(SessionPhase::Releasing);
        if session.phase != SessionPhase::Releasing {
            self.swap_session(session.phase, &releasing)?;
        }
        provider
            .release(&releasing)
            .map_err(|error| provider_error(&session.identity, "release", &error, None))?;
        self.delete_session(&session.id, SessionPhase::Releasing)
    }

    // ---------------------------------------------------------------- compare-and-set

    pub(crate) fn insert_session(&self, session: &SessionRecord) -> Result<()> {
        if !self.ledger.insert_session(session).context(LedgerSnafu {
            verb: "write a session",
        })? {
            return conflict(session.id.to_string(), "the session exists");
        }
        self.metrics.session_entered(session.phase);
        Ok(())
    }

    pub(crate) fn swap_session(
        &self,
        expected: SessionPhase,
        session: &SessionRecord,
    ) -> Result<()> {
        if expected != session.phase && !expected.can_become(session.phase) {
            return conflict(session.id.to_string(), "no such phase change of a session");
        }
        if !self
            .ledger
            .swap_session(expected, session)
            .context(LedgerSnafu {
                verb: "change a session",
            })?
        {
            return conflict(
                session.id.to_string(),
                "a compare-and-set of the session was lost",
            );
        }
        if expected != session.phase {
            self.metrics.session_left(expected);
            self.metrics.session_entered(session.phase);
        }
        Ok(())
    }

    pub(crate) fn delete_session(&self, id: &MountSessionId, expected: SessionPhase) -> Result<()> {
        if !self
            .ledger
            .delete_session(id, expected)
            .context(LedgerSnafu {
                verb: "delete a session",
            })?
        {
            return conflict(
                id.to_string(),
                "the session left its phase under the delete",
            );
        }
        self.metrics.session_left(expected);
        Ok(())
    }

    pub(crate) fn swap_attachment(
        &self,
        expected: AttachmentPhase,
        row: &AttachmentRecord,
    ) -> Result<()> {
        if expected != row.phase && !expected.can_become(row.phase) {
            return conflict(
                format!("mount `{}` of sandbox {}", row.name(), row.sandbox),
                "no such phase change of an attachment",
            );
        }
        if !self
            .ledger
            .swap_attachment(expected, row)
            .context(LedgerSnafu {
                verb: "change an attachment",
            })?
        {
            return conflict(
                format!("mount `{}` of sandbox {}", row.name(), row.sandbox),
                "a compare-and-set of the attachment was lost",
            );
        }
        Ok(())
    }
}

fn filesystem_binding(declaration: &Declaration, endpoint: &Endpoint) -> Result<Binding> {
    match endpoint {
        Endpoint::Socket { path } => Ok(Binding::Filesystem {
            tag: declaration.name().to_string(),
            socket: path.clone(),
        }),
        _ => conflict(
            declaration.name().to_string(),
            "a filesystem's endpoint is not a vhost-user socket",
        ),
    }
}

/// A provider's failure, its text scrubbed of every credential value.
pub(crate) fn provider_error(
    identity: &SessionIdentity,
    verb: &'static str,
    error: &agentrun_error::BoxError,
    credential: Option<&Credential>,
) -> MountError {
    let message = error.to_string();
    let message = match credential {
        Some(credential) => credential.scrub(&message),
        None => message,
    };
    ProviderSnafu {
        provider: Providers::label(identity),
        verb,
        message,
        retryable: error.is_retryable(),
    }
    .build()
}

#[cfg(test)]
#[path = "plane.test.rs"]
mod tests;
