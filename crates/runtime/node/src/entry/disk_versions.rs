//! Disk versions of a sandbox: one recorded while its guest runs on, the list, the rules, an
//! amend and a delete, the compaction that follows each of them, and the sweep.
//!
//! A version is recorded in this order: the guest writes the disk back with no lock held; then,
//! under the sandbox's lock, the journal's row is opened with a new ID for the version, the
//! disk is cut, the store records the version, and the row is closed with the answer. The row
//! is closed, or removed, before the lock is let go. A process that died in between left an
//! open row: the next one closes it where the store has the version, and removes it where not.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::os::unix::fs::MetadataExt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_chains::cut::Drive;
use agentrun_chains::versions::{
    BaseIdentity, SourceRules, VersionSource, base_identity, release_replaced, replaced_bytes,
    stand_on_store,
};
use agentrun_chains::{DeltaRoot, DiskChain, ParentIndex, VmDir};
use agentrun_domain::VersionRules;
use agentrun_error::{BoxError, Disposition, InternalCode};
use agentrun_identity::{DiskVersionId, OperationId, SandboxId, Uuid};
use agentrun_node_store::{NodeState, OperationEntry, SandboxEntry, SandboxRecord, WriterUse};
use agentrun_vmm_driver::{CutBase, DiskCut, DiskCutRequest, Driver};
use agentrun_vmm_ir::{DriveRole, VmDescription, VmSpec};
use ahash::AHashSet;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use snafu::{IntoError, ResultExt};

use crate::engine::journal::section;
use crate::engine::{
    Access, Core, DiskVersionsSection, Engine, OperationRequest, RootfsSection, SandboxGuard,
    applied, begin, replay,
};
use crate::entry::version_imports::{DataOrigin, Wanted, another_size, base_under};
use crate::entry::version_uploads::lower_priority;
use crate::entry::versioned::section_of;
use crate::entry::{Mutation, live_row};
use crate::error::{DiskVersionsSnafu, EngineError, Result, StoreSnafu};
use crate::ledger::Need;
use crate::metrics::{METRICS, VersionTakeAt, VersionTakeStep};
use crate::subsystems::{GuestError, ResolvedTemplate};
use crate::versions::{
    AfterTurn, Compaction, Disk, Durability, Placement, Policy, Shared, Take, TakeCut,
    UploadRefused, VersionError, VersionRecord, VersionStore, compact_turn, learn_present, unlink,
};

/// The one end of the guest's part of a take, however many disks are written back and whatever
/// the guest sends meanwhile.
pub const WRITE_BACK_BOUND: Duration = Duration::from_secs(60);

/// After how long without a call the object of a store leaves the memory. The files stay.
pub const IDLE_STORE: Duration = Duration::from_secs(600);

/// A take of a version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TakeVersion {
    /// The mutation: its operation is the caller's key, and its digest is of what it asked.
    pub mutation: Mutation,
    /// The tenant's labels.
    pub labels: BTreeMap<String, String>,
    /// Whether the version is marked to keep.
    pub keep: bool,
    /// Whether it is to go to the origin.
    pub durable: bool,
    /// After how many seconds it ends.
    pub expires_after_secs: Option<u64>,
    /// Whether it has the root disk too.
    pub root: bool,
}

/// What changes of a version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AmendVersion {
    /// The mutation.
    pub mutation: Mutation,
    /// Labels to add; the bound is on the union.
    pub labels: BTreeMap<String, String>,
    /// Sets or ends the mark to keep.
    pub keep: Option<bool>,
    /// `true` sends it to the origin. `false` is refused: a durable version ends by a delete
    /// or by a time.
    pub durable: Option<bool>,
    /// A new end, counted from now; 0 takes the end away.
    pub expires_after_secs: Option<u64>,
}

/// A version as a call answers it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionView {
    /// Its ID.
    pub id: DiskVersionId,
    /// Its place in the list of its sandbox.
    pub sequence: u64,
    /// When it was taken.
    pub taken_at_ms: u64,
    /// The size of its data disk; none where it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data_disk_bytes: Option<u64>,
    /// The size of its root disk; none where it has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub root_disk_bytes: Option<u64>,
    /// The tenant's labels.
    pub labels: BTreeMap<String, String>,
    /// Whether it is marked to keep.
    pub keep: bool,
    /// Where it is kept: `local`, `uploading` or `durable`. Only a durable version is safe
    /// against the loss of its node.
    pub durability: String,
    /// When it ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<u64>,
    /// Why it is local though it was to be durable: `over_quota` or `failed`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub upload_refused: Option<String>,
    /// How often a call changed it: of two answers the later one has the higher count.
    #[serde(default, skip_serializing_if = "crate::versions::is_zero")]
    pub amendments: u64,
}

impl VersionView {
    /// The view of a record.
    pub fn of(record: &VersionRecord) -> Self {
        let size = |disk: Disk| record.cuts.get(&disk).map(|cut| cut.size_bytes);
        VersionView {
            id: record.id,
            sequence: record.sequence,
            taken_at_ms: record.taken_at_ms,
            data_disk_bytes: size(Disk::Data),
            root_disk_bytes: size(Disk::Root),
            labels: record.labels.clone(),
            keep: record.keep,
            durability: match record.durability {
                Durability::Local {} => "local",
                Durability::Uploading {} => "uploading",
                Durability::Durable { .. } => "durable",
            }
            .to_owned(),
            expires_at_ms: record.expires_at_ms,
            upload_refused: record.upload_refused.map(|why| {
                match why {
                    UploadRefused::OverQuota => "over_quota",
                    UploadRefused::Failed => "failed",
                }
                .to_owned()
            }),
            amendments: record.amendments,
        }
    }
}

/// One page of a sandbox's versions.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionPage {
    /// The versions, oldest first.
    pub versions: Vec<VersionView>,
    /// The cursor of the next page: the sequence number of the last version of this one; none
    /// where no more follow.
    pub next_cursor: Option<u64>,
    /// The rules in force.
    pub rules: VersionRules,
    /// What all versions take beside the disks themselves.
    pub versions_bytes: u64,
    /// The files of the newest chain of the data disk.
    pub layers: u32,
}

/// The takes that run: one of a sandbox at a time.
#[derive(Debug, Default)]
pub struct TakeTurns {
    running: Mutex<AHashSet<SandboxId>>,
}

/// The turn of one take; it is given back when this goes.
#[derive(Debug)]
pub struct TakeTurn<'a> {
    turns: &'a TakeTurns,
    sandbox: SandboxId,
}

impl TakeTurns {
    /// The turn of a take of `sandbox`; none while another one runs.
    pub fn enter(&self, sandbox: SandboxId) -> Option<TakeTurn<'_>> {
        // The turn is made only where it was taken: one that is made and dropped would give
        // back the turn of the take that runs.
        let taken = self.running.lock().insert(sandbox);
        taken.then(|| TakeTurn {
            turns: self,
            sandbox,
        })
    }

    /// How many takes run.
    pub fn running(&self) -> usize {
        self.running.lock().len()
    }
}

impl Drop for TakeTurn<'_> {
    fn drop(&mut self) {
        self.turns.running.lock().remove(&self.sandbox);
    }
}

/// What a store's policy is by the rules of a row.
pub(crate) fn policy_of(kept: &DiskVersionsSection, root_bytes: u64) -> Policy {
    Policy {
        call: SourceRules {
            last: kept.rules.keep_last_count,
            within_ms: kept
                .rules
                .keep_last_secs
                .map(|secs| secs.saturating_mul(1_000)),
        },
        schedule: SourceRules::default(),
        max_bytes: kept.rules.space_bytes(kept.disks_bytes(root_bytes)),
    }
}

fn refusal(code: InternalCode, what: impl Into<String>) -> EngineError {
    DiskVersionsSnafu {
        code,
        what: what.into(),
    }
    .build()
}

/// A refusal that the same call meets no more a moment later.
fn busy(what: impl Into<String>) -> EngineError {
    refusal(InternalCode::CapacityUnavailable, what)
}

/// A refusal that only a change of the sandbox ends.
fn conflict(what: impl Into<String>) -> EngineError {
    refusal(InternalCode::Conflict, what)
}

/// Whether the sandbox of `record` booted `template` in this very version: by the identity of
/// its content, which the row froze at its create, or by its name on this node where the
/// template states none.
fn booted_from(record: &SandboxRecord, template: &ResolvedTemplate) -> bool {
    match (&record.template_identity, &template.identity) {
        (Some(booted), Some(asked)) => booted.value() == asked,
        (None, None) => record.start.template_version.as_deref() == Some(&*template.reference),
        _ => false,
    }
}

fn no_origin() -> EngineError {
    conflict("a durable disk version needs an origin, and this node has none for versions")
}

fn root_is_never_durable() -> EngineError {
    conflict(agentrun_domain::ROOT_NEVER_DURABLE)
}

fn not_found(version: DiskVersionId) -> EngineError {
    refusal(
        InternalCode::DiskVersionNotFound,
        format!("disk version {version} is not on this node"),
    )
}

/// The refusal of a start that begins before its disk version is here: the import it waited for
/// went meanwhile, or it did not wait for one.
fn on_its_way(version: DiskVersionId) -> EngineError {
    busy(format!(
        "disk version {version} is not where the sandbox lands yet: send the same call again"
    ))
}

