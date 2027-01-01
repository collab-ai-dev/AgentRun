//! The mount plane: one orchestrator that records each step in the mount ledger before it acts,
//! so a restart replays a half-done mount or teardown.
//!
//! The create flow: [`MountPlane::admit`] merges and checks the mounts and takes the live mount
//! count; [`MountPlane::prepare`] writes one `prepared` row per mount; [`MountPlane::acquire`]
//! acquires each session (8 at once per sandbox, 32 provider workers per node, 30 s for one
//! sandbox's mounts) and records its endpoint and binding; [`MountPlane::arm`] moves each row
//! to `armed` and answers the drives, devices, forwards and guest mounts; and
//! [`MountPlane::activate`] records that the guest proved them.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use agentrun_domain::{GuestPath, MountAccess, ProviderName};
use agentrun_error::ErrorExt;
use agentrun_identity::{MountSessionId, OperationId, SandboxId};
use agentrun_vmm_ir::{
    Backend, CapabilityMatrix, DataDisk, FsAttachment, GuestOs, HostPath, VmDescription, VmSpec,
};
use parking_lot::{Condvar, Mutex, MutexGuard};
use snafu::ResultExt;

use crate::attachment::{AttachmentPhase, AttachmentRecord, Binding};
use crate::capture::{
    CaptureKind, LiveFsCapture, Unattended, Verdict, check_capture, check_create, live_facts,
};
use crate::credential::{Credential, Credentials};
use crate::declaration::{
    Declaration, MountName, MountSet, ScratchFs, ScratchMode, ScratchOwner, Source, SourceKind,
};
use crate::domain::MountDomain;
use crate::error::{
    DescriptionSnafu, IoSnafu, LedgerSnafu, MountError, NoExporterSnafu, ProviderFault,
    ProviderSnafu, QuarantinedSnafu, Result, TimeoutSnafu, UnreconciledSnafu, UnregisteredSnafu,
    conflict, misplaced,
};
use crate::finish::{FINISH_FIRST, Finisher};
use crate::ledger::MountLedger;
use crate::live::{
    Forward, GuestLiveMount, LiveRoom, RemountGeneration, gateway_port, nfs_options,
};
use crate::metrics::{AcquireOutcome, METRICS, MountMetrics};
use crate::provider::{AcquireDisposition, AcquireRequest, Provider, Providers};
use crate::scratch::{ScratchDeltas, ScratchShape, admit_scratch, scratch_data_disk};
use crate::session::{Endpoint, SessionIdentity, SessionPhase, SessionRecord};
use crate::support::{StartKind, check_backend, check_host_paths, check_start};

/// The most mounts of one sandbox acquired at once.
pub const ACQUIRE_PARALLELISM: usize = 8;
/// The most provider calls of the node at once.
pub const PROVIDER_WORKERS: usize = 32;
/// The time one sandbox's mounts have to be acquired.
pub const ACQUIRE_BUDGET: Duration = Duration::from_secs(30);
/// The time reconciliation gives each session.
pub const RECONCILE_BUDGET: Duration = Duration::from_secs(30);
/// The time one session's release has: the upload of what its server holds is in it.
pub const RELEASE_BUDGET: Duration = Duration::from_secs(60);

/// The plane's settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaneSettings {
    /// Where each sandbox's scratch deltas go: `<dir>/<sandbox>/<mount>.delta`.
    pub scratch_deltas_dir: HostPath,
    /// The guest volume the node sells, in bytes: no scratch disk is larger.
    pub sellable_disk_bytes: u64,
    /// The host's directories and sockets that a start may mount, each exactly as it is listed.
    pub host_paths: Vec<HostPath>,
    pub acquire_parallelism: usize,
    pub provider_workers: usize,
    pub acquire_budget: Duration,
    pub reconcile_budget: Duration,
    pub release_budget: Duration,
}

