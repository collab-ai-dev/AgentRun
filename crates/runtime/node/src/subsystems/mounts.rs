//! The engine's mount plane over the node's mount plane (`agentrun-mounts`): what a start may
//! carry and the room it takes; whether a sandbox can be captured, by its live mounts' capture
//! policy; its live mounts released before a capture and acquired again after one the guest runs
//! on from; and its teardown once its run ended. Beside it, the mount ledger over the node
//! store ([`StoreLedger`]).
//!
//! The mounts of each sandbox are told to the adapter when its start admits them
//! ([`PlaneMounts::attach`]) and read back from the ledger when the process starts
//! ([`PlaneMounts::recover`]); a sandbox the adapter was told nothing of has no mount.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock, Weak};

use agentrun_domain::ProviderName;
use agentrun_error::BoxError;
use agentrun_identity::{ExecutionGeneration, MountSessionId, OperationId, SandboxId, Tenancy};
use agentrun_mounts::{
    AdmissionRequest, AttachmentPhase, AttachmentRecord, CaptureKind, Declaration, LedgerResult,
    LiveFsCapture, MountError, MountLedger, MountName, MountSet, RemountGeneration, ScratchShape,
    SessionIdentity, SessionPhase, SessionRecord, SourceKind, StartKind, Unattended,
};
use agentrun_node_store::{
    BodyCodec, MountAttachmentRow, MountSessionRow, NodeDatabase, NodeTxn, NodeView, WriterUse,
};
use agentrun_vmm_driver::Driver;
use agentrun_vmm_ir::{Backend, GuestOs};
use ahash::AHashMap;
use parking_lot::Mutex;
use snafu::ResultExt;

use crate::engine::{Core, Engine};
use crate::error::{HaltedSnafu, StoreSnafu};
use crate::metrics::{PHASES, PhaseLabel};
use crate::subsystems::planes::DEFAULT_LIVE_FS;
use crate::subsystems::{CaptureUnmounts, Cut, LiveMounts, MountPlane, MountRefusal, MountedLive};

fn refusal(error: MountError) -> MountRefusal {
    match error {
        MountError::NoRoom {
            provider, reason, ..
        } => MountRefusal::NoRoom {
            provider,
            reason: reason.to_owned(),
        },
        MountError::Unregistered { ref provider, .. } => MountRefusal::Infeasible {
            provider: Some(provider.clone()),
            reason: error.to_string(),
        },
        // What a backend or a start does not take, another node's may.
        MountError::NodeInfeasible { .. }
        | MountError::NoExporter { .. }
        | MountError::Unsupported { .. } => MountRefusal::Infeasible {
            provider: None,
            reason: error.to_string(),
        },
        MountError::NotCapturableRefusal { refusal, .. } => MountRefusal::NotCapturable {
            reason: refusal.to_string(),
        },
        MountError::Invalid { .. } => MountRefusal::Invalid {
            reason: error.to_string(),
        },
        other => MountRefusal::Failed(BoxError::new(other)),
    }
}

/// A sandbox's mounts as its start admitted them.
#[derive(Clone, Debug)]
struct Mounted {
    set: MountSet,
    policy: LiveFsCapture,
    /// The scratch disks a restore's checkpoint carries on its drives, fresh over their bases:
    /// no row, no base and no delta of the plane's stand for them.
    carried: Vec<MountName>,
}

impl Mounted {
    /// The mounts the plane holds rows of: the set but the disks a checkpoint carries.
    fn held(&self) -> Result<MountSet, MountError> {
        if self.carried.is_empty() {
            return Ok(self.set.clone());
        }
        MountSet::new(
            self.set
                .iter()
                .filter(|declaration| !self.carried.contains(declaration.name()))
                .cloned()
                .collect(),
        )
    }
}

/// The engine's mount plane over the node's.
pub struct PlaneMounts {
    plane: Arc<agentrun_mounts::MountPlane>,
    mounted: Mutex<AHashMap<SandboxId, Mounted>>,
    /// The scratch disks a capture's unmount parked, which the guest mounts again where it runs
    /// on: held in memory alone, as the guest's own record of them is.
    remounts: Mutex<AHashMap<SandboxId, Vec<agentrun_guest_wire::operations::MountBlockRequest>>>,
    /// The live filesystems a capture detached, which the run that goes on attaches again.
    detached: Mutex<AHashMap<SandboxId, Vec<agentrun_mounts::checkpoint::LiveFilesystem>>>,
}