/// The engine's error of a store's.
pub(crate) fn store_error(what: &'static str, error: VersionError) -> EngineError {
    match &error {
        VersionError::NotFound { id, .. } => not_found(*id),
        VersionError::Over { .. } => conflict(error.to_string()),
        VersionError::Invalid { .. } => EngineError::invalid(error.to_string()),
        _ => crate::error::SubsystemSnafu {
            subsystem: "version store",
            what,
        }
        .into_error(BoxError::new(error)),
    }
}

/// Notes how long the step `step` of a take took.
fn took(step: VersionTakeStep, time: Duration) {
    (METRICS.disk_version_take_step_seconds)
        .with(step)
        .observe_duration(time);
}

/// The bytes that the file `path` takes on its disk; none where it is gone.
fn allocated(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |meta| meta.blocks() * 512)
}

/// The running data disk that keeps versions: its drive in the VM's chain directory.
pub(crate) struct RunningDisk {
    pub(crate) index: usize,
    pub(crate) drive: Drive,
    pub(crate) dir: PathBuf,
}

impl<D: Driver + 'static> Core<D> {
    /// The delta root that has the store of `sandbox`; none where it has none.
    pub(crate) fn store_root(&self, sandbox: SandboxId) -> Option<&DeltaRoot> {
        let name = sandbox.to_string();
        self.shards.roots().find(|root| {
            root.path()
                .join(agentrun_chains::versions::VERSIONS_DIR)
                .join(&name)
                .is_dir()
        })
    }

    /// The store of the row's sandbox: opened where no call opened it before, and made under
    /// `make` where the sandbox has none.
    fn version_store(
        &self,
        entry: &SandboxEntry,
        kept: &DiskVersionsSection,
        make: Option<&DeltaRoot>,
    ) -> Result<Option<Shared>> {
        let sandbox = entry.sandbox_id;
        let root_bytes = crate::engine::disk_mib_of(&entry.record).saturating_mul(1 << 20);
        let policy = policy_of(kept, root_bytes);
        let now = u64::try_from(self.now_ms()).unwrap_or(0);
        self.stores
            .get(sandbox, now, || match self.store_root(sandbox).or(make) {
                Some(root) => self.open_store(root, sandbox, policy, make.is_some()),
                None => Ok(None),
            })
            .map_err(|error| store_error("open the store", error))
    }

    /// Opens a store whose changes the cell is told of.
    fn open_store(
        &self,
        root: &DeltaRoot,
        sandbox: SandboxId,
        policy: Policy,
        create: bool,
    ) -> crate::versions::error::Result<Option<VersionStore>> {
        let mut store = VersionStore::open(root, sandbox, policy, create)?;
        if let Some(store) = &mut store {
            store.tell(&self.reports);
        }
        Ok(store)
    }

    /// The data disk that keeps versions of the running VM of `sandbox`.
    pub(crate) fn running_disk(&self, sandbox: SandboxId) -> Option<RunningDisk> {
        self.running_disk_of(sandbox, Disk::Data)
    }

    /// The drive of `disk` of the running VM of `sandbox`, where that disk keeps versions.
    pub(crate) fn running_disk_of(&self, sandbox: SandboxId, disk: Disk) -> Option<RunningDisk> {
        let description = self
            .live
            .with(&sandbox, |live| self.driver.vm_description(&live.vm))??;
        let layout = description.layout();
        let role = match disk {
            Disk::Root => {
                description.spec().root_keeps_versions.then_some(())?;
                DriveRole::TemplateDisk
            }
            Disk::Data => {
                let position = (description.spec().data_disks)
                    .iter()
                    .position(|disk| disk.keeps_versions)?;
                DriveRole::DataDisk { position }
            }
        };
        let slot = layout.drive(role)?;
        let dir = slot.path.as_path().parent()?.to_path_buf();
        let index = u32::try_from(slot.index).ok()?;
        let vm = VmDir::at(&dir);
        let link = vm.file(&format!("d{index}"));
        Some(RunningDisk {
            index: slot.index,
            drive: Drive::new(vm, index, &link),
            dir,
        })
    }

    /// Whether an operation of `sandbox` is open in the journal.
    pub(crate) fn has_open_operation(&self, sandbox: SandboxId) -> Result<bool> {
        let open = (self.store.shard_for(&sandbox).journal())
            .in_flight()
            .context(StoreSnafu)?;
        Ok(open.iter().any(|entry| entry.record.sandbox_id == sandbox))
    }

    fn drop_operation(&self, sandbox: SandboxId, operation: &OperationId) {
        let removed = self
            .store
            .shard_for(&sandbox)
            .write(WriterUse::Step, |txn| txn.delete_operation(operation));
        if let Err(error) = removed {
            tracing::warn!(%sandbox, %operation, %error, "the row of a disk version that was not recorded stays open; the next start removes it");
        }
    }
}

/// The replay of a journaled call of this module: its answer where it applied.
fn replayed<T: serde::de::DeserializeOwned>(
    entry: &OperationEntry,
    mutation: &Mutation,
) -> Result<T> {
    if entry.record.digest != Some(mutation.digest) {
        return Err(EngineError::IdempotencyConflict {
            operation: mutation.operation_id,
            location: snafu::location!(),
        });
    }
    if entry.in_flight() {
        return Err(busy(
            "the disk version of this key is being taken: send the same key again",
        ));
    }
    let answer = replay(entry)?.ok_or_else(|| {
        EngineError::ambiguous("an applied operation of disk versions with no answer")
    })?;
    serde_json::from_value(answer).map_err(|error| {
        EngineError::ambiguous(format!(
            "the answer of an operation of disk versions: {error}"
        ))
    })
}

fn guest_refusal(disk: &str, error: &GuestError) -> EngineError {
    match error {
        GuestError::Unanswered { reason } | GuestError::Refused { reason } => busy(format!(
            "the guest did not write the disk {disk} back in time: {reason}; nothing was cut"
        )),
        GuestError::Cancelled => busy("the write-back of the disk was cancelled"),
        GuestError::Unsupported { reason } => conflict(format!(
            "the guest's agent is too old to write a disk back: {reason}"
        )),
        GuestError::Disqualified { .. } | GuestError::Failed { .. } => conflict(format!(
            "the guest refuses to write the disk {disk} back: {error}"
        )),
    }
}

/// The data disk of a version, held for one start from before the run has a directory until it
/// has its links.
pub(crate) struct HeldOrigin {
    held: crate::versions::CheckedOut,
    /// What the chain stands on, where it is not the base that the disk has of its own.
    base: Option<PathBuf>,
}

impl HeldOrigin {
    /// What the layout of the run reads the disk from.
    pub(crate) fn source(&self) -> crate::subsystems::BootVersion<'_> {
        crate::subsystems::BootVersion {
            hold: &self.held.hold,
            head: &self.held.head,
            base: self.base.as_deref(),
        }
    }

    /// Lets the hold go: the run has its links, or the start failed.
    pub(crate) fn done(self) {
        if let Err(error) = self.held.release() {
            tracing::warn!(%error, "the hold of a start stays; the sweep of holds takes it");
        }
    }
}

/// Whether the data disk of `sandbox` began as a version of another sandbox.
fn began_as_version<D: Driver + 'static>(core: &Core<D>, sandbox: SandboxId, disk: Disk) -> bool {
    let kept = (core.row(&sandbox)).and_then(|entry| section_of(&entry.record).ok().flatten());
    kept.is_some_and(|kept| match disk {
        Disk::Root => kept.root_origin.is_some(),
        Disk::Data => kept.data.is_some_and(|disk| disk.origin.is_some()),
    })
}