impl PlaneSettings {
    /// The settings of a node with the design's bounds.
    pub fn new(scratch_deltas_dir: HostPath, sellable_disk_bytes: u64) -> Self {
        PlaneSettings {
            scratch_deltas_dir,
            sellable_disk_bytes,
            host_paths: Vec::new(),
            acquire_parallelism: ACQUIRE_PARALLELISM,
            provider_workers: PROVIDER_WORKERS,
            acquire_budget: ACQUIRE_BUDGET,
            reconcile_budget: RECONCILE_BUDGET,
            release_budget: RELEASE_BUDGET,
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
    /// The captures its lifecycle asks with no user present.
    pub unattended: Unattended,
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
    /// The attachments whose rows are left: a per-sandbox file could not be removed, or the row
    /// could not be changed.
    pub kept: Vec<MountName>,
    /// The sessions released.
    pub released: Vec<MountSessionId>,
    /// The sessions whose release failed: a later pass finishes them
    /// ([`MountPlane::finish_releases`]).
    pub failed: Vec<MountSessionId>,
}

/// Why a session is quarantined whose provider lost an acquire.
pub(crate) const UNKNOWN_ACQUIRE: &str = "its provider could not say what an acquire did";

/// What the acquire of one mount asks of each session it takes.
#[derive(Clone, Copy)]
struct Acquire<'a> {
    operation: OperationId,
    credential: Option<&'a Credential>,
    /// The endpoint of the session this one stands on.
    inner: Option<&'a Endpoint>,
    deadline: Instant,
}

pub(crate) struct Workers {
    free: Mutex<usize>,
    freed: Condvar,
}

pub(crate) struct Permit<'a>(&'a Workers);

impl Workers {
    pub(crate) fn take(&self, deadline: Instant) -> Option<Permit<'_>> {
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
    pub(crate) workers: Workers,
    session_locks: Mutex<HashMap<MountSessionId, Arc<Mutex<()>>>>,
    /// The sandboxes whose teardown left a row.
    pub(crate) ended: Mutex<HashSet<SandboxId>>,
    /// The sandboxes one of whose servers listens on another port than when they started.
    pub(crate) moved: Mutex<BTreeSet<SandboxId>>,
    pub(crate) finisher: Arc<Finisher>,
    /// The plane itself, for the thread that finishes its releases, once the node asks for one.
    pub(crate) background: OnceLock<Weak<MountPlane>>,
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
            ended: Mutex::new(HashSet::new()),
            moved: Mutex::new(BTreeSet::new()),
            finisher: Arc::new(Finisher::default()),
            background: OnceLock::new(),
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

    /// Builds the base of `shape` where none stands, ahead of the start that mounts such a disk.
    /// Nothing is built for a disk larger than the guest volume the node sells: no start of one
    /// comes here. Answers whether the base stands.
    pub fn prepare_scratch(&self, shape: ScratchShape) -> Result<bool> {
        if shape.size_bytes() > self.settings.sellable_disk_bytes {
            return Ok(false);
        }
        self.providers.scratch().base(shape).map(|_| true)
    }

    // ---------------------------------------------------------------- admission