impl std::fmt::Debug for PlaneMounts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PlaneMounts")
            .field("sandboxes", &self.mounted.lock().len())
            .finish_non_exhaustive()
    }
}

impl PlaneMounts {
    /// The adapter over `plane`.
    pub fn new(plane: Arc<agentrun_mounts::MountPlane>) -> Self {
        PlaneMounts {
            plane,
            mounted: Mutex::new(AHashMap::new()),
            remounts: Mutex::new(AHashMap::new()),
            detached: Mutex::new(AHashMap::new()),
        }
    }

    /// The node's mount plane.
    pub fn plane(&self) -> &Arc<agentrun_mounts::MountPlane> {
        &self.plane
    }

    /// Tells the adapter the mounts `sandbox`'s start admitted, under `policy`.
    pub fn attach(&self, sandbox: SandboxId, set: MountSet, policy: LiveFsCapture) {
        self.attach_carrying(sandbox, set, policy, Vec::new());
    }

    /// Tells the adapter the mounts `sandbox`'s start admitted, under `policy`, of which the
    /// scratch disks `carried` are on the drives of the checkpoint it restores.
    fn attach_carrying(
        &self,
        sandbox: SandboxId,
        set: MountSet,
        policy: LiveFsCapture,
        carried: Vec<MountName>,
    ) {
        self.mounted.lock().insert(
            sandbox,
            Mounted {
                set,
                policy,
                carried,
            },
        );
    }

    /// Reads back the mounts each sandbox holds in the ledger, frozen as its start wrote them,
    /// with the live mount count it took, so a restarted process tears them down and captures
    /// by them; a sandbox told of already keeps what it was told. The capture policy is not in
    /// the ledger: a sandbox read back takes the default until its row restores it
    /// ([`MountPlane::restore`]). Answers the sandboxes read back.
    pub fn recover(&self) -> Result<usize, BoxError> {
        let mut held: BTreeMap<SandboxId, Vec<Declaration>> = BTreeMap::new();
        for row in self.plane.ledger().attachments()? {
            if row.phase != AttachmentPhase::Releasing {
                held.entry(row.sandbox).or_default().push(row.declaration);
            }
        }
        let mut mounted = self.mounted.lock();
        let mut recovered = 0;
        for (sandbox, declarations) in held {
            if mounted.contains_key(&sandbox) {
                continue;
            }
            let set = MountSet::new(declarations).map_err(BoxError::new)?;
            // The live mount count the sandbox took at its admission.
            let providers: Vec<_> = set
                .live()
                .filter_map(Declaration::live)
                .map(|live| live.provider.clone())
                .collect();
            self.plane.room().restore(sandbox, &providers);
            mounted.insert(
                sandbox,
                Mounted {
                    set,
                    policy: DEFAULT_LIVE_FS,
                    carried: Vec::new(),
                },
            );
            recovered += 1;
        }
        Ok(recovered)
    }

    fn mounted(&self, sandbox: &SandboxId) -> Option<Mounted> {
        self.mounted.lock().get(sandbox).cloned()
    }

    /// The capture policy the adapter holds of `sandbox`'s live mounts.
    pub fn policy_of(&self, sandbox: &SandboxId) -> Option<LiveFsCapture> {
        self.mounted
            .lock()
            .get(sandbox)
            .map(|mounted| mounted.policy)
    }

    /// The mounts the engine cannot hand a VM of this backend at this start: a live
    /// filesystem's device and a scratch disk join a boot's specification alone. A restore keeps
    /// its checkpoint's drives: the scratch disks it names are the checkpoint's, which the
    /// restore checked against them. A backend whose guests mount none (the simulated one) takes
    /// them.
    fn unjoined<'a>(&self, mounts: &'a LiveMounts, start: StartKind) -> Option<&'a Declaration> {
        if self.plane.matrix().backend == Backend::Simulated || start == StartKind::Boot {
            return None;
        }
        mounts.mounts.iter().find(|declaration| {
            declaration.is_filesystem()
                || (declaration.kind() == SourceKind::Ephemeral && !carries_scratch(start))
        })
    }
}

/// Whether a start's source carries the scratch disks it names on its drives: a restore of a
/// checkpoint.
fn carries_scratch(start: StartKind) -> bool {
    matches!(start, StartKind::Restore | StartKind::MovedRestore)
}