impl<D: Driver + 'static> Core<D> {
    /// The store that has `version`: its sandbox's, which may have no living row any more.
    pub(crate) fn store_of_version(&self, version: DiskVersionId) -> Result<Shared> {
        self.store_of(version.sandbox())?
            .ok_or_else(|| not_found(version))
    }

    /// The store of `sandbox`, which may have no living row any more: none where it has none.
    pub(crate) fn store_of(&self, sandbox: SandboxId) -> Result<Option<Shared>> {
        let policy = match self.row_any(&sandbox)? {
            Some(entry) => section_of(&entry.record)?.map(|kept| {
                let root = crate::engine::disk_mib_of(&entry.record).saturating_mul(1 << 20);
                policy_of(&kept, root)
            }),
            None => None,
        };
        let now = u64::try_from(self.now_ms()).unwrap_or(0);
        self.stores
            .get(sandbox, now, || match self.store_root(sandbox) {
                Some(root) => self.open_store(root, sandbox, policy.unwrap_or_default(), false),
                None => Ok(None),
            })
            .map_err(|error| store_error("open the store", error))
    }

    /// Whether what `record` says of its upload may be changed now. While a commit of it has no
    /// answer nobody knows what the control store has: a delete would see its record come back,
    /// and a change would be told to the tenant and not be in it.
    fn check_no_commit_is_out(&self, store: &VersionStore, record: &VersionRecord) -> Result<()> {
        if store.commit_is_out(record.id) {
            return Err(busy(format!(
                "disk version {} is being recorded as durable: send the same call again",
                record.id
            )));
        }
        Ok(())
    }

    /// Whether a commit that the process before this one sent may still be applied: which
    /// versions those are went with that process.
    fn commits_of_before(&self) -> bool {
        let valid = i64::try_from(crate::versions::turn::COMMIT_VALID.as_millis());
        self.now_ms().saturating_sub(self.began_ms) < valid.unwrap_or(i64::MAX)
    }

    /// The store of a version that a start of `sandbox` may begin a data disk of `size_bytes`
    /// as. Another tenant's version, one that ended, and one of a sandbox that ended are not
    /// here; another size is refused with the right one.
    pub(crate) fn origin_store(
        &self,
        sandbox: SandboxId,
        version: DiskVersionId,
        size_bytes: u64,
    ) -> Result<Shared> {
        // By the tenant in the ID, before the store of that sandbox is opened.
        if version.sandbox().tenant() != sandbox.tenant() || self.row(&version.sandbox()).is_none()
        {
            return Err(not_found(version));
        }
        let store = self.store_of_version(version)?;
        let now = u64::try_from(self.now_ms()).unwrap_or(0);
        let cut_bytes = {
            let store = store.lock();
            store
                .version(version)
                .filter(|record| record.expires_at_ms.is_none_or(|at| at > now))
                .and_then(|record| record.cuts.get(&Disk::Data))
                .map(|cut| cut.size_bytes)
        };
        match cut_bytes {
            None => Err(not_found(version)),
            Some(bytes) if bytes != size_bytes => Err(another_size(version, bytes)),
            Some(_) => Ok(store),
        }
    }

    /// The store of a version whose root a start of `sandbox` may begin as: the version must
    /// hold a root, and the rest is of its store, as for a data disk.
    fn root_origin_store(&self, sandbox: SandboxId, version: DiskVersionId) -> Result<Shared> {
        if version.sandbox().tenant() != sandbox.tenant() || self.row(&version.sandbox()).is_none()
        {
            return Err(not_found(version));
        }
        let store = self.store_of_version(version)?;
        let now = u64::try_from(self.now_ms()).unwrap_or(0);
        let has_root = {
            let store = store.lock();
            store
                .version(version)
                .filter(|record| record.expires_at_ms.is_none_or(|at| at > now))
                .map(|record| record.cuts.contains_key(&Disk::Root))
        };
        match has_root {
            None => Err(not_found(version)),
            Some(false) => Err(EngineError::invalid(format!(
                "disk version {version} holds no root: a root begins as a version of a root"
            ))),
            Some(true) => Ok(store),
        }
    }

    /// Checks the version that the root of a boot of `template` begins as, before the sandbox
    /// has a row. The version is what its guest wrote over the images of its own template: over
    /// the images of another one it is a broken file system, and nothing later tells the two
    /// apart, since templates whose root is empty at first share one base.
    pub(crate) fn check_root_origin(
        &self,
        sandbox: SandboxId,
        version: DiskVersionId,
        template: &ResolvedTemplate,
    ) -> Result<()> {
        self.root_origin_store(sandbox, version)?;
        let source = self
            .row(&version.sandbox())
            .ok_or_else(|| not_found(version))?;
        if booted_from(&source.record, template) {
            return Ok(());
        }
        Err(EngineError::invalid(format!(
            "disk version {version} is of a root of another template, or of another version of \
             it: a root begins as a version of a root of the same one"
        )))
    }

    /// Checks the version that the data disk of a boot of the template `reference` begins as,
    /// before the sandbox has a row; `root_from` is the version its root begins as.
    pub(crate) fn check_data_origin(
        &self,
        sandbox: SandboxId,
        wanted: Wanted<'_>,
        reference: &str,
        root_from: Option<DiskVersionId>,
    ) -> Result<()> {
        let tied = self.tied_root(reference, root_from)?;
        match self.data_origin(sandbox, wanted, tied)? {
            DataOrigin::Store(_) | DataOrigin::Import(_) => Ok(()),
            DataOrigin::Lacks(_) => Err(on_its_way(wanted.version)),
        }
    }

    /// Holds the version that the data disk of the row begins as, for the start `operation` of
    /// the template `reference`, whose disk has the base `base` of its own: none where it begins
    /// fresh. From here until [`HeldOrigin::done`] nothing takes a file of the version away. A
    /// base that was made again since the version was cut is refused: the version reads another
    /// one.
    pub(crate) fn hold_origin(
        &self,
        sandbox: SandboxId,
        kept: Option<&DiskVersionsSection>,
        reference: &str,
        base: Option<&Path>,
        operation: OperationId,
    ) -> Result<Option<HeldOrigin>> {
        let Some(disk) = kept.and_then(|kept| kept.data.as_ref()) else {
            return Ok(None);
        };
        let Some(version) = disk.origin else {
            return Ok(None);
        };
        let wanted = Wanted {
            version,
            size_bytes: disk.size_bytes,
            document: disk.origin_document.as_deref(),
        };
        let tied = self.tied_root(reference, kept.and_then(|kept| kept.root_origin))?;
        let key = match self.data_origin(sandbox, wanted, tied)? {
            DataOrigin::Store(store) => {
                let (under, dir) = {
                    let store = store.lock();
                    let under = store.base_of(Disk::Data).cloned();
                    (under, store.dir().path().to_path_buf())
                };
                let under = base_under(self, under.as_ref(), disk.size_bytes, &dir)?;
                let base = under.as_deref().or(base);
                let held = self.hold_cut(store, version, Disk::Data, base, operation)?;
                return Ok(Some(HeldOrigin {
                    base: under,
                    ..held
                }));
            }
            DataOrigin::Import(key) => key,
            DataOrigin::Lacks(_) => return Err(on_its_way(version)),
        };
        let now = u64::try_from(self.now_ms()).unwrap_or(0);
        let root = (self.shards.roots())
            .find(|root| root.path() == key.root)
            .ok_or_else(|| on_its_way(version))?;
        let held = (self.imports)
            .hold(&key, root, &operation.to_string(), now)
            .map_err(|error| store_error("hold an import for a start", error))?
            .ok_or_else(|| on_its_way(version))?;
        let holes = Some(BaseIdentity::Holes {
            bytes: disk.size_bytes,
        });
        match base_under(self, holes.as_ref(), disk.size_bytes, held.hold.dir()) {
            Ok(base) => Ok(Some(HeldOrigin { held, base })),
            Err(error) => {
                let _ = held.release();
                Err(error)
            }
        }
    }

    /// Holds the version that the root of the row begins as, for the start `operation`, whose
    /// root is that of `spec`, a VM of the template `reference`: none where it begins as the
    /// template's image alone.
    pub(crate) fn hold_root_origin(
        &self,
        sandbox: SandboxId,
        kept: Option<&DiskVersionsSection>,
        reference: &str,
        spec: &VmSpec,
        operation: OperationId,
    ) -> Result<Option<HeldOrigin>> {
        let Some(version) = kept.and_then(|kept| kept.root_origin) else {
            return Ok(None);
        };
        let store = self.root_origin_store(sandbox, version)?;
        let size_bytes = VmDescription::new(spec.clone())
            .map_err(|error| EngineError::invalid(error.to_string()))?
            .layout()
            .drive(DriveRole::TemplateDisk)
            .map(|slot| slot.size_bytes);
        let beside = store.lock().dir().path().to_path_buf();
        let base = match size_bytes {
            Some(size_bytes) => self
                .assembly
                .root_base(reference, size_bytes, &beside)
                .map_err(|error| {
                    Self::subsystem("start assembly", "name the template's base", error)
                })?,
            None => None,
        };
        self.hold_cut(store, version, Disk::Root, base.as_deref(), operation)
            .map(Some)
    }

    /// Holds the cut of `disk` in `version`, whose disk stands on the base `base`. From here
    /// until [`HeldOrigin::done`] nothing takes a file of the version away. A base that was
    /// made again since the version was cut is refused: the version reads another one.
    fn hold_cut(
        &self,
        store: Shared,
        version: DiskVersionId,
        disk: Disk,
        base: Option<&Path>,
        operation: OperationId,
    ) -> Result<HeldOrigin> {
        let base = base.ok_or_else(|| {
            EngineError::invalid(format!(
                "the {} disk begins as a version, and the VM's description has no such disk",
                disk.name()
            ))
        })?;
        let base = base_identity(base).map_err(|source| EngineError::Chain {
            what: format!("name the base of the {} disk", disk.name()),
            source,
            location: snafu::location!(),
        })?;
        let now = u64::try_from(self.now_ms()).unwrap_or(0);
        let mut held = {
            let store = store.lock();
            if store.base_of(disk).is_some_and(|ours| *ours != base) {
                return Err(conflict(format!(
                    "disk version {version} stands on a base of this node that was made again \
                     since: no disk begins as it here"
                )));
            }
            store
                .check_out(version, disk, &base, &operation.to_string(), now)
                .map_err(|error| store_error("hold a version for a start", error))?
        };
        if !held.indexed
            && let Err(error) = self.index_held(&store, version, &mut held)
        {
            let _ = held.release();
            return Err(store_error("build the index of a held version", error));
        }
        Ok(HeldOrigin { held, base: None })
    }

    /// Gives a held version the index that a VMM opens its chain by, and the store too, so that
    /// the next start finds it. One start at a time does it, and no take waits for one: the
    /// lock of the store is held for names alone.
    fn index_held(
        &self,
        store: &Shared,
        version: DiskVersionId,
        held: &mut crate::versions::CheckedOut,
    ) -> crate::versions::error::Result<()> {
        let builders = store.lock().index_builders();
        let _turn = builders.lock();
        // Another start of the version may have built it while this one waited.
        let dir = store.lock().dir().path().to_path_buf();
        let head = held.head.clone();
        if held.take_index(&dir, &head) {
            return Ok(());
        }
        // The writer of the disk that runs stands on the files of the newest version, and their
        // index is there already.
        let running = self.running_disk_of(version.sandbox(), held.disk);
        let taken = running.is_some_and(|running| {
            let chain = running.drive.chain();
            let head = chain.as_ref().ok().and_then(|chain| chain.head());
            head.is_some_and(|head| held.take_index(running.drive.vm().path(), &head.name))
        });
        if !taken {
            held.ensure_index()?;
        }
        if let Err(error) = store.lock().adopt_index(held) {
            tracing::debug!(%version, %error, "the index of a version stays out of its store; the next start makes one");
        }
        Ok(())
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// The takes that run, for the caller that bounds them before it enters.
    pub fn take_turns(&self) -> &TakeTurns {
        &self.core.take_turns
    }

    /// Records a version of the disks of a running sandbox while its guest runs on. The answer
    /// waits for no queue and no origin; the same key answers the same version for as long as
    /// the journal keeps it.
    pub fn take_disk_version(&self, sandbox: SandboxId, take: TakeVersion) -> Result<VersionView> {
        let at = Cell::new(VersionTakeAt::Request);
        self.take_in_steps(sandbox, take, &at).inspect_err(|_| {
            (METRICS.disk_version_takes_refused_total)
                .with(at.get())
                .inc();
        })
    }

    /// The take, with `at` the place where a refusal would come from.
    fn take_in_steps(
        &self,
        sandbox: SandboxId,
        take: TakeVersion,
        at: &Cell<VersionTakeAt>,
    ) -> Result<VersionView> {
        let core = &self.core;
        core.check_alive()?;
        let mutation = take.mutation;
        let operation = mutation.operation_id;
        if take.durable && take.root {
            // No sandbox could serve it, whatever disks it keeps.
            return Err(EngineError::invalid(agentrun_domain::ROOT_NEVER_DURABLE));
        }
        agentrun_domain::check_version_labels(&take.labels)
            .map_err(|error| EngineError::invalid(error.to_string()))?;
        let now = u64::try_from(core.now_ms()).unwrap_or(0);
        let expires_at_ms = take
            .expires_after_secs
            .map(|secs| agentrun_domain::version_expiry_ms(now, secs))
            .transpose()
            .map_err(|error| EngineError::invalid(error.to_string()))?;
        if let Some(entry) = core.operation(&sandbox, &operation)? {
            return replayed(&entry, &mutation);
        }
        let Some(_turn) = core.take_turns.enter(sandbox) else {
            return Err(busy(
                "another version of the sandbox is being taken: take this one again",
            ));
        };
        // Once more with the turn: the call that had it may have been this key's.
        if let Some(entry) = core.operation(&sandbox, &operation)? {
            return replayed(&entry, &mutation);
        }

        // With no lock: what the sandbox is, and the guest's part.
        let entry = live_row(core, sandbox)?;
        let Some(kept) = section_of(&entry.record)? else {
            return Err(conflict(format!(
                "sandbox {sandbox} keeps no disk versions: its create named none"
            )));
        };
        if entry.state == NodeState::Paused {
            return Err(conflict(format!(
                "sandbox {sandbox} is paused: a version is taken of a running sandbox"
            )));
        }
        crate::entry::check_accepts(core, &entry, crate::entry::Command::Snapshot)?;
        crate::entry::check_run(&entry, mutation.run)?;
        let Some(filed) = core.live.filed(&sandbox) else {
            return Err(EngineError::recovering(format!(
                "sandbox {sandbox}: the node does not hold its VM"
            )));
        };
        if take.root && !kept.root {
            return Err(conflict(format!(
                "sandbox {sandbox}: versions of the root disk were not asked for at its create"
            )));
        }
        // The root is in the version where the call asks for it, and where the sandbox keeps
        // versions of its root alone.
        let roots = take.root || (kept.root && kept.data.is_none());
        let data = kept.data.as_ref();
        if !roots && data.is_none() {
            return Err(conflict(format!(
                "sandbox {sandbox} keeps versions of its root alone: ask for the root"
            )));
        }
        if take.durable && roots {
            return Err(root_is_never_durable());
        }
        if take.durable && !core.version_cell.available() {
            return Err(no_origin());
        }
        // The root is written back and cut first, and the data disk after it.
        let mut disks: Vec<(Disk, RunningDisk)> = Vec::with_capacity(2);
        for disk in [Disk::Root]
            .into_iter()
            .filter(|_| roots)
            .chain([Disk::Data].into_iter().filter(|_| data.is_some()))
        {
            let Some(running) = core.running_disk_of(sandbox, disk) else {
                return Err(EngineError::recovering(format!(
                    "sandbox {sandbox}: the node cannot name the drive of its {} disk",
                    disk.name()
                )));
            };
            disks.push((disk, running));
        }
        let root = core.root_of_path(&disks[0].1.dir).clone();
        let Some(store) = core.version_store(&entry, &kept, Some(&root))? else {
            return Err(EngineError::ambiguous("a version store that was not made"));
        };
        at.set(VersionTakeAt::Space);
        (store.lock().check_room()).map_err(|error| store_error("check its space", error))?;
        at.set(VersionTakeAt::Chain);
        for (disk, running) in &disks {
            self.check_chain(sandbox, *disk, running, &store)?;
        }
        at.set(VersionTakeAt::Guest);
        let Some(target) = core.target(&entry, filed.0, filed.1) else {
            return Err(EngineError::invalid("a running row names no execution"));
        };
        // Every file system of the version is written back while the guest runs, before the
        // one stop that the cuts hold.
        let wrote = Instant::now();
        for (disk, _) in &disks {
            let name = match disk {
                Disk::Root => None,
                Disk::Data => Some(data.map_or("", |data| data.mount.as_str())),
            };
            core.guest
                .write_back_block(
                    &target,
                    &format!("{operation}-{}", disk.name()),
                    name,
                    wrote + WRITE_BACK_BOUND,
                )
                .map_err(|error| guest_refusal(name.unwrap_or("root"), &error))?;
        }
        let write_back = wrote.elapsed();
        took(VersionTakeStep::WriteBack, write_back);
        at.set(VersionTakeAt::Sandbox);

        // Under the sandbox's lock: the same VM still, the row, the cut, the record, the row.
        let locked = Instant::now();
        let lock = core.lock(sandbox, Access::Mutate)?;
        let entry = live_row(core, sandbox)?;
        if entry.state != NodeState::Running || core.live.filed(&sandbox) != Some(filed) {
            return Err(conflict(format!(
                "sandbox {sandbox} was paused or started again while its guest wrote the disk \
                 back: take the version again"
            )));
        }
        if core.has_open_operation(sandbox)? {
            return Err(busy(format!(
                "an operation of sandbox {sandbox} is not settled: take the version again"
            )));
        }
        at.set(VersionTakeAt::Node);
        core.admit_capture_disk("a disk version", sandbox, filed.1)?;
        let id = DiskVersionId::new(sandbox, Uuid::now_v7());
        let request = OperationRequest::DiskVersion { version: Some(id) };
        let draft = begin(operation, sandbox, &request, Some(mutation.digest))?;
        let begun = core.journal(WriterUse::Step, &draft, None)?;
        if begun.is_replay() {
            return replayed(begun.entry(), &mutation);
        }
        let journaled = locked.elapsed();
        took(VersionTakeStep::Journal, journaled);
        at.set(VersionTakeAt::Cut);
        crate::kp::kp_dv1(&operation);
        let recorded = self.cut_and_record(
            sandbox,
            operation,
            id,
            &disks,
            &store,
            &take,
            expires_at_ms,
            at,
        );
        let record = match recorded {
            Ok(record) => record,
            Err(error) => {
                core.drop_operation(sandbox, &operation);
                return Err(error);
            }
        };
        crate::kp::kp_dv3(&operation);
        let view = VersionView::of(&record);
        let answer = serde_json::to_value(&view)
            .map_err(|error| EngineError::ambiguous(format!("a version's answer: {error}")))?;
        let done = applied(&draft, Some(answer), core.now_ms());
        // The version stands whatever this write answers: the same key finds its row open, and
        // the next start closes it with the version.
        core.commit(&operation, WriterUse::Step, sandbox, None, &[done], None)?;
        let held = locked.elapsed();
        drop(lock);
        took(VersionTakeStep::Lock, held);
        tracing::info!(
            %sandbox,
            version = %id,
            sequence = record.sequence,
            write_back_ms = write_back.as_millis() as u64,
            journal_ms = journaled.as_millis() as u64,
            lock_ms = held.as_millis() as u64,
            "a disk version is recorded"
        );
        METRICS.disk_versions_taken_total.inc();
        // The index of the VM's own chain, and then the compaction, whose fold changes the
        // numbers in that index. A failure only warns: the next cut makes it.
        crate::entry::publish_template::index_cut(core, sandbox, operation);
        self.queue_compaction(sandbox);
        if take.durable {
            self.queue_upload(sandbox);
        }
        Ok(view)
    }

    /// Refuses a take where the chain of the running disk has no room for one more file, before
    /// the guest is asked for anything: the driver would refuse it after the guest's part.
    fn check_chain(
        &self,
        sandbox: SandboxId,
        disk: Disk,
        running: &RunningDisk,
        store: &Shared,
    ) -> Result<()> {
        // A chain that cannot be read here is one whose names a fold exchanges just now: the
        // driver looks again under the sandbox's lock.
        let full = |chain: &DiskChain| {
            let room = chain.check_room_for_cut();
            matches!(room, Err(agentrun_chains::ChainError::ChainFull { .. }))
        };
        if !running.drive.chain().is_ok_and(|chain| full(&chain)) {
            return Ok(());
        }
        // Whatever holds the folds back, a turn of the compaction finds it.
        self.queue_compaction(sandbox);
        let files = {
            let store = store.lock();
            let chain = store.head(disk).map(|head| {
                DiskChain::from_head(store.dir().path(), head).map(|chain| chain.sealed().len())
            });
            chain.and_then(|files| files.ok()).unwrap_or(0)
        };
        if files > agentrun_chains::versions::MOST_FILES {
            return Err(busy(format!(
                "the versions of the {} disk are being folded: take the version again",
                disk.name()
            )));
        }
        Err(conflict(format!(
            "the {} disk of the running guest has as many files as it can: a pause and a resume \
             make room",
            disk.name()
        )))
    }

    /// Steps 12 and 13 of a take, under the sandbox's lock: the cuts of its disks, of one
    /// moment where there are two, and the record.
    #[allow(clippy::too_many_arguments)]
    fn cut_and_record(
        &self,
        sandbox: SandboxId,
        operation: OperationId,
        id: DiskVersionId,
        disks: &[(Disk, RunningDisk)],
        store: &Shared,
        take: &TakeVersion,
        expires_at_ms: Option<u64>,
        at: &Cell<VersionTakeAt>,
    ) -> Result<VersionRecord> {
        let core = &self.core;
        let cuts: Vec<DiskCutRequest> = disks
            .iter()
            .map(|(_, disk)| DiskCutRequest {
                drive: disk.index,
                // The name is of the version's ID, which is never given twice.
                sealed: agentrun_chains::names::sealed_name(
                    &format!("dv-{}", id.uuid()),
                    u32::try_from(disk.index).unwrap_or(u32::MAX),
                    None,
                ),
            })
            .collect();
        let began = Instant::now();
        let generation = core.live.filed(&sandbox).map(|(_, generation)| generation);
        let cut: Vec<DiskCut> = core
            .live
            .with(&sandbox, |live| {
                core.driver.cut_disks(operation, &live.vm, &cuts)
            })
            .ok_or_else(|| {
                EngineError::recovering(format!("sandbox {sandbox}: the node does not hold its VM"))
            })?
            .map_err(|source| EngineError::Driver {
                operation: "cut the disks of a version",
                source,
                location: snafu::location!(),
            })
            .inspect_err(|error| {
                // Two disks are cut in one stop of the vCPUs: nobody can say that a guest runs
                // whose cut ended in an unknown way.
                if let (EngineError::Driver { source, .. }, Some(generation)) = (error, generation)
                    && cuts.len() > 1
                    && source.disposition() != Disposition::NotApplied
                {
                    core.stopped_guests.note(sandbox, generation);
                }
                // A take leaves no failed operation behind: this line alone says why.
                tracing::warn!(%sandbox, %operation, ?error, "the disks of a version were not cut");
            })?;
        took(VersionTakeStep::Cut, began.elapsed());
        at.set(VersionTakeAt::Record);
        crate::kp::kp_dv2(&operation);
        let began = Instant::now();
        if cut.len() != disks.len() {
            return Err(EngineError::ambiguous(
                "a cut that answered another number of disks",
            ));
        }
        // What the cuts left, so that a record that fails leaves the chains as the next cut
        // finds them.
        let mut heads: Vec<(Disk, String)> = Vec::with_capacity(cut.len());
        let mut taken: BTreeMap<Disk, TakeCut<'_>> = BTreeMap::new();
        let mut bases: Vec<(Disk, Option<std::path::PathBuf>)> = Vec::with_capacity(cut.len());
        for ((disk, _), cut) in disks.iter().zip(&cut) {
            let head = (cut.sealed.as_path().file_name())
                .map(|name| name.to_string_lossy().into_owned())
                .ok_or_else(|| EngineError::ambiguous("a cut that names no sealed file"))?;
            heads.push((*disk, head));
            bases.push((
                *disk,
                match &cut.base {
                    CutBase::File(path) => Some(path.as_path().to_path_buf()),
                    CutBase::Device(_) => None,
                },
            ));
        }
        let note_cuts = || {
            let mut store = store.lock();
            for (disk, head) in &heads {
                store.note_cut(*disk, head);
            }
        };
        let recorded = (|| {
            for (((disk, running), cut), (_, base_file)) in disks.iter().zip(&cut).zip(&bases) {
                let head = (heads.iter())
                    .find(|(named, _)| named == disk)
                    .map(|(_, head)| head.as_str())
                    .ok_or_else(|| EngineError::ambiguous("a cut without its sealed name"))?;
                let Some(base_file) = base_file.as_deref() else {
                    return Err(conflict(format!(
                        "a {} disk over a device keeps no versions",
                        disk.name()
                    )));
                };
                let base = base_identity(base_file).map_err(|source| EngineError::Chain {
                    what: format!("name the base of the {} disk", disk.name()),
                    source,
                    location: snafu::location!(),
                })?;
                taken.insert(
                    *disk,
                    TakeCut {
                        dir: &running.dir,
                        head,
                        size_bytes: cut.size_bytes,
                        base,
                        base_file: Some(base_file),
                        readers: 0,
                        began_as_version: began_as_version(core, sandbox, *disk),
                    },
                );
            }
            let now = u64::try_from(core.now_ms()).unwrap_or(0);
            (store.lock())
                .take(&Take {
                    id,
                    cuts: taken,
                    source: VersionSource::Call,
                    labels: take.labels.clone(),
                    keep: take.keep,
                    expires_at_ms,
                    durable: take.durable,
                    now_ms: now,
                })
                .map_err(|error| store_error("record a version", error))
        })();
        if recorded.is_err() {
            // The cuts stand and lose nothing: the next version is cut over them.
            note_cuts();
        } else {
            took(VersionTakeStep::Record, began.elapsed());
            let sealed = cut.iter().map(|cut| allocated(cut.sealed.as_path())).sum();
            METRICS.disk_version_sealed_bytes_total.add(sealed);
        }
        recorded
    }

    /// One page of the versions of a sandbox, oldest first, after the version of the sequence
    /// number `cursor`, which need not exist any more. It works while the sandbox is paused.
    pub fn disk_versions(
        &self,
        sandbox: SandboxId,
        cursor: Option<u64>,
        limit: u32,
    ) -> Result<VersionPage> {
        let core = &self.core;
        core.check_alive()?;
        let entry = live_row(core, sandbox)?;
        self.page(&entry, cursor, limit)
    }

    fn page(&self, entry: &SandboxEntry, cursor: Option<u64>, limit: u32) -> Result<VersionPage> {
        let core = &self.core;
        let kept = section_of(&entry.record)?;
        let rules = kept.as_ref().map(|kept| kept.rules).unwrap_or_default();
        let empty = VersionPage {
            versions: Vec::new(),
            next_cursor: None,
            rules,
            versions_bytes: 0,
            layers: 0,
        };
        let Some(kept) = kept else {
            return Ok(empty);
        };
        let Some(store) = core.version_store(entry, &kept, None)? else {
            return Ok(empty);
        };
        let now = u64::try_from(core.now_ms()).unwrap_or(0);
        let limit = usize::try_from(limit.max(1)).unwrap_or(usize::MAX);
        // Without it the disk's own content would count as its versions'.
        learn_present(&store).map_err(|error| store_error("read its present content", error))?;
        let store = store.lock();
        let mut after = (store.versions().iter())
            .filter(|version| cursor.is_none_or(|cursor| version.sequence > cursor))
            // From its end time on a version is not there.
            .filter(|version| version.expires_at_ms.is_none_or(|end| end > now));
        let versions: Vec<VersionView> = after.by_ref().take(limit).map(VersionView::of).collect();
        let next_cursor = (after.next())
            .and(versions.last())
            .map(|version| version.sequence);
        let newest = |disk| store.chain(disk).ok().flatten();
        let layers = (newest(Disk::Data).or_else(|| newest(Disk::Root))).map_or(0, |chain| {
            u32::try_from(chain.files.len()).unwrap_or(u32::MAX)
        });
        Ok(VersionPage {
            versions,
            next_cursor,
            rules,
            versions_bytes: store.space().of_versions(),
            layers,
        })
    }

    /// Replaces the rules of a running or paused sandbox whole: a rule that is left out is
    /// gone. The new space is admitted with the node as a create's is, before the answer;
    /// `bound_bytes` is the most that the disks and their versions may take together. Answers
    /// the first page of the list. What the new rules hold no more goes after the answer.
    pub fn set_disk_version_rules(
        &self,
        sandbox: SandboxId,
        mutation: Mutation,
        rules: VersionRules,
        bound_bytes: Option<u64>,
    ) -> Result<VersionPage> {
        let core = &self.core;
        core.check_alive()?;
        rules
            .check()
            .map_err(|error| EngineError::invalid(error.to_string()))?;
        let lock = core.lock(sandbox, Access::Mutate)?;
        if let Some(entry) = core.operation(&sandbox, &mutation.operation_id)? {
            return replayed(&entry, &mutation);
        }
        let entry = live_row(core, sandbox)?;
        if !matches!(entry.state, NodeState::Running | NodeState::Paused) {
            return Err(EngineError::conflict(
                sandbox,
                entry.state,
                "new rules of its disk versions",
            ));
        }
        let Some(mut kept) = section_of(&entry.record)? else {
            return Err(conflict(format!(
                "sandbox {sandbox} keeps no disk versions: its create named none"
            )));
        };
        let disk_mib = crate::engine::disk_mib_of(&entry.record);
        let disks = kept.disks_bytes(disk_mib.saturating_mul(1 << 20));
        let before = kept.rules.space_bytes(disks);
        let space = rules.space_bytes(disks);
        if bound_bytes.is_some_and(|bound| disks.saturating_add(space) > bound) {
            return Err(EngineError::invalid(format!(
                "max_bytes of {space} beside disks of {disks} bytes is above what the \
                 deployment lets a sandbox take"
            )));
        }
        kept.rules = rules;
        let mut draft = entry.to_draft();
        draft.updated_at_ms = core.now_ms();
        draft.record.disk_versions = section(&kept)?;
        // The charge beside the root moves by what the space moves.
        let beside = crate::engine::scratch_mib_of(&entry.record)
            .saturating_sub(before.div_ceil(1 << 20))
            .saturating_add(space.div_ceil(1 << 20));
        draft.record.rootfs = section(&RootfsSection {
            disk_mib,
            scratch_mib: beside,
        })?;
        let request = OperationRequest::DiskVersion { version: None };
        let operation = begin(
            mutation.operation_id,
            sandbox,
            &request,
            Some(mutation.digest),
        )?;
        // The answer is the first page as the new rules leave it once they are in force: the
        // versions that they hold no more go after it.
        let mut page = self.page(&entry, None, agentrun_domain::VERSION_PAGE_DEFAULT)?;
        page.rules = rules;
        let answer = serde_json::to_value(&page)
            .map_err(|error| EngineError::ambiguous(format!("a page's answer: {error}")))?;
        let done = applied(&operation, Some(answer), core.now_ms());
        let written = if space > before {
            core.commit_admitted(&mutation.operation_id, WriterUse::Step, draft, &[done])?
                .map_err(|refused| {
                    busy(format!(
                        "the node has no room for the larger space: {refused}"
                    ))
                })?
        } else {
            core.commit(
                &mutation.operation_id,
                WriterUse::Step,
                sandbox,
                Some(draft),
                &[done],
                None,
            )?
            .ok_or_else(|| EngineError::ambiguous("new rules wrote no row"))?
        };
        if let Some(store) = core.stores.opened(sandbox) {
            store
                .lock()
                .set_policy(policy_of(&kept, disk_mib.saturating_mul(1 << 20)));
        }
        drop(written);
        drop(lock);
        self.queue_compaction(sandbox);
        Ok(page)
    }

    /// Changes labels, the mark to keep or the end time of a version. A version outlives the
    /// run that it was taken in, so the call names no run.
    pub fn amend_disk_version(
        &self,
        sandbox: SandboxId,
        version: DiskVersionId,
        amend: AmendVersion,
    ) -> Result<VersionView> {
        let core = &self.core;
        core.check_alive()?;
        let mutation = amend.mutation;
        if version.sandbox() != sandbox {
            return Err(not_found(version));
        }
        agentrun_domain::check_version_labels(&amend.labels)
            .map_err(|error| EngineError::invalid(error.to_string()))?;
        if amend.durable == Some(false) {
            return Err(EngineError::invalid(
                "durable: false: a durable version ends by a delete or by a time",
            ));
        }
        let _lock = core.lock(sandbox, Access::Mutate)?;
        if let Some(entry) = core.operation(&sandbox, &mutation.operation_id)? {
            return replayed(&entry, &mutation);
        }
        let store = self.store_of_version(version)?;
        // The time is read under the lock, for the call that came just before the end.
        let now = u64::try_from(core.now_ms()).unwrap_or(0);
        let expires = match amend.expires_after_secs {
            None => None,
            Some(0) => Some(None),
            Some(secs) => Some(Some(
                agentrun_domain::version_expiry_ms(now, secs)
                    .map_err(|error| EngineError::invalid(error.to_string()))?,
            )),
        };
        let record = {
            let mut store = store.lock();
            let live = (store.version(version))
                .filter(|record| record.expires_at_ms.is_none_or(|end| end > now))
                .ok_or_else(|| not_found(version))?;
            core.check_no_commit_is_out(&store, live)?;
            if expires.is_some() && live.uploading() && core.commits_of_before() {
                return Err(busy(format!(
                    "disk version {version} may be recorded as durable by a call that this node \
                     sent before it started again: send the same call again in some minutes"
                )));
            }
            if amend.durable == Some(true) && live.cuts.contains_key(&Disk::Root) {
                return Err(root_is_never_durable());
            }
            if amend.durable == Some(true) && !core.version_cell.available() {
                return Err(no_origin());
            }
            let mut labels = live.labels.clone();
            labels.extend(amend.labels.clone());
            agentrun_domain::check_version_labels(&labels)
                .map_err(|error| EngineError::invalid(error.to_string()))?;
            store
                .amend(version, |record| {
                    record.amendments += 1;
                    record.labels = labels;
                    if let Some(keep) = amend.keep {
                        record.keep = keep;
                    }
                    if let Some(expires) = expires {
                        record.expires_at_ms = expires;
                    }
                    if amend.durable == Some(true)
                        && matches!(record.durability, Durability::Local {})
                    {
                        record.durability = Durability::UPLOADING;
                        record.upload_refused = None;
                    }
                })
                .map_err(|error| store_error("amend a version", error))?
        };
        let view = VersionView::of(&record);
        self.journal_applied(sandbox, &mutation, Some(version), &view)?;
        if amend.keep == Some(false) {
            self.queue_compaction(sandbox);
        }
        if record.uploading() {
            self.queue_upload(sandbox);
        }
        Ok(view)
    }

    /// Drops a version whatever holds it, the mark to keep too. Answers it as it was last.
    /// Sandboxes that started from it are not touched.
    pub fn delete_disk_version(
        &self,
        sandbox: SandboxId,
        version: DiskVersionId,
        mutation: Mutation,
    ) -> Result<VersionView> {
        let core = &self.core;
        core.check_alive()?;
        if version.sandbox() != sandbox {
            return Err(not_found(version));
        }
        let _lock = core.lock(sandbox, Access::Mutate)?;
        if let Some(entry) = core.operation(&sandbox, &mutation.operation_id)? {
            return replayed(&entry, &mutation);
        }
        let store = self.store_of_version(version)?;
        let now = u64::try_from(core.now_ms()).unwrap_or(0);
        let (record, gone) = {
            let mut store = store.lock();
            let live = (store.version(version))
                .filter(|record| record.expires_at_ms.is_none_or(|end| end > now))
                .ok_or_else(|| not_found(version))?;
            core.check_no_commit_is_out(&store, live)?;
            let record = store
                .end_version(version, now)
                .map_err(|error| store_error("delete a version", error))?;
            (record, store.drain_gone())
        };
        unlink(gone);
        if record.uploading() {
            self.stop_upload(version);
        }
        let view = VersionView::of(&record);
        self.journal_applied(sandbox, &mutation, Some(version), &view)?;
        crate::metrics::METRICS
            .disk_versions_dropped_total
            .with(crate::metrics::VersionDropLabel::Deleted)
            .inc();
        self.queue_compaction(sandbox);
        Ok(view)
    }

    fn store_of_version(&self, version: DiskVersionId) -> Result<Shared> {
        self.core.store_of_version(version)
    }

    /// Journals a call that is applied already, with its answer, in one write.
    fn journal_applied<T: Serialize>(
        &self,
        sandbox: SandboxId,
        mutation: &Mutation,
        version: Option<DiskVersionId>,
        answer: &T,
    ) -> Result<()> {
        let core = &self.core;
        let request = OperationRequest::DiskVersion { version };
        let operation = begin(
            mutation.operation_id,
            sandbox,
            &request,
            Some(mutation.digest),
        )?;
        let answer = serde_json::to_value(answer)
            .map_err(|error| EngineError::ambiguous(format!("an answer: {error}")))?;
        let done = applied(&operation, Some(answer), core.now_ms());
        core.commit(
            &mutation.operation_id,
            WriterUse::Step,
            sandbox,
            None,
            &[done],
            None,
        )
        .map(drop)
    }

    /// An event of the store of `sandbox`: it waits for a compaction, and the thread that works
    /// the queue is started where none runs.
    pub(crate) fn queue_compaction(&self, sandbox: SandboxId) {
        if !self.core.compactions.push(sandbox) {
            return;
        }
        let engine = self.clone();
        let spawned = std::thread::Builder::new()
            .name("version-compact".to_owned())
            .spawn(move || {
                lower_priority();
                engine.work_compactions();
            });
        if let Err(error) = spawned {
            tracing::warn!(%error, "no thread for the compactions of disk versions: they run here");
            self.work_compactions();
        }
    }

    fn work_compactions(&self) {
        while let Some(sandbox) = self.core.compactions.next() {
            let after = if self.core.alive.load(std::sync::atomic::Ordering::SeqCst) {
                self.compaction_turn(sandbox)
            } else {
                AfterTurn::Rests
            };
            self.core.compactions.done(sandbox, after);
        }
    }

    fn compaction_turn(&self, sandbox: SandboxId) -> AfterTurn {
        // A panic would leave the queue without its thread, and every store with it.
        let turned = catch_unwind(AssertUnwindSafe(|| self.compact_store_once(sandbox)));
        match turned {
            Ok(Ok(done)) if done.more => AfterTurn::Again,
            Ok(Ok(done)) if done.no_room => {
                tracing::info!(%sandbox, "the node has no room for a fold of disk versions: the next sweep asks again");
                AfterTurn::WaitsForRoom
            }
            Ok(Ok(_)) => AfterTurn::Rests,
            Ok(Err(error)) => {
                tracing::warn!(%sandbox, %error, "a compaction of disk versions failed; the next event of its store runs it again");
                AfterTurn::Rests
            }
            Err(_) => {
                tracing::error!(%sandbox, "a compaction of disk versions panicked; the next event of its store runs it again");
                AfterTurn::Rests
            }
        }
    }

    /// The whole compaction of the store of `sandbox`, turn by turn.
    #[cfg(test)]
    pub(crate) fn compact_store(&self, sandbox: SandboxId) -> Result<()> {
        while self.compact_store_once(sandbox)?.more {}
        Ok(())
    }

    /// One turn of the compaction of the store of `sandbox`, where it is open or its sandbox has
    /// a row.
    fn compact_store_once(&self, sandbox: SandboxId) -> Result<Compaction> {
        let core = &self.core;
        let store = match core.stores.opened(sandbox) {
            Some(store) => store,
            None => {
                // The store of one that ended is being removed: opened here it would stay in the map
                // with no directory.
                let row = core.row_any(&sandbox)?;
                let Some(entry) = row.filter(|entry| entry.state != NodeState::Ended) else {
                    return Ok(Compaction::default());
                };
                let Some(kept) = section_of(&entry.record)? else {
                    return Ok(Compaction::default());
                };
                match core.version_store(&entry, &kept, None)? {
                    Some(store) => store,
                    None => return Ok(Compaction::default()),
                }
            }
        };
        let placement = UnderVm { core, sandbox };
        let done = compact_turn(&store, &placement)
            .map_err(|error| store_error("compact the store", error))?;
        let metrics = &crate::metrics::METRICS;
        metrics
            .disk_versions_dropped_total
            .with(crate::metrics::VersionDropLabel::Rule)
            .add(u64::try_from(done.dropped_by_rules).unwrap_or(0));
        metrics
            .disk_versions_dropped_total
            .with(crate::metrics::VersionDropLabel::Space)
            .add(u64::try_from(done.dropped_for_room).unwrap_or(0));
        metrics
            .disk_version_folds_total
            .add(u64::try_from(done.folds.len()).unwrap_or(0));
        metrics.disk_version_folded_bytes_total.add(
            done.copied_blocks
                .saturating_mul(agentrun_cow::delta::BLOCK),
        );
        metrics
            .disk_version_given_back_bytes_total
            .add(done.given_back);
        if done.over && !done.more {
            tracing::warn!(%sandbox, "the disk versions of a sandbox are over their space with nothing left to drop: its next take is refused");
        }
        Ok(done)
    }

    /// The sweep of the versions: those past their end time go, whatever holds them; the store
    /// of a sandbox that has ended, or has no row, goes whole; the object of a store that no
    /// call used for a while leaves the memory. The first pass of a process opens every store,
    /// since nothing else comes back to one that no call names.
    pub(crate) fn sweep_disk_versions(&self) {
        let core = &self.core;
        let now = u64::try_from(core.now_ms()).unwrap_or(0);
        let first = !core
            .versions_swept
            .swap(true, std::sync::atomic::Ordering::SeqCst);
        let mut sandboxes: Vec<SandboxId> = Vec::new();
        for root in core.shards.roots() {
            let Ok(entries) =
                std::fs::read_dir(root.path().join(agentrun_chains::versions::VERSIONS_DIR))
            else {
                continue;
            };
            for entry in entries.flatten() {
                let name = entry.file_name();
                let Ok(sandbox) = name.to_string_lossy().parse::<SandboxId>() else {
                    continue;
                };
                sandboxes.push(sandbox);
            }
        }
        self.note_uploads(now);
        for sandbox in core.compactions.take_without_room() {
            self.queue_compaction(sandbox);
        }
        let (waiting, oldest) = core.compactions.waiting();
        let metrics = &crate::metrics::METRICS;
        (metrics.disk_version_compactions_waiting).set(i64::try_from(waiting).unwrap_or(i64::MAX));
        let age = oldest.map_or(0, |since| since.elapsed().as_secs());
        (metrics.disk_version_compaction_oldest_seconds)
            .set(i64::try_from(age).unwrap_or(i64::MAX));
        let mut replaced = 0;
        for sandbox in sandboxes {
            // A row that cannot be read keeps the directory: it never counts as ended.
            let Ok(row) = core.row_any(&sandbox) else {
                continue;
            };
            let ended = row
                .as_ref()
                .is_none_or(|entry| entry.state == NodeState::Ended);
            if ended {
                self.end_store(sandbox);
                continue;
            }
            let store = match core.stores.opened(sandbox) {
                Some(store) => Some(store),
                None if first => row.as_ref().and_then(|entry| {
                    let kept = section_of(&entry.record).ok()??;
                    core.version_store(entry, &kept, None).ok()?
                }),
                None => None,
            };
            let Some(store) = store else {
                continue;
            };
            if self.drop_expired(sandbox, &store, now) > 0 {
                self.queue_compaction(sandbox);
            }
            // Both disks of a VM have one directory.
            let running =
                (core.running_disk(sandbox)).or_else(|| core.running_disk_of(sandbox, Disk::Root));
            if let Some(running) = running {
                replaced += replaced_bytes(running.drive.vm());
            }
        }
        (metrics.disk_version_replaced_bytes).set(i64::try_from(replaced).unwrap_or(i64::MAX));
        // A store with a version that has an end stays open: only an open store is swept.
        let idle = now.saturating_sub(u64::try_from(IDLE_STORE.as_millis()).unwrap_or(u64::MAX));
        core.stores.close_unused(idle, |store| {
            (store.versions().iter())
                .any(|version| version.expires_at_ms.is_some() || version.uploading())
        });
        crate::metrics::METRICS
            .disk_version_stores
            .set(i64::try_from(core.stores.open_count()).unwrap_or(i64::MAX));
    }

    /// Drops the versions of `store` whose end time has passed, whatever holds them, and stops
    /// their uploads. Answers how many went.
    pub(crate) fn drop_expired(&self, sandbox: SandboxId, store: &Shared, now: u64) -> u64 {
        let mut uploads = Vec::new();
        let (dropped, gone) = {
            let mut store = store.lock();
            let due: Vec<(DiskVersionId, bool)> = (store.versions().iter())
                .filter(|version| version.expires_at_ms.is_some_and(|end| end <= now))
                .map(|version| (version.id, version.uploading()))
                .collect();
            let mut dropped = 0u64;
            for (id, uploading) in due {
                match store.end_version(id, now) {
                    Ok(_) => {
                        dropped += 1;
                        uploads.extend(uploading.then_some(id));
                    }
                    Err(error) => {
                        tracing::warn!(%sandbox, version = %id, %error, "a disk version past its end time was not dropped; the next sweep asks again");
                    }
                }
            }
            (dropped, store.drain_gone())
        };
        unlink(gone);
        for version in uploads {
            self.stop_upload(version);
        }
        crate::metrics::METRICS
            .disk_versions_dropped_total
            .with(crate::metrics::VersionDropLabel::Expired)
            .add(dropped);
        dropped
    }

    /// Removes the store of a sandbox that has ended: every version, then the directory. What
    /// waits for the origin still stays until it is safe or given up.
    pub(crate) fn end_store(&self, sandbox: SandboxId) {
        let Ok(lock) = self.core.lock(sandbox, Access::Mutate) else {
            return;
        };
        let staged = self.stage_store_end(sandbox);
        drop(lock);
        unlink(staged);
    }

    /// Takes the store of `sandbox`, which has ended, away under the sandbox's lock, which the
    /// caller holds, and answers the paths to remove with no lock held. Nothing goes where
    /// another call holds the store: the next sweep finds it again.
    pub(crate) fn stage_store_end(&self, sandbox: SandboxId) -> Vec<PathBuf> {
        if let Some(gone) = self.keep_waiting_versions(sandbox) {
            return gone;
        }
        let ended = self.stage_whole_end(sandbox);
        // Its files are gone, or go with the next sweep: nothing of them is charged any more.
        self.charge_left_store(sandbox, 0);
        ended.into_iter().collect()
    }

    fn stage_whole_end(&self, sandbox: SandboxId) -> Option<PathBuf> {
        let core = &self.core;
        let store = match core.stores.remove(sandbox) {
            Some(store) => Some(store),
            None if core.stores.opened(sandbox).is_some() => None,
            None => core.store_root(sandbox).and_then(|root| {
                VersionStore::open(root, sandbox, Policy::default(), false)
                    .ok()
                    .flatten()
            }),
        }?;
        let versions = store.versions().len();
        match store.end() {
            Ok(path) => {
                core.reports.changed(sandbox);
                crate::metrics::METRICS
                    .disk_versions_dropped_total
                    .with(crate::metrics::VersionDropLabel::Ended)
                    .add(u64::try_from(versions).unwrap_or(0));
                tracing::info!(%sandbox, versions, "the disk versions of an ended sandbox are gone");
                Some(path)
            }
            Err(error) => {
                tracing::warn!(%sandbox, %error, "the disk versions of an ended sandbox stay; the next sweep asks again");
                None
            }
        }
    }

    /// The directory of the store of `sandbox`, where it has one.
    pub(crate) fn store_dir(&self, sandbox: SandboxId) -> Option<PathBuf> {
        self.core.store_root(sandbox).map(|root| {
            root.path()
                .join(agentrun_chains::versions::VERSIONS_DIR)
                .join(sandbox.to_string())
        })
    }

    /// Runs every adopted guest again whose versions can hold two disks: a cut of two disks
    /// holds a stop of the vCPUs, and a process that died inside one left the guest stopped.
    /// It comes after the open rows are settled, so that a guest whose memory was being
    /// captured is not run again over its own checkpoint, and before the guests are asked
    /// anything. A guest that runs already is a success, and one that does not run again is
    /// left to the next start: its row says what it is.
    pub(crate) fn resume_stopped_cuts(&self) -> usize {
        self.resume_stopped_cuts_of(None)
    }

    /// [`Engine::resume_stopped_cuts`] of `only`, whose lock the caller holds, or of every
    /// sandbox.
    pub(crate) fn resume_stopped_cuts_of(&self, only: Option<SandboxId>) -> usize {
        let core = &self.core;
        let mut resumed = 0;
        for (sandbox, _, _) in core.live.sandboxes() {
            if only.is_some_and(|only| only != sandbox) {
                continue;
            }
            let Some(entry) = core.row(&sandbox) else {
                continue;
            };
            let Ok(Some(kept)) = section_of(&entry.record) else {
                continue;
            };
            // One disk needs no stop: the VMM seals it between two requests of the guest.
            if !(kept.root && kept.data.is_some()) || entry.state != NodeState::Running {
                continue;
            }
            if core.has_open_operation(sandbox).unwrap_or(true) {
                continue;
            }
            let operation = OperationId::new_create();
            let answered = core
                .live
                .with(&sandbox, |live| core.driver.unsuspend(operation, &live.vm));
            match answered {
                None => continue,
                Some(Ok(())) => resumed += 1,
                Some(Err(error)) => {
                    tracing::warn!(%sandbox, %error, "a guest that a cut of two disks left stopped did not run again; the next start asks once more");
                }
            }
        }
        resumed
    }

    /// Settles the open row of a disk version that a dead process left, by one question: the
    /// store has the version of the row, and the row is closed with it; it has not, and the row
    /// is removed, so that the same key starts a new attempt with a new ID.
    pub(crate) fn settle_version_row(&self, open: &OperationEntry) -> Result<()> {
        let core = &self.core;
        let sandbox = open.record.sandbox_id;
        let version = match OperationRequest::of(open) {
            Ok(OperationRequest::DiskVersion { version }) => version,
            _ => None,
        };
        let recorded = match version {
            Some(version) => match self.store_of_version(version) {
                Ok(store) => store.lock().version(version).map(VersionView::of),
                Err(EngineError::DiskVersions {
                    code: InternalCode::DiskVersionNotFound,
                    ..
                }) => None,
                Err(error) => return Err(error),
            },
            None => None,
        };
        match recorded {
            Some(view) => {
                let answer = serde_json::to_value(&view).map_err(|error| {
                    EngineError::ambiguous(format!("a version's answer: {error}"))
                })?;
                let done = applied(&open.to_draft(), Some(answer), core.now_ms());
                core.commit(
                    &open.operation_id,
                    WriterUse::Step,
                    sandbox,
                    None,
                    &[done],
                    None,
                )?;
                tracing::info!(%sandbox, operation = %open.operation_id, "a disk version that a dead process recorded answers its key again");
            }
            None => {
                core.store
                    .shard_for(&sandbox)
                    .write(WriterUse::Step, |txn| {
                        txn.delete_operation(&open.operation_id)
                    })
                    .context(StoreSnafu)?;
                tracing::info!(%sandbox, operation = %open.operation_id, "the row of a disk version that was never recorded is removed");
            }
        }
        Ok(())
    }
}