    /// Admits a start's mounts before any side effect: merges the template's with the
    /// request's, checks what the start may carry, the backend, each scratch disk's size, the
    /// ledger's reconciliation for a device mount, each live mount's provider and capture
    /// policy, and takes the sandbox's live mount count. The count is held until
    /// [`MountPlane::teardown`], which a failed start runs as an ended sandbox does.
    pub fn admit(&self, request: &AdmissionRequest<'_>) -> Result<Admitted> {
        let set = MountSet::merge(request.template, request.request)?;
        check_host_paths(&set, &self.settings.host_paths)?;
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
                return UnregisteredSnafu {
                    provider: live.provider.to_string(),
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
        check_create(&set, request.live_fs, &node_local, request.unattended)?;
        // What an earlier start of the same sandbox left is this start's to take up now.
        self.ended.lock().remove(&request.sandbox);
        self.room
            .admit(request.sandbox, &providers)
            .inspect_err(|_| self.metrics.no_room())?;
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
                    return UnregisteredSnafu {
                        provider: live.provider.to_string(),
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
            return misplaced(
                format!("mount `{}` of sandbox {}", declaration.name(), row.sandbox),
                "the mount's session identity changed since its row was written",
            );
        }
        let mut row = row.clone();
        let plain = Acquire {
            operation,
            credential: None,
            inner: None,
            deadline,
        };
        let (endpoint, binding) = match declaration.source() {
            Source::HostDirectory(_) => {
                if !self.providers.has_exporter() {
                    return NoExporterSnafu.fail();
                }
                let Some(inner) = inner else {
                    return misplaced(declaration.name().to_string(), "no directory session");
                };
                // Until a row names the directory session, nothing but its lock holds it.
                let lock = self.session_lock(&inner.id());
                let held = lock.lock();
                let directory = self.session_ready_locked(&inner, &plain, None)?;
                let endpoint = self.session_ready(
                    &identity,
                    &Acquire {
                        inner: Some(&directory),
                        ..plain
                    },
                    Some(held),
                )?;
                let binding = filesystem_binding(declaration, &endpoint)?;
                (endpoint, binding)
            }
            Source::ExternalSocket(_) => {
                let endpoint = self.session_ready(&identity, &plain, None)?;
                let binding = filesystem_binding(declaration, &endpoint)?;
                (endpoint, binding)
            }
            Source::Ephemeral(spec) => {
                let shape = ScratchShape::of(spec)?;
                let endpoint = self.session_ready(&identity, &plain, None)?;
                let Endpoint::ScratchBase { path: base, .. } = &endpoint else {
                    return misplaced(declaration.name().to_string(), "not a scratch base");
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
                let endpoint = self.session_ready(
                    &identity,
                    &Acquire {
                        credential: credential.as_ref(),
                        ..plain
                    },
                    None,
                )?;
                let Endpoint::NfsServer { port } = endpoint else {
                    return misplaced(declaration.name().to_string(), "not an NFS server");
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
                _ => UnregisteredSnafu {
                    provider: Providers::label(identity),
                }
                .fail(),
            },
        }
    }

    /// The endpoint of a ready session, acquiring it first where the ledger holds none. Under
    /// the session's lock, so two sandboxes that share it acquire it once. `inner` is the lock
    /// of the session it stands on, held until its row names that one.
    fn session_ready(
        &self,
        identity: &SessionIdentity,
        acquire: &Acquire<'_>,
        inner: Option<MutexGuard<'_, ()>>,
    ) -> Result<Endpoint> {
        let lock = self.session_lock(&identity.id());
        let _held = lock.lock();
        self.session_ready_locked(identity, acquire, inner)
    }

    fn session_ready_locked(
        &self,
        identity: &SessionIdentity,
        acquire: &Acquire<'_>,
        inner: Option<MutexGuard<'_, ()>>,
    ) -> Result<Endpoint> {
        let acquired = self.join_or_make(identity, acquire, inner);
        self.metrics.acquired(match &acquired {
            Ok((_, outcome)) => *outcome,
            Err(_) => AcquireOutcome::Failed,
        });
        acquired.map(|(endpoint, _)| endpoint)
    }

    fn join_or_make(
        &self,
        identity: &SessionIdentity,
        acquire: &Acquire<'_>,
        mut inner: Option<MutexGuard<'_, ()>>,
    ) -> Result<(Endpoint, AcquireOutcome)> {
        let id = identity.id();
        let Acquire {
            operation,
            credential,
            deadline,
            ..
        } = *acquire;
        let provider = self.provider_of(identity)?;
        // A releasing or freed session is gone after one turn, so two turns decide.
        for _ in 0..2 {
            let stored = self.ledger.session(&id).context(LedgerSnafu {
                verb: "read a session",
            })?;
            match stored {
                Some(session) => match session.phase {
                    // A mount of a server that is gone would wait for it with no end.
                    SessionPhase::Ready
                        if session.identity.provider().is_some()
                            && !self.serves(&session, &provider, deadline)? =>
                    {
                        let endpoint = self.serve_again(&session, provider, deadline)?;
                        return Ok((endpoint, AcquireOutcome::Made));
                    }
                    SessionPhase::Ready => {
                        return match session.endpoint {
                            Some(endpoint) => Ok((endpoint, AcquireOutcome::Joined)),
                            None => misplaced(id.to_string(), "a ready session without endpoint"),
                        };
                    }
                    // A quarantine is looked at again by the next mount: what its store lacks goes
                    // with the credential as it is now.
                    SessionPhase::Quarantined
                        if session.reason.as_deref() != Some(UNKNOWN_ACQUIRE) =>
                    {
                        self.settle_release(&session, &*provider, deadline, false)?;
                    }
                    SessionPhase::Releasing => {
                        self.settle_release(&session, &*provider, deadline, false)?;
                    }
                    SessionPhase::Quarantined | SessionPhase::Acquiring => {
                        if let Some(endpoint) = self.settle(&session, &*provider)? {
                            return Ok((endpoint, AcquireOutcome::Made));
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
                    drop(inner.take());
                    let request = AcquireRequest {
                        session: &session,
                        operation,
                        credential,
                        inner: acquire.inner,
                        deadline,
                    };
                    let failure = match provider.acquire(&request) {
                        Ok(endpoint) => {
                            self.swap_session(
                                SessionPhase::Acquiring,
                                &session.ready(endpoint.clone()),
                            )?;
                            return Ok((endpoint, AcquireOutcome::Made));
                        }
                        Err(error) => provider_error(identity, "acquire", &error, credential),
                    };
                    tracing::warn!(session = %id, error = %failure, "an acquire failed; asking its disposition");
                    return match self.settle(&session, &*provider) {
                        Ok(Some(endpoint)) => Ok((endpoint, AcquireOutcome::Made)),
                        Ok(None) | Err(_) => Err(failure),
                    };
                }
            }
        }
        misplaced(id.to_string(), "the session changed under the acquire")
    }

    /// Settles an acquire whose outcome the ledger does not hold: the endpoint where it was
    /// applied, none where it was not (the identity is free) or goes on without its caller (a
    /// release ends it), and a quarantine where the provider cannot say.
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
            Ok(AcquireDisposition::Underway) => {
                let releasing = session.with_phase(SessionPhase::Releasing);
                self.swap_session(session.phase, &releasing)?;
                self.releases_owed(FINISH_FIRST);
                Ok(None)
            }
            Ok(AcquireDisposition::Unknown) | Err(_) => {
                if session.phase != SessionPhase::Quarantined {
                    self.swap_session(session.phase, &session.quarantined(UNKNOWN_ACQUIRE))?;
                }
                QuarantinedSnafu {
                    session: session.id.to_string(),
                    reason: UNKNOWN_ACQUIRE,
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
                return misplaced(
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
                    return misplaced(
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
                    armed
                        .data_disks
                        .push(scratch_data_disk(delta, shape, spec.versioned()));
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
                    return misplaced(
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
            return misplaced(
                format!("mount `{mount}` of sandbox {sandbox}"),
                "no such row",
            );
        };
        match row.phase {
            AttachmentPhase::Degraded => Ok(()),
            AttachmentPhase::Armed | AttachmentPhase::Active => {
                self.swap_attachment(row.phase, &row.with_phase(AttachmentPhase::Degraded))
            }
            _ => misplaced(
                format!("mount `{mount}` of sandbox {sandbox}"),
                "no live device to degrade",
            ),
        }
    }

    // ---------------------------------------------------------------- teardown

    /// Ends a sandbox's mounts: each attachment moves to `releasing`, its per-sandbox files are
    /// deleted, and its row is deleted; then each session with no holder and no dependent
    /// session is released and deleted, an exporter's directory session after it. It goes
    /// through every mount whatever fails: a release that failed is kept for the thread that
    /// finishes them, and the first failure of the ledger is answered at the end. The sandbox
    /// gives its live mount count back, but for the place that a session keeps whose server is
    /// still to be released.
    pub fn teardown(&self, sandbox: SandboxId) -> Result<Teardown> {
        self.end(sandbox, None)
    }

    /// [`MountPlane::teardown`] of a sandbox that was admitted with `set`: the live mounts that
    /// a capture released, and whose rows are gone, are ended too where their release failed.
    pub fn teardown_admitted(&self, sandbox: SandboxId, set: &MountSet) -> Result<Teardown> {
        self.end(sandbox, Some(set))
    }

    fn end(&self, sandbox: SandboxId, set: Option<&MountSet>) -> Result<Teardown> {
        let result = self.release(sandbox, ReleaseScope::All, set);
        let rows_left = match &result {
            Ok(teardown) => !teardown.kept.is_empty(),
            Err(_) => !self
                .ledger
                .attachments_of(&sandbox)
                .is_ok_and(|rows| rows.is_empty()),
        };
        if rows_left {
            // The pass that finishes the rows gives the places back.
            self.ended.lock().insert(sandbox);
        } else {
            self.room.give_back(&sandbox);
        }
        self.note_owed(result)
    }

    /// Has what a release left finished later, and answers the release.
    fn note_owed(&self, released: Result<Teardown>) -> Result<Teardown> {
        let done = matches!(&released, Ok(done) if done.failed.is_empty() && done.kept.is_empty());
        if !done {
            self.releases_owed(FINISH_FIRST);
        }
        released
    }

    /// Gives back the places of a sandbox whose last rows a pass finished, unless a new start of
    /// the sandbox took them over.
    pub(crate) fn give_back_ended(&self, sandbox: &SandboxId) {
        let mut ended = self.ended.lock();
        if ended.remove(sandbox) {
            self.room.give_back(sandbox);
        }
    }

    /// Has the server of each live mount that `sandbox` may write send its store everything it
    /// holds, all of them by `deadline`, and serve on; answers the changes the stores still lack.
    pub fn flush_live(&self, sandbox: SandboxId, deadline: Instant) -> Result<u64> {
        let rows = self.ledger.attachments_of(&sandbox).context(LedgerSnafu {
            verb: "list a sandbox's attachments",
        })?;
        let mut owed = 0_u64;
        for row in rows {
            if row.declaration.kind() != SourceKind::Provider || row.declaration.read_only() {
                continue;
            }
            owed = owed.saturating_add(self.flush_session(&row.session, deadline)?);
        }
        Ok(owed)
    }

    /// Has the stores of the live mounts of `set` that `sandbox` may write get everything by
    /// `deadline`, while no run of the sandbox is on this node; answers the changes they still
    /// lack. A server that another sandbox uses sends what it holds and serves on. One whose
    /// release is not done counts as a change: what it owes is on this node alone.
    pub fn stores_lack(
        &self,
        sandbox: SandboxId,
        set: &MountSet,
        deadline: Instant,
    ) -> Result<u64> {
        let mut lacking = 0_u64;
        let mut asked = BTreeSet::new();
        for declaration in set.live().filter(|declaration| !declaration.read_only()) {
            let Some((identity, _)) = self.session_identities(sandbox, declaration)? else {
                continue;
            };
            if asked.insert(identity.id()) {
                lacking = lacking.saturating_add(self.flush_session(&identity.id(), deadline)?);
            }
        }
        Ok(lacking)
    }

    /// The changes that the store of session `id` lacks once its server sent what it could by
    /// `deadline`; none where the session ended, which it does with nothing owed.
    fn flush_session(&self, id: &MountSessionId, deadline: Instant) -> Result<u64> {
        let session = self.ledger.session(id).context(LedgerSnafu {
            verb: "read a session",
        })?;
        match session {
            None => Ok(0),
            Some(session) if session.phase == SessionPhase::Ready => self
                .provider_of(&session.identity)?
                .flush(&session, deadline)
                .map_err(|error| provider_error(&session.identity, "flush", &error, None)),
            Some(_) => Ok(1),
        }
    }

    /// Releases a sandbox's live mounts after a capture: each server uploads what it holds and
    /// stops. The sandbox keeps its count, so its resume here finds room.
    pub fn release_live(&self, sandbox: SandboxId) -> Result<Teardown> {
        self.note_owed(self.release(sandbox, ReleaseScope::Live, None))
    }

    fn release(
        &self,
        sandbox: SandboxId,
        scope: ReleaseScope,
        set: Option<&MountSet>,
    ) -> Result<Teardown> {
        let rows = self.ledger.attachments_of(&sandbox).context(LedgerSnafu {
            verb: "list a sandbox's attachments",
        })?;
        let mut teardown = Teardown::default();
        let mut first: Option<MountError> = None;
        let mut sessions: BTreeSet<MountSessionId> = BTreeSet::new();
        for row in rows {
            if scope == ReleaseScope::Live && row.declaration.kind() != SourceKind::Provider {
                continue;
            }
            sessions.insert(row.session.clone());
            match self.finish_attachment(&row) {
                Ok(true) => teardown.detached.push(row.name().clone()),
                Ok(false) => teardown.kept.push(row.name().clone()),
                Err(error) => {
                    tracing::warn!(%sandbox, mount = %row.name(), %error,
                        "a mount's row could not be ended; the teardown goes on with the others");
                    teardown.kept.push(row.name().clone());
                    first.get_or_insert(error);
                }
            }
        }
        for declaration in set.into_iter().flat_map(MountSet::live) {
            if let Ok(Some((identity, _))) = self.session_identities(sandbox, declaration) {
                sessions.insert(identity.id());
            }
        }
        let ended = (scope == ReleaseScope::All).then_some(sandbox);
        for session in sessions {
            if let Err(error) = self.release_if_unheld(&session, ended, &mut teardown) {
                tracing::warn!(%session, %error,
                    "a session could not be released; the teardown goes on with the others");
                teardown.failed.push(session);
                first.get_or_insert(error);
            }
        }
        match first {
            Some(error) => Err(error),
            None => Ok(teardown),
        }
    }

    /// Moves a row to `releasing`, deletes its files and the row; `false` where a file could
    /// not be deleted and the row is kept in `releasing`. No lock covers a row: one that another
    /// call finished meanwhile is done.
    pub(crate) fn finish_attachment(&self, row: &AttachmentRecord) -> Result<bool> {
        let mut row = row.clone();
        if row.phase != AttachmentPhase::Releasing {
            let releasing = row.with_phase(AttachmentPhase::Releasing);
            if let Err(error) = self.swap_attachment(row.phase, &releasing) {
                match self.attachment_now(&row)? {
                    None => return Ok(true),
                    Some(now) if now.phase == AttachmentPhase::Releasing => row = now,
                    Some(_) => return Err(error),
                }
            }
        }
        for file in &row.files {
            if let Err(error) = self.deltas.remove(file) {
                tracing::warn!(%file, %error, sandbox = %row.sandbox, mount = %row.name(),
                    "a mount's file could not be deleted; the row is kept");
                return Ok(false);
            }
        }
        let deleted = self
            .ledger
            .delete_attachment(&row.sandbox, row.name(), AttachmentPhase::Releasing)
            .context(LedgerSnafu {
                verb: "delete an attachment",
            })?;
        // A row in another phase is a later start's of the same mount: this one is gone.
        if !deleted
            && self
                .attachment_now(&row)?
                .is_some_and(|now| now.phase == AttachmentPhase::Releasing)
        {
            return misplaced(
                format!("mount `{}` of sandbox {}", row.name(), row.sandbox),
                "the row stayed `releasing` under its delete",
            );
        }
        Ok(true)
    }

    fn attachment_now(&self, row: &AttachmentRecord) -> Result<Option<AttachmentRecord>> {
        self.ledger
            .attachment(&row.sandbox, row.name())
            .context(LedgerSnafu {
                verb: "read an attachment",
            })
    }

    /// Releases a session that no attachment holds and no session stands on, and then the one
    /// it stood on; one session's lock at a time. `ended` is the sandbox whose end it is: where
    /// the release fails, the session keeps that sandbox's place.
    pub(crate) fn release_if_unheld(
        &self,
        id: &MountSessionId,
        ended: Option<SandboxId>,
        teardown: &mut Teardown,
    ) -> Result<()> {
        let lock = self.session_lock(id);
        let inner = {
            let _held = lock.lock();
            let Some(session) = self.ledger.session(id).context(LedgerSnafu {
                verb: "read a session",
            })?
            else {
                self.room.settled(id);
                return Ok(());
            };
            if self.is_held(id)? {
                return Ok(());
            }
            let released = self.provider_of(&session.identity).and_then(|provider| {
                let deadline = Instant::now() + self.settings.release_budget;
                self.settle_release(&session, &*provider, deadline, ended.is_some())
            });
            if let Err(error) = released {
                tracing::warn!(session = %id, %error, "a session's release failed; it is kept");
                if let (Some(sandbox), Some(provider)) = (&ended, session.identity.provider()) {
                    self.room.owe(Some(sandbox), id, provider);
                }
                teardown.failed.push(id.clone());
                return Ok(());
            }
            teardown.released.push(id.clone());
            session.identity.inner().cloned()
        };
        if let Some(inner) = inner {
            self.release_if_unheld(&inner, ended, teardown)?;
        }
        Ok(())
    }

    /// Whether an attachment names the session or another session stands on it.
    pub(crate) fn is_held(&self, id: &MountSessionId) -> Result<bool> {
        Ok(self.ledger.holders(id).context(LedgerSnafu {
            verb: "count a session's holders",
        })? > 0
            || self.has_dependents(id)?)
    }

    fn has_dependents(&self, id: &MountSessionId) -> Result<bool> {
        Ok(self
            .ledger
            .sessions()
            .context(LedgerSnafu {
                verb: "list sessions",
            })?
            .iter()
            .any(|s| s.identity.inner() == Some(id)))
    }

    // ---------------------------------------------------------------- compare-and-set

    pub(crate) fn insert_session(&self, session: &SessionRecord) -> Result<()> {
        if !self.ledger.insert_session(session).context(LedgerSnafu {
            verb: "write a session",
        })? {
            return misplaced(session.id.to_string(), "the session exists");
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
            return misplaced(session.id.to_string(), "no such phase change of a session");
        }
        if !self
            .ledger
            .swap_session(expected, session)
            .context(LedgerSnafu {
                verb: "change a session",
            })?
        {
            return misplaced(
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
            return misplaced(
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
            return misplaced(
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
            return misplaced(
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
        _ => misplaced(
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
        fault: ProviderFault::of(error),
        retryable: error.is_retryable(),
    }
    .build()
}

#[cfg(test)]
#[path = "plane.test.rs"]
mod tests;