impl MountPlane for PlaneMounts {
    fn release_servers(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        let Some(mounted) = self.mounted(&sandbox) else {
            return Ok(());
        };
        if mounted.set.live().next().is_some() {
            let asked = std::time::Instant::now();
            self.plane.release_live(sandbox).map_err(BoxError::new)?;
            PHASES.observe(PhaseLabel::LiveMountRelease, asked.elapsed());
        }
        Ok(())
    }

    fn flush_servers(
        &self,
        sandbox: SandboxId,
        deadline: std::time::Instant,
    ) -> Result<u64, BoxError> {
        match self.mounted(&sandbox) {
            Some(mounted) if mounted.set.live().next().is_some() => self
                .plane
                .flush_live(sandbox, deadline)
                .map_err(BoxError::new),
            _ => Ok(0),
        }
    }

    fn stores_lack(
        &self,
        sandbox: SandboxId,
        deadline: std::time::Instant,
    ) -> Result<u64, BoxError> {
        match self.mounted(&sandbox) {
            Some(mounted) => self
                .plane
                .stores_lack(sandbox, &mounted.set, deadline)
                .map_err(BoxError::new),
            None => Ok(0),
        }
    }

    fn rebind_filesystems(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        self.plane
            .rebind_filesystems(sandbox)
            .map(drop)
            .map_err(BoxError::new)
    }

    fn capturable(&self, sandbox: SandboxId, capture: CaptureKind) -> Result<(), String> {
        let Some(mounted) = self.mounted(&sandbox) else {
            return Ok(());
        };
        // A checkpoint detaches each live filesystem's device and attaches it again after:
        // refused for a DAX window, and on a backend without hotplug and vhost-user.
        if self.plane.matrix().backend != Backend::Simulated
            && let Err(error) = agentrun_mounts::checkpoint::check_live_fs_checkpoint(
                &mounted.set,
                self.plane.matrix(),
                GuestOs::Linux,
            )
        {
            return Err(format!("live_fs_checkpoint: {error}"));
        }
        let checked = self
            .plane
            .check_capture(&mounted.set, mounted.policy, capture);
        checked
            .map(drop)
            .map_err(|error| match error.not_capturable() {
                Some(refusal) => refusal.to_string(),
                None => error.to_string(),
            })
    }

    fn prepare_scratch_base(&self, shape: ScratchShape) -> Result<(), BoxError> {
        self.plane
            .prepare_scratch(shape)
            .map(drop)
            .map_err(BoxError::new)
    }

    fn evict_scratch_bases(
        &self,
        is_named: &dyn Fn(&str) -> bool,
    ) -> Result<(usize, u64), BoxError> {
        let sessions = self.plane.ledger().sessions()?;
        let held: ahash::AHashSet<ScratchShape> = sessions
            .iter()
            .filter_map(|session| match session.identity {
                SessionIdentity::ScratchBase { shape } => Some(shape),
                _ => None,
            })
            .collect();
        let in_use = |shape: ScratchShape| held.contains(&shape) || is_named(&shape.base_name());
        let bases = self.plane.providers().scratch();
        let evicted = bases
            .evict_unused(&in_use, std::time::Instant::now())
            .map_err(BoxError::new)?;
        Ok((evicted.bases.len(), evicted.bytes))
    }

    fn release(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        self.remounts.lock().remove(&sandbox);
        self.detached.lock().remove(&sandbox);
        let Some(mounted) = self.mounted.lock().remove(&sandbox) else {
            return Ok(());
        };
        // What it leaves is finished by the plane's own thread.
        self.plane
            .teardown_admitted(sandbox, &mounted.set)
            .map(drop)
            .map_err(BoxError::new)
    }

    fn await_live(
        &self,
        sandbox: SandboxId,
        providers: &[ProviderName],
    ) -> Result<(), MountRefusal> {
        (self.plane.room())
            .await_sandbox(sandbox, providers)
            .map_err(refusal)
    }

    fn end_awaited(&self, sandbox: SandboxId) {
        self.plane.room().end_awaited(&sandbox);
    }