/// How a compaction meets the sandbox of its store: under the sandbox's lock, and where its VM
/// runs, the VM's directory is brought to stand on the store's chain.
struct UnderVm<'a, D: Driver> {
    core: &'a Arc<Core<D>>,
    sandbox: SandboxId,
}

/// The sandbox's lock, and its disks that keep versions where it runs.
struct UnderVmGuard {
    _lock: SandboxGuard,
    disks: Vec<(Disk, RunningDisk)>,
}

impl<D: Driver + 'static> UnderVm<'_, D> {
    fn stand(&self, guard: &UnderVmGuard, store: &VersionStore, disk: Disk) {
        let Some((_, running)) = guard.disks.iter().find(|(runs, _)| *runs == disk) else {
            return;
        };
        // A process that has not cut the disk yet leaves the VM's directory alone.
        if let (Some(head), Some(cut)) = (store.head(disk), store.newest_cut(disk))
            && let Err(error) = stand_on_store(&running.drive, store.dir(), head, cut)
        {
            tracing::warn!(sandbox = %self.sandbox, %error, disk = disk.name(), "the running disk does not stand on its store's chain yet; the next compaction asks again");
        }
    }
}

impl<D: Driver + 'static> Placement for UnderVm<'_, D> {
    type Guard = UnderVmGuard;