    fn admit_live(
        &self,
        sandbox: SandboxId,
        start: StartKind,
        mounts: &LiveMounts,
        unattended: Unattended,
    ) -> Result<(), MountRefusal> {
        if mounts.is_empty() {
            return Ok(());
        }
        if let Some(declaration) = self.unjoined(mounts, start) {
            return Err(MountRefusal::Infeasible {
                provider: None,
                reason: format!(
                    "{} mount `{}`: a live filesystem and a scratch disk join a boot alone",
                    declaration.kind(),
                    declaration.name()
                ),
            });
        }
        // A start with a live mount that names no capture policy takes the default; one without
        // carries the policy it names, which a set with no live mount refuses.
        let live = mounts
            .mounts
            .iter()
            .any(|declaration| declaration.kind() == SourceKind::Provider);
        let live_fs = match mounts.live_fs {
            None if live => Some(DEFAULT_LIVE_FS),
            named => named,
        };
        // A restore's scratch disks are its checkpoint's, as a template's mounts are its
        // version's: carried by the start, not added by its request.
        let (carried, request): (Vec<Declaration>, Vec<Declaration>) =
            mounts.mounts.iter().cloned().partition(|declaration| {
                declaration.kind() == SourceKind::Ephemeral && carries_scratch(start)
            });
        let admitted = self
            .plane
            .admit(&AdmissionRequest {
                sandbox,
                start,
                template: &carried,
                request: &request,
                live_fs,
                os: GuestOs::Linux,
                networked: true,
                unattended,
            })
            .map_err(refusal)?;
        self.attach_carrying(
            sandbox,
            admitted.set,
            live_fs.unwrap_or(DEFAULT_LIVE_FS),
            carried.iter().map(|d| d.name().clone()).collect(),
        );
        Ok(())
    }

    fn set_up_live(
        &self,
        sandbox: SandboxId,
        operation: OperationId,
        tenancy: Tenancy,
        generation: ExecutionGeneration,
    ) -> Result<MountedLive, BoxError> {
        let Some(mounted) = self.mounted(&sandbox) else {
            return Ok(MountedLive::default());
        };
        let asked = std::time::Instant::now();
        mounted
            .held()
            .and_then(|held| self.plane.prepare(sandbox, &held))
            .and_then(|()| self.plane.acquire(sandbox, operation))
            .inspect(|()| PHASES.observe(PhaseLabel::LiveMountAcquire, asked.elapsed()))
            .and_then(|()| {
                self.plane
                    .arm(sandbox, RemountGeneration::new(tenancy, generation))
            })
            .map(|armed| MountedLive {
                forwards: armed
                    .forwards
                    .iter()
                    .map(|forward| (forward.gateway_port, forward.server_port))
                    .collect(),
                guest: armed.guest.live,
                data_disks: armed.data_disks,
                scratch: armed.guest.scratch,
                blocks: Vec::new(),
                filesystems: armed.filesystems,
                guest_filesystems: armed.guest.filesystems,
            })
            .map_err(BoxError::new)
    }

    fn reconciled(&self) -> bool {
        self.plane.is_reconciled()
    }

    fn holders(&self) -> Vec<SandboxId> {
        self.mounted.lock().keys().copied().collect()
    }

    fn hold_remounts(
        &self,
        sandbox: SandboxId,
        blocks: Vec<agentrun_guest_wire::operations::MountBlockRequest>,
    ) {
        if blocks.is_empty() {
            self.remounts.lock().remove(&sandbox);
        } else {
            self.remounts.lock().insert(sandbox, blocks);
        }
    }

    fn take_remounts(
        &self,
        sandbox: SandboxId,
    ) -> Vec<agentrun_guest_wire::operations::MountBlockRequest> {
        self.remounts.lock().remove(&sandbox).unwrap_or_default()
    }

    fn checkpoint_filesystems(
        &self,
        sandbox: SandboxId,
    ) -> Vec<agentrun_mounts::checkpoint::LiveFilesystem> {
        if self.plane.matrix().backend == Backend::Simulated || self.mounted(&sandbox).is_none() {
            return Vec::new();
        }
        let mut rows = match self.plane.ledger().attachments_of(&sandbox) {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(%sandbox, %error, "a sandbox's attachments were not read");
                return Vec::new();
            }
        };
        rows.sort_by(|a, b| a.declaration.name().cmp(b.declaration.name()));
        rows.iter()
            .filter(|row| row.phase.may_hold_device())
            .filter_map(agentrun_mounts::checkpoint::LiveFilesystem::of)
            .collect()
    }

    fn hold_detached(
        &self,
        sandbox: SandboxId,
        filesystems: Vec<agentrun_mounts::checkpoint::LiveFilesystem>,
    ) {
        if filesystems.is_empty() {
            self.detached.lock().remove(&sandbox);
        } else {
            self.detached.lock().insert(sandbox, filesystems);
        }
    }

    fn take_detached(
        &self,
        sandbox: SandboxId,
    ) -> Vec<agentrun_mounts::checkpoint::LiveFilesystem> {
        self.detached.lock().remove(&sandbox).unwrap_or_default()
    }

    fn capture_unmounts(&self, sandbox: SandboxId, cut: Cut) -> CaptureUnmounts {
        let Some(mounted) = self.mounted(&sandbox) else {
            return CaptureUnmounts::default();
        };
        // A backend whose guests mount nothing (the simulated one) has nothing unmounted.
        if self.plane.matrix().backend == Backend::Simulated {
            return CaptureUnmounts::default();
        }
        let (cuts_live, drops_scratch) = match cut {
            Cut::Pause { drops_scratch } => (
                mounted.policy == LiveFsCapture::DetachOnPause,
                drops_scratch,
            ),
            Cut::Source => (true, true),
        };
        let live = if cuts_live {
            mounted
                .set
                .live()
                .filter(|declaration| declaration.kind() == SourceKind::Provider)
                .map(|declaration| declaration.name().to_string())
                .collect()
        } else {
            Vec::new()
        };
        let scratch = if drops_scratch {
            mounted
                .set
                .scratch()
                .enumerate()
                .filter_map(|(data_disk, declaration)| {
                    let spec = declaration.scratch()?;
                    Some(agentrun_mounts::GuestScratch {
                        name: declaration.name().clone(),
                        guest_path: declaration.guest_path().clone(),
                        data_disk,
                        fs: spec.fs,
                        owner: spec.owner.clone(),
                        mode: spec.mode,
                    })
                })
                .collect()
        } else {
            Vec::new()
        };
        CaptureUnmounts { live, scratch }
    }

    fn kept_writable(&self, sandbox: SandboxId) -> Vec<String> {
        let Some(mounted) = self.mounted(&sandbox) else {
            return Vec::new();
        };
        if mounted.policy != LiveFsCapture::RemountOnResume
            || self.plane.matrix().backend == Backend::Simulated
        {
            return Vec::new();
        }
        mounted
            .set
            .live()
            .filter(|mount| mount.kind() == SourceKind::Provider && !mount.read_only())
            .map(|mount| mount.guest_path().as_str().to_owned())
            .collect()
    }

    fn restore(&self, sandbox: SandboxId, mounts: &LiveMounts) {
        let policy = mounts.capture();
        let mut mounted = self.mounted.lock();
        // A scratch disk the ledger holds no row of is one a restore's checkpoint carried.
        let carried = |known: Option<&MountSet>| -> Vec<Declaration> {
            mounts
                .mounts
                .iter()
                .filter(|declaration| declaration.kind() == SourceKind::Ephemeral)
                .filter(|declaration| known.is_none_or(|set| set.get(declaration.name()).is_none()))
                .cloned()
                .collect()
        };
        if let Some(known) = mounted.get_mut(&sandbox) {
            // Read back from the ledger, which keeps no policy.
            known.policy = policy;
            let carried = carried(Some(&known.set));
            if !carried.is_empty() {
                let names = carried.iter().map(|d| d.name().clone()).collect::<Vec<_>>();
                match MountSet::new(known.set.iter().cloned().chain(carried).collect()) {
                    Ok(set) => {
                        known.set = set;
                        known.carried.extend(names);
                    }
                    Err(error) => {
                        tracing::warn!(%sandbox, %error, "a row's scratch disks do not join its mounts");
                    }
                }
            }
            return;
        }
        let carried = carried(None);
        let carried_names: Vec<MountName> = carried.iter().map(|d| d.name().clone()).collect();
        let live: Vec<Declaration> = mounts
            .mounts
            .iter()
            .filter(|declaration| declaration.kind() == SourceKind::Provider)
            .cloned()
            .chain(carried)
            .collect();
        if live.is_empty() {
            return;
        }
        let set = match MountSet::new(live) {
            Ok(set) => set,
            Err(error) => {
                tracing::warn!(%sandbox, %error, "a row's live mounts do not form a set");
                return;
            }
        };
        // The count its admission took, which a resume here finds.
        let providers: Vec<_> = set
            .live()
            .filter_map(Declaration::live)
            .map(|live| live.provider.clone())
            .collect();
        self.plane.room().restore(sandbox, &providers);
        mounted.insert(
            sandbox,
            Mounted {
                set,
                policy,
                carried: carried_names,
            },
        );
    }

    fn activate(&self, sandbox: SandboxId) -> Result<(), BoxError> {
        if self.mounted(&sandbox).is_none() {
            return Ok(());
        }
        self.plane.activate(sandbox).map_err(BoxError::new)
    }
}