    fn lock_sandbox(&self) -> Option<UnderVmGuard> {
        let lock = self.core.lock(self.sandbox, Access::Mutate).ok()?;
        let runs = (self.core.row(&self.sandbox))
            .is_some_and(|entry| entry.state == NodeState::Running)
            && !self.core.has_open_operation(self.sandbox).unwrap_or(true);
        // Each disk stands on its own chain of the store. One that is left out goes on over the
        // files that it was cut over, and is full after 31 cuts.
        let disks = (Disk::ALL.iter().filter(|_| runs))
            .filter_map(|disk| Some((*disk, self.core.running_disk_of(self.sandbox, *disk)?)))
            .collect();
        Some(UnderVmGuard { _lock: lock, disks })
    }

    fn placed(&self, guard: &UnderVmGuard, store: &VersionStore, disk: Disk) {
        self.stand(guard, store, disk);
    }

    fn room(&self, dir: &Path, bytes: u64, frees: bool) -> Option<Box<dyn std::fmt::Debug + '_>> {
        let need = Need {
            output: bytes,
            ..Need::default()
        };
        let charge = if frees {
            self.core.ledger.relieving(dir, &need)
        } else {
            self.core.ledger.background(dir, &need)
        };
        Some(Box::new(charge.ok()?))
    }

    fn build_ahead(&self, merging: &Path) {
        for disk in Disk::ALL {
            let Some(running) = self.core.running_disk_of(self.sandbox, disk) else {
                continue;
            };
            // It is a help for the next cut, which builds the index where there is none.
            let index = match ParentIndex::stage(&running.drive, merging) {
                Ok(Some(index)) => index,
                Ok(None) => continue,
                Err(error) => {
                    tracing::debug!(sandbox = %self.sandbox, %error, disk = disk.name(), "the index below a running disk is left to its next cut");
                    continue;
                }
            };
            let guard = self.lock_sandbox();
            let now = (guard.iter().flat_map(|guard| &guard.disks))
                .find(|(runs, now)| *runs == disk && now.dir == running.dir);
            match now {
                Some((_, now)) => {
                    if let Err(error) = index.place(&now.drive) {
                        tracing::debug!(sandbox = %self.sandbox, %error, disk = disk.name(), "the index below a running disk was not placed");
                    }
                }
                None => index.remove(),
            }
        }
    }

    fn settled(&self, guard: &UnderVmGuard, store: &VersionStore) {
        for disk in Disk::ALL {
            self.stand(guard, store, disk);
        }
        // Both disks of a VM have one directory.
        let Some((_, running)) = guard.disks.first() else {
            return;
        };
        let cuts: Vec<&str> = (Disk::ALL.iter())
            .filter_map(|disk| store.newest_cut(*disk))
            .collect();
        let merging = store.root().merging();
        match release_replaced(running.drive.vm(), &merging, &cuts) {
            Ok(gone) => unlink(gone),
            Err(error) => {
                tracing::warn!(sandbox = %self.sandbox, %error, "the files that a fold replaced under a running disk stay; the next compaction frees them");
            }
        }
    }
}

#[cfg(test)]
#[path = "disk_versions.test.rs"]
pub(crate) mod tests;