// ---------------------------------------------------------------- the ledger over the store

const SESSIONS: &str = "mount_sessions";
const ATTACHMENTS: &str = "mount_attachments";

/// The node database as the mount ledger reaches it.
trait LedgerDatabase: Send + Sync {
    fn database(&self) -> &NodeDatabase;
}

impl<D: Driver> LedgerDatabase for Core<D> {
    fn database(&self) -> &NodeDatabase {
        self.store.node()
    }
}

/// The mount ledger over the node store's `mount_sessions` and `mount_attachments`: every
/// compare-and-set reads the stored phase and writes in one transaction of the node database's
/// writer; a holder count is the count of a session's attachment rows.
///
/// The store is the engine's, which is built over the mount plane: the ledger is bound to it
/// once it exists ([`StoreLedger::bind`]) and holds it weakly, so the engine's end closes the
/// store. A ledger bound to no running engine fails every call, as an unreadable store does.
#[derive(Default)]
pub struct StoreLedger {
    engine: OnceLock<Weak<dyn LedgerDatabase>>,
}

impl std::fmt::Debug for StoreLedger {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StoreLedger")
            .field("bound", &self.engine.get().is_some())
            .finish()
    }
}

fn session_row(record: &SessionRecord) -> agentrun_node_store::Result<MountSessionRow> {
    Ok(MountSessionRow {
        session_id: record.id.to_string(),
        opened_at_ms: record.opened_at_ms,
        body: BodyCodec::json(SESSIONS, record)?,
    })
}

fn session_of(row: &MountSessionRow) -> agentrun_node_store::Result<SessionRecord> {
    row.body.decode(SESSIONS)
}

fn attachment_row(record: &AttachmentRecord) -> agentrun_node_store::Result<MountAttachmentRow> {
    Ok(MountAttachmentRow {
        sandbox_id: record.sandbox,
        mount_name: record.name().as_str().to_owned(),
        session_id: record.session.to_string(),
        body: BodyCodec::json(ATTACHMENTS, record)?,
    })
}

fn attachment_of(row: &MountAttachmentRow) -> agentrun_node_store::Result<AttachmentRecord> {
    row.body.decode(ATTACHMENTS)
}

fn attachments_of(
    rows: &[MountAttachmentRow],
) -> agentrun_node_store::Result<Vec<AttachmentRecord>> {
    rows.iter().map(attachment_of).collect()
}

impl StoreLedger {
    /// A ledger bound to no store yet.
    pub fn new() -> Self {
        StoreLedger::default()
    }

    /// Binds the ledger to `engine`'s node store; `false` where it was bound already.
    pub fn bind<D: Driver + 'static>(&self, engine: &Engine<D>) -> bool {
        let core: Weak<dyn LedgerDatabase> = Arc::downgrade(&engine.core) as _;
        self.engine.set(core).is_ok()
    }

    fn store(&self) -> LedgerResult<Arc<dyn LedgerDatabase>> {
        self.engine
            .get()
            .and_then(Weak::upgrade)
            .ok_or_else(|| BoxError::new(HaltedSnafu.build()))
    }

    fn read<T>(
        &self,
        body: impl FnOnce(&NodeView<'_>) -> agentrun_node_store::Result<T>,
    ) -> LedgerResult<T> {
        self.store()?
            .database()
            .read(body)
            .context(StoreSnafu)
            .map_err(BoxError::new)
    }

    fn write<T>(
        &self,
        body: impl FnOnce(&mut NodeTxn<'_>) -> agentrun_node_store::Result<T>,
    ) -> LedgerResult<T> {
        self.store()?
            .database()
            .write(WriterUse::Mounts, body)
            .context(StoreSnafu)
            .map_err(BoxError::new)
    }
}

impl MountLedger for StoreLedger {
    fn sessions(&self) -> LedgerResult<Vec<SessionRecord>> {
        self.read(|view| view.mount_sessions()?.iter().map(session_of).collect())
    }

    fn session(&self, id: &MountSessionId) -> LedgerResult<Option<SessionRecord>> {
        self.read(|view| {
            view.mount_session(id.as_str())?
                .as_ref()
                .map(session_of)
                .transpose()
        })
    }

    fn insert_session(&self, record: &SessionRecord) -> LedgerResult<bool> {
        let row = session_row(record)
            .context(StoreSnafu)
            .map_err(BoxError::new)?;
        self.write(|txn| {
            if txn.mount_session(&row.session_id)?.is_some() {
                return Ok(false);
            }
            txn.put_mount_session(&row)?;
            Ok(true)
        })
    }

    fn swap_session(&self, expected: SessionPhase, record: &SessionRecord) -> LedgerResult<bool> {
        let row = session_row(record)
            .context(StoreSnafu)
            .map_err(BoxError::new)?;
        self.write(|txn| match txn.mount_session(&row.session_id)? {
            Some(stored) if session_of(&stored)?.phase == expected => {
                txn.put_mount_session(&row)?;
                Ok(true)
            }
            _ => Ok(false),
        })
    }

    fn delete_session(&self, id: &MountSessionId, expected: SessionPhase) -> LedgerResult<bool> {
        self.write(|txn| match txn.mount_session(id.as_str())? {
            Some(stored) if session_of(&stored)?.phase == expected => {
                let rows = attachments_of(&txn.mount_attachments()?)?;
                if rows.iter().any(|row| row.stands_on(id, expected)) {
                    return Ok(false);
                }
                txn.delete_mount_session(id.as_str())
            }
            _ => Ok(false),
        })
    }

    fn attachments(&self) -> LedgerResult<Vec<AttachmentRecord>> {
        self.read(|view| attachments_of(&view.mount_attachments()?))
    }

    fn attachment(
        &self,
        sandbox: &SandboxId,
        mount: &MountName,
    ) -> LedgerResult<Option<AttachmentRecord>> {
        self.read(|view| {
            view.mount_attachment(sandbox, mount.as_str())?
                .as_ref()
                .map(attachment_of)
                .transpose()
        })
    }

    fn attachments_of(&self, sandbox: &SandboxId) -> LedgerResult<Vec<AttachmentRecord>> {
        self.read(|view| attachments_of(&view.mount_attachments_of(sandbox)?))
    }

    fn attachments_of_session(
        &self,
        session: &MountSessionId,
    ) -> LedgerResult<Vec<AttachmentRecord>> {
        self.read(|view| attachments_of(&view.mount_attachments_of_session(session.as_str())?))
    }

    fn holders(&self, session: &MountSessionId) -> LedgerResult<u64> {
        self.read(|view| Ok(view.mount_attachments_of_session(session.as_str())?.len() as u64))
    }

    fn insert_attachment(&self, record: &AttachmentRecord) -> LedgerResult<bool> {
        let row = attachment_row(record)
            .context(StoreSnafu)
            .map_err(BoxError::new)?;
        self.write(|txn| {
            if txn
                .mount_attachment(&row.sandbox_id, &row.mount_name)?
                .is_some()
            {
                return Ok(false);
            }
            txn.put_mount_attachment(&row)?;
            Ok(true)
        })
    }

    fn swap_attachment(
        &self,
        expected: AttachmentPhase,
        record: &AttachmentRecord,
    ) -> LedgerResult<bool> {
        let row = attachment_row(record)
            .context(StoreSnafu)
            .map_err(BoxError::new)?;
        self.write(
            |txn| match txn.mount_attachment(&row.sandbox_id, &row.mount_name)? {
                Some(stored) if attachment_of(&stored)?.phase == expected => {
                    txn.put_mount_attachment(&row)?;
                    Ok(true)
                }
                _ => Ok(false),
            },
        )
    }

    fn delete_attachment(
        &self,
        sandbox: &SandboxId,
        mount: &MountName,
        expected: AttachmentPhase,
    ) -> LedgerResult<bool> {
        self.write(|txn| match txn.mount_attachment(sandbox, mount.as_str())? {
            Some(stored) if attachment_of(&stored)?.phase == expected => {
                txn.delete_mount_attachment(sandbox, mount.as_str())
            }
            _ => Ok(false),
        })
    }
}

#[cfg(test)]
#[path = "mounts.test.rs"]
mod tests;
