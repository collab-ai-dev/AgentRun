//! The persistent root-disk checkpoint (`checkpoint-rootfs`): a running guest's root disk
//! captured for publication without stopping the guest. It is a frozen cut with a durable tail.
//!
//! 1. Under the sandbox lock: the tenant (checked by the interface), the execution, the backend
//!    and the bounds of the sandbox's unfinished captures; a replay of an operation that has a
//!    row is answered from the row.
//! 2. A `rootfs_cuts` row records the plan and the obligation to resume and thaw the guest
//!    (`planned`, guest owed).
//! 3. The guest's filesystems freeze, its vCPUs pause for the seal and switch of the root's
//!    writer, they resume and the guest thaws. No row is written inside the freeze.
//! 4. Every sealed delta is linked into `holds/rootfs-export-<operation>` of the delta root,
//!    owned by `exports/rootfs-export-<operation>` of the system directory, so the hold outlives a
//!    restart. A base whose chain the node was told (a decoded template it pulled, or the chain
//!    a served device's descriptor names) is held as that chain's document, and a device's as
//!    its record too: the export references the chain's layers and encodes only the sandbox's
//!    own. Any other file base is linked (or copied across filesystems) and exported as an
//!    image. A served root whose chain the node was not told is refused before the guest is
//!    touched.
//! 5. The row records the complete capture (`captured`), and the node answers the owned block
//!    count of the newest sealed delta and the head revision it reserved: the node owns the
//!    capture and has recovered the guest; the encode and the upload come later.
//!
//! What runs later (the encode, the head's install, the hold's release, the upload) is the
//! maintenance loop's, and it runs whatever becomes of the sandbox: the capture was answered with
//! success. Recovery thaws an attempt that was not accepted, removes its partial hold and
//! records it `abandoned`; it never infers acceptance from files, and a replay never repeats a
//! cut whose outcome was not accepted.

use std::collections::BTreeSet;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_artifact_format::{DiskChainDocument, Frozen};
use agentrun_chains::{DiskChain, Hold, link_or_copy};
use agentrun_cow::delta::{BLOCK, ParentKind};
use agentrun_cow::{DeviceDescriptor, DeviceRecord};
use agentrun_identity::{ExecutionId, OperationId, SandboxId};
use agentrun_node_config::RemoteBlockSettings;
use agentrun_node_store::{BodyCodec, OperationPhase, RootfsCutRow, WriterUse};
use agentrun_vmm_driver::{Driver, RootCut};
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::{Access, Core, Engine};
use crate::entry::publish_template::{CUTS, frozen_switch, index_cut, thaw};
use crate::entry::rootfs_result::CutResult;
use crate::entry::{Command, Mutation, check_accepts, live_row};
use crate::error::{ChainSnafu, EngineError, Result, StoreSnafu};
use crate::ledger::Need;
use crate::subsystems::chain_documents::{self, LayerCopies};

/// The kind of cut a persistent root-disk checkpoint writes.
pub(crate) const ROOTFS_CHECKPOINT: &str = "rootfs_checkpoint";

/// The phases of a root-disk checkpoint's row.
pub(crate) mod phase {
    /// The plan is recorded; the guest may be owed a resume and a thaw.
    pub const PLANNED: &str = "planned";
    /// The capture is complete and held: the node owes its export.
    pub const CAPTURED: &str = "captured";
    /// The result is in the row: the node owes the release of the hold.
    pub const RELEASING: &str = "releasing";
    /// The hold is released: the node owes the origin the result.
    pub const ENCODED: &str = "encoded";
    /// The origin has the result: the row keeps where, and the replay's answer.
    pub const SEALED: &str = "sealed";
    /// Not accepted: the row keeps the refusal of a replay.
    pub const ABANDONED: &str = "abandoned";
    /// Accepted, and what was held of it is gone before the origin had it.
    pub const LOST: &str = "lost";
    /// The phases of a cut whose hold may stand: they bound a sandbox's backlog.
    pub const PENDING: [&str; 3] = [PLANNED, CAPTURED, RELEASING];
    /// The phases of a cut that owns objects of the publication store.
    pub const OWNING: [&str; 4] = [PLANNED, CAPTURED, RELEASING, ENCODED];
    /// The phases of a cut that nothing is owed for.
    pub const ENDED: [&str; 3] = [SEALED, ABANDONED, LOST];
}

/// The built-in bound of one sandbox's unfinished captures.
const MAX_PENDING_CUTS: u32 = 4;

/// The built-in bound of the bytes one sandbox's unfinished captures retain.
const MAX_PENDING_CUT_BYTES: u64 = 8 << 30;

/// The maintenance loop's built-in period.
const MAINTENANCE_INTERVAL: Duration = Duration::from_secs(15);

/// The bytes of an allocated filesystem block as `st_blocks` counts them.
const STAT_BLOCK: u64 = 512;

/// The persistent root-disk checkpoints: their backlog's bounds, the maintenance loop's period
/// and how their layers are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RootfsSettings {
    /// `remote_block.max_pending_cuts`: one sandbox's unfinished captures.
    pub max_pending_cuts: u32,
    /// `remote_block.max_pending_cut_bytes`: the bytes they retain.
    pub max_pending_cut_bytes: u64,
    /// `remote_block.maintenance_interval_secs`.
    pub maintenance_interval: Duration,
    /// How an export stores its layers (`snapshot.disk_object_compression`).
    pub compression: agentrun_publication::Compression,
}

impl Default for RootfsSettings {
    fn default() -> Self {
        RootfsSettings {
            max_pending_cuts: MAX_PENDING_CUTS,
            max_pending_cut_bytes: MAX_PENDING_CUT_BYTES,
            maintenance_interval: MAINTENANCE_INTERVAL,
            compression: agentrun_publication::Compression::Lz4,
        }
    }
}

impl RootfsSettings {
    /// The settings `[remote_block]` gives; 0 selects a built-in bound.
    pub fn from_config(
        remote: &RemoteBlockSettings,
        compression: agentrun_publication::Compression,
    ) -> Self {
        let or = |value: u64, default: u64| if value == 0 { default } else { value };
        RootfsSettings {
            max_pending_cuts: if remote.max_pending_cuts == 0 {
                MAX_PENDING_CUTS
            } else {
                remote.max_pending_cuts
            },
            max_pending_cut_bytes: or(remote.max_pending_cut_bytes, MAX_PENDING_CUT_BYTES),
            maintenance_interval: Duration::from_secs(or(
                remote.maintenance_interval_secs,
                MAINTENANCE_INTERVAL.as_secs(),
            )),
            compression,
        }
    }
}

/// What the node answers of an accepted capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RootfsAccepted {
    /// The capture's operation.
    pub operation: OperationId,
    /// The newest sealed delta's owned bytes (data and explicit zeros) over 4,096.
    pub blocks: u64,
    /// The head revision the capture installs.
    pub installs_revision: u64,
}

/// Where a root-disk checkpoint's operation stands, as its disposition names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RootfsDisposition {
    /// The sandbox captured.
    pub sandbox: SandboxId,
    /// The operation's phase.
    pub phase: OperationPhase,
    /// What is known of its effect.
    pub disposition: agentrun_error::Disposition,
    /// Why it failed.
    pub reason: Option<String>,
    /// When it came to where it stands, Unix milliseconds.
    pub changed_at_ms: i64,
}

/// The base a capture's hold keeps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum HeldBase {
    /// A raw image: a hard link, or across filesystems a copy, under the name the chain gives
    /// it.
    File {
        /// Its name in the hold.
        name: String,
    },
    /// A chain the node was told: its document in the hold, whose layers the export references
    /// by name. A served device's base also leaves its record under the descriptor's name.
    Chain {
        /// The document's name in the hold.
        document: String,
        /// The chain's assembly digest.
        assembly: String,
    },
}

/// A chain the node was told that a root's base is.
#[derive(Debug)]
pub(crate) struct ToldBase {
    /// The chain's document.
    pub document: Frozen<DiskChainDocument>,
    /// The record a served device's descriptor leaves in a hold; none for a file base.
    pub record: Option<DeviceRecord>,
}

/// The chain the node was told that the base of `chain` (walked in its VM's directory `dir`)
/// is: the assembly a served device's descriptor names, or the one a decoded image is the
/// realization of, each looked up in the map of `data_dir`. None for a file base the node was
/// not told, which the export encodes as an image. A device base the node was not told, or of
/// another size than the root, refuses: nothing names what the export would encode over.
pub(crate) fn told_base(
    data_dir: &Path,
    dir: &Path,
    chain: &DiskChain,
) -> Result<Option<ToldBase>> {
    let (kind, base) = chain.base();
    match kind {
        ParentKind::RawFile => {
            let Some(assembly) = std::fs::canonicalize(dir.join(base))
                .ok()
                .as_deref()
                .and_then(chain_documents::decoded_assembly)
            else {
                return Ok(None);
            };
            Ok(chain_documents::told(data_dir, &assembly)
                .filter(|document| document.virtual_size == chain.size())
                .map(|document| ToldBase {
                    document,
                    record: None,
                }))
        }
        ParentKind::DeviceDescriptor => {
            let descriptor = read_descriptor(&dir.join(base))?;
            let Some(document) = chain_documents::told(data_dir, &descriptor.content) else {
                return Err(served_root("whose chain the node was not told"));
            };
            if document.virtual_size != chain.size() {
                return Err(served_root(
                    "of another size than the chain its device serves",
                ));
            }
            Ok(Some(ToldBase {
                document,
                record: Some(DeviceRecord::from(&descriptor)),
            }))
        }
        ParentKind::SealedDelta => Err(EngineError::invalid("a chain whose base is a delta")),
    }
}

/// Whether a disk over the told chain `document` may name the chain's layers and not hold them: the
/// node's durable origin has a copy of each, by which another node reads it, or the node has none
/// that the disk goes to.
fn names_its_layers<D: Driver + 'static>(
    core: &Core<D>,
    document: &Frozen<DiskChainDocument>,
) -> bool {
    let Some(origin) = core.settings.durable_origin.as_deref() else {
        return true;
    };
    let assembly = document.assembly_digest();
    let data_dir = &core.settings.data_dir;
    let copies = chain_documents::layer_copies(data_dir, assembly.as_bytes(), document, origin);
    matches!(copies, LayerCopies::Known(_))
}

/// The served device's descriptor at `path`.
pub(crate) fn read_descriptor(path: &Path) -> Result<DeviceDescriptor> {
    let bytes = std::fs::read(path).map_err(|error| EngineError::Io {
        what: "read a served device's descriptor",
        path: path.to_path_buf(),
        error,
        location: snafu::location!(),
    })?;
    DeviceDescriptor::decode(&bytes).map_err(|error| {
        EngineError::invalid(format!(
            "the descriptor {} does not decode: {error}",
            path.display()
        ))
    })
}

/// The name a hold keeps the document of the chain its base `base` is under.
fn document_name(base: &str) -> String {
    format!("{base}.chain")
}

/// A root-disk checkpoint's record, the body of its `rootfs_cuts` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RootfsCapture {
    /// [`ROOTFS_CHECKPOINT`].
    pub kind: String,
    /// The tenant whose guest wrote the disk.
    pub tenant_id: String,
    /// The execution captured.
    pub execution_id: String,
    /// The VMM of the guest.
    pub backend_id: String,
    /// The row's execution generation of the run.
    pub generation: u64,
    /// The request's semantic digest.
    pub digest: String,
    /// How the export stores its layers.
    pub compression: String,
    /// The head revision the capture installs.
    pub installs_revision: u64,
    /// The node owes the guest a resume and a thaw.
    pub guest_owed: bool,
    /// The hold's name under the delta root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hold: Option<String>,
    /// The newest sealed delta's name in the hold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub head: Option<String>,
    /// The base the hold keeps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<HeldBase>,
    /// The answer's block count.
    #[serde(default)]
    pub blocks: u64,
    /// Why the capture was abandoned, or lost.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// What the capture came to, from its export on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<CutResult>,
    /// When the row came to its phase, Unix milliseconds.
    #[serde(default)]
    pub changed_at_ms: i64,
}

/// A row of a root-disk checkpoint, decoded.
#[derive(Clone, Debug)]
pub(crate) struct RootfsRow {
    pub operation: OperationId,
    pub sandbox: SandboxId,
    pub phase: String,
    pub capture: RootfsCapture,
}

impl RootfsRow {
    /// The row of a root-disk checkpoint; none for another kind of cut, and for one that does
    /// not read.
    pub(crate) fn decode(row: &RootfsCutRow) -> Option<Self> {
        RootfsRow::read(row).ok().flatten()
    }

    /// The row of a root-disk checkpoint; none for another kind of cut. A row that does not read
    /// is an error, for who asks what the cuts hold.
    pub(crate) fn read(row: &RootfsCutRow) -> Result<Option<Self>> {
        #[derive(Deserialize)]
        struct Kind {
            kind: String,
        }
        let of: Kind = row.body.decode(CUTS).context(StoreSnafu)?;
        if of.kind != ROOTFS_CHECKPOINT {
            return Ok(None);
        }
        Ok(Some(RootfsRow {
            operation: row.operation_id,
            sandbox: row.sandbox_id,
            phase: row.phase.clone(),
            capture: row.body.decode(CUTS).context(StoreSnafu)?,
        }))
    }

    pub(crate) fn encode(&self) -> Result<RootfsCutRow> {
        Ok(RootfsCutRow {
            operation_id: self.operation,
            sandbox_id: self.sandbox,
            phase: self.phase.clone(),
            body: BodyCodec::json(CUTS, &self.capture).context(StoreSnafu)?,
        })
    }

    fn pending(&self) -> bool {
        phase::PENDING.contains(&self.phase.as_str())
    }

    fn accepted(&self) -> bool {
        ![phase::PLANNED, phase::ABANDONED].contains(&self.phase.as_str())
    }

    /// Moves the row to `phase` at `now_ms`; it is not written.
    pub(crate) fn moves_to(&mut self, phase: &str, now_ms: i64) {
        self.phase = phase.to_owned();
        self.capture.changed_at_ms = now_ms;
    }
}

/// The hold of a capture's operation.
pub(crate) fn hold_name(operation: OperationId) -> String {
    format!("rootfs-export-{operation}")
}

/// The directory that owns a capture's hold: the hold outlives a control-process restart while
/// it stands.
pub(crate) fn owner_dir(system_dir: &Path, operation: OperationId) -> PathBuf {
    system_dir.join("exports").join(hold_name(operation))
}

/// The refusal of a root served from a device `which` the export has nothing to encode over.
fn served_root(which: &str) -> EngineError {
    unsupported(format!(
        "a root-disk checkpoint of a root served from a device {which}"
    ))
}

/// The guest's root chain and the directory it is walked in, where its description names a
/// delta drive the node can walk.
fn root_chain<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
) -> Option<(PathBuf, DiskChain)> {
    let description = core
        .live
        .with(&sandbox, |live| core.driver.vm_description(&live.vm))??;
    let layout = description.layout();
    let slot = layout.drive(agentrun_vmm_ir::DriveRole::TemplateDisk)?;
    let path = slot.path.as_path();
    let (dir, name) = (path.parent()?, path.file_name()?.to_string_lossy());
    DiskChain::from_writer(dir, &name)
        .or_else(|_| DiskChain::from_head(dir, &name))
        .ok()
        .map(|chain| (dir.to_path_buf(), chain))
}

/// How long a cut that copies its base waits for the maintenance ledger's room.
pub const CUT_ROOM_WAIT: Duration = Duration::from_secs(30);

/// The bytes a hold of `file` in `hold` writes: its written bytes where the two lie on separate
/// filesystems and a link cannot hold it; none where a link can.
fn copied_bytes(file: &Path, hold: &Path) -> Option<u64> {
    let source = std::fs::metadata(file).ok()?;
    let target = std::fs::metadata(hold).ok()?;
    (source.dev() != target.dev()).then(|| source.blocks().saturating_mul(512))
}

fn capacity(detail: impl Into<String>) -> EngineError {
    EngineError::refused(agentrun_launch::Refusal::capacity(detail))
}

fn unsupported(what: impl Into<String>) -> EngineError {
    EngineError::Unsupported {
        what: what.into(),
        location: snafu::location!(),
    }
}

/// The checked map of the sealed delta at `path`.
pub(crate) fn sealed_map(
    path: &Path,
) -> std::result::Result<agentrun_cow::delta::OwnershipMap, agentrun_cow::EngineError> {
    let opened = std::fs::File::open(path).and_then(|file| Ok((file.try_clone()?, file)));
    let (file, second) = opened.map_err(|error| agentrun_cow::EngineError::PathIo {
        op: "open",
        path: path.to_path_buf(),
        error,
        location: snafu::location!(),
    })?;
    let io = agentrun_cow::PositionalIo::new(second);
    let header = agentrun_cow::file::read_header(&io)?;
    agentrun_cow::file::load_sealed_map(&file, &io, &header)
}

/// The owned bytes of the sealed delta at `path` over 4,096: its data and explicit zeros.
fn owned_blocks(path: &Path) -> Result<u64> {
    let map = sealed_map(path).map_err(|error| {
        EngineError::invalid(format!(
            "the sealed delta {} does not read: {error}",
            path.display()
        ))
    })?;
    Ok(map.owned().count() as u64 * BLOCK / 4_096)
}

/// The bytes the captured pending cuts of `rows` retain: the allocated blocks of each of their
/// sealed deltas, each file counted once, bases not counted.
fn retained_bytes(shards: &agentrun_chains::Shards, rows: &[RootfsRow]) -> u64 {
    let mut seen = BTreeSet::new();
    let mut bytes = 0u64;
    for row in rows
        .iter()
        .filter(|row| row.phase == phase::CAPTURED || row.phase == phase::RELEASING)
    {
        let (Some(hold), Some(head)) = (&row.capture.hold, &row.capture.head) else {
            continue;
        };
        // Each hold in its own shard; one found in none retains nothing here.
        let Some(root) = shards.of_hold(hold) else {
            continue;
        };
        let dir = root.holds().join(hold);
        let Ok(chain) = DiskChain::from_head(&dir, head) else {
            continue;
        };
        for sealed in chain.sealed() {
            if let Ok(meta) = std::fs::metadata(dir.join(&sealed.name))
                && seen.insert((meta.dev(), meta.ino()))
            {
                bytes = bytes.saturating_add(meta.blocks().saturating_mul(STAT_BLOCK));
            }
        }
    }
    bytes
}

/// Removes a capture's hold and its owner; a hold that is not there is no error.
pub(crate) fn release_hold<D: Driver + 'static>(
    core: &Core<D>,
    operation: OperationId,
) -> Result<()> {
    let name = hold_name(operation);
    if let Ok(hold) = Hold::open(core.hold_root(&name), &name) {
        hold.release().context(ChainSnafu {
            what: "release a root-disk checkpoint's hold",
        })?;
    }
    let owner = owner_dir(&core.settings.system_dir, operation);
    match std::fs::remove_dir_all(&owner) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(EngineError::Io {
            what: "remove a hold's owner",
            path: owner,
            error,
            location: snafu::location!(),
        }),
    }
}

/// Writes a row.
pub(crate) fn put_row<D: Driver + 'static>(core: &Core<D>, row: &RootfsRow) -> Result<()> {
    let encoded = row.encode()?;
    core.store
        .node()
        .write(WriterUse::DiskRecords, |txn| txn.put_rootfs_cut(&encoded))
        .context(StoreSnafu)
}

/// The root-disk checkpoint rows of `sandbox`.
pub(crate) fn rows_of<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
) -> Result<Vec<RootfsRow>> {
    let rows = core
        .store
        .node()
        .read(|view| view.rootfs_cuts_of(&sandbox))
        .context(StoreSnafu)?;
    Ok(rows.iter().filter_map(RootfsRow::decode).collect())
}

/// The root-disk checkpoint rows in `phase`.
pub(crate) fn rows_in<D: Driver + 'static>(core: &Core<D>, phase: &str) -> Result<Vec<RootfsRow>> {
    let rows = core
        .store
        .node()
        .read(|view| view.rootfs_cuts_in(phase))
        .context(StoreSnafu)?;
    Ok(rows.iter().filter_map(RootfsRow::decode).collect())
}

/// The answer to a replay of an operation that has a row.
fn replay(
    row: &RootfsRow,
    sandbox: SandboxId,
    mutation: &Mutation,
    execution: Option<ExecutionId>,
    compression: &str,
) -> Result<RootfsAccepted> {
    let capture = &row.capture;
    if row.sandbox != sandbox
        || capture.digest != mutation.digest.to_string()
        || capture.compression != compression
        || execution.is_some_and(|run| capture.execution_id != run.to_string())
    {
        return Err(EngineError::invalid(format!(
            "operation {} names another root-disk checkpoint",
            row.operation
        )));
    }
    if capture.guest_owed {
        return Err(capacity(
            "the root-disk checkpoint's guest is not recovered yet",
        ));
    }
    if !row.accepted() {
        return Err(EngineError::invalid(
            "a root-disk checkpoint that was not accepted: a new checkpoint needs a new operation identity",
        ));
    }
    Ok(RootfsAccepted {
        operation: row.operation,
        blocks: capture.blocks,
        installs_revision: capture.installs_revision,
    })
}

impl<D: Driver + 'static> Engine<D> {
    /// Captures the running sandbox's root disk for publication without stopping its guest:
    /// the frozen cut, the hold, the row `captured`. Answers the owned block count and the head
    /// revision the capture installs; a replay of an operation that has a row answers from it.
    pub fn checkpoint_rootfs(
        &self,
        sandbox: SandboxId,
        mutation: Mutation,
    ) -> Result<RootfsAccepted> {
        let core = &self.core;
        core.check_alive()?;
        let operation = mutation.operation_id;
        let settings = core.settings.rootfs;
        let compression = settings.compression.to_string();
        crate::entry::trim::trim_before_capture(core, sandbox, operation);
        let _lock = core.lock(sandbox, Access::Mutate)?;
        // The answer stands whatever became of the sandbox since.
        let stored = core
            .store
            .node()
            .read(|view| view.rootfs_cut(&operation))
            .context(StoreSnafu)?;
        if let Some(stored) = stored {
            let Some(row) = RootfsRow::decode(&stored) else {
                return Err(EngineError::invalid(format!(
                    "operation {operation} names another kind of cut"
                )));
            };
            return replay(&row, sandbox, &mutation, mutation.run, &compression);
        }
        let entry = live_row(core, sandbox)?;
        check_accepts(core, &entry, Command::Snapshot)?;
        crate::entry::check_run(&entry, mutation.run)?;
        let matrix = core.driver.capabilities();
        if !matrix.disk_capture {
            return Err(unsupported(format!(
                "a frozen cut of a {} guest's disk",
                matrix.backend
            )));
        }
        let Some(execution) = entry.record.execution_id else {
            return Err(EngineError::invalid("a running row names no execution"));
        };
        let Some((backend, generation)) = core.live.filed(&sandbox) else {
            return Err(EngineError::recovering(format!(
                "sandbox {sandbox}: the node does not hold its VM"
            )));
        };
        let target = core
            .target(&entry, backend, generation)
            .ok_or_else(|| EngineError::invalid("a running row names no execution"))?;
        // A served root the export has nothing to encode over refuses before the guest is
        // touched.
        if let Some((dir, chain)) = root_chain(core, sandbox) {
            told_base(&core.settings.data_dir, &dir, &chain)?;
        }

        // The backlog: a cut that owes its guest or was not accepted refuses; otherwise the
        // count and the bytes of the unfinished captures bound it.
        let rows = rows_of(core, sandbox)?;
        let pending: Vec<RootfsRow> = rows.into_iter().filter(RootfsRow::pending).collect();
        if pending
            .iter()
            .any(|row| row.capture.guest_owed || row.phase == phase::PLANNED)
        {
            return Err(capacity(
                "a root-disk checkpoint of the sandbox is not recovered or not accepted",
            ));
        }
        if pending.len() >= usize::try_from(settings.max_pending_cuts).unwrap_or(usize::MAX) {
            return Err(capacity(format!(
                "{} root-disk checkpoints of the sandbox are unfinished",
                pending.len()
            )));
        }
        let retained = retained_bytes(&core.shards, &pending);
        if retained >= settings.max_pending_cut_bytes {
            return Err(capacity(format!(
                "the unfinished root-disk checkpoints of the sandbox retain {retained} bytes"
            )));
        }

        // The revision: one above this execution's pending cuts and its head.
        let run = execution.to_string();
        let head = core
            .store
            .node()
            .read(|view| view.rootfs_head(&sandbox))
            .context(StoreSnafu)?;
        let mut below = pending
            .iter()
            .filter(|row| row.capture.execution_id == run)
            .map(|row| row.capture.installs_revision)
            .max()
            .unwrap_or(0);
        if let Some(head) = head.filter(|head| head.execution_id == execution) {
            below = below.max(head.revision);
        }
        let installs_revision = below
            .checked_add(1)
            .filter(|revision| i64::try_from(*revision).is_ok())
            .ok_or_else(|| capacity("the sandbox's head revisions are spent"))?;

        let mut row = RootfsRow {
            operation,
            sandbox,
            phase: phase::PLANNED.to_owned(),
            capture: RootfsCapture {
                kind: ROOTFS_CHECKPOINT.to_owned(),
                tenant_id: entry.record.tenant_id.to_string(),
                execution_id: run,
                backend_id: backend.to_string(),
                generation: generation.0,
                digest: mutation.digest.to_string(),
                compression,
                installs_revision,
                guest_owed: true,
                hold: None,
                head: None,
                base: None,
                blocks: 0,
                reason: None,
                result: None,
                changed_at_ms: core.now_ms(),
            },
        };
        put_row(core, &row)?;
        let switched = frozen_switch(core, sandbox, operation, operation, &target);
        if !switched.runs {
            tracing::warn!(%sandbox, %operation, "a root-disk checkpoint left its guest owed a resume and a thaw; maintenance or the next start mends it");
            return Err(switched.cut.err().unwrap_or_else(|| {
                EngineError::ambiguous("the guest's vCPUs did not resume after a cut")
            }));
        }
        row.capture.guest_owed = false;
        let cut = match switched.cut {
            Ok(cut) => cut,
            Err(error) => {
                abandon(core, &mut row, &error.to_string());
                return Err(error);
            }
        };
        index_cut(core, sandbox, operation);
        match self.hold_cut(operation, &cut) {
            Ok((head, base, blocks)) => {
                row.capture.hold = Some(hold_name(operation));
                row.capture.head = Some(head);
                row.capture.base = Some(base);
                row.capture.blocks = blocks;
            }
            Err(error) => {
                if let Err(release) = release_hold(core, operation) {
                    tracing::warn!(%operation, error = %release, "a partial hold stays; the lifecycle sweep removes it");
                }
                abandon(core, &mut row, &error.to_string());
                return Err(error);
            }
        }
        row.moves_to(phase::CAPTURED, core.now_ms());
        put_row(core, &row)?;
        tracing::info!(%sandbox, %operation, installs_revision, blocks = row.capture.blocks, "a root-disk checkpoint is captured");
        Ok(RootfsAccepted {
            operation,
            blocks: row.capture.blocks,
            installs_revision,
        })
    }

    /// Links the cut's sealed deltas into the capture's hold, and its base: the document of the
    /// chain the node was told that it is (and a served device's record), else a file base
    /// itself. Answers the newest sealed delta's name, the base held and the answer's block
    /// count.
    fn hold_cut(&self, operation: OperationId, cut: &RootCut) -> Result<(String, HeldBase, u64)> {
        let core = &self.core;
        let sealed = cut.sealed.as_path();
        let (Some(dir), Some(head)) = (
            sealed.parent(),
            sealed.file_name().map(|n| n.to_string_lossy().into_owned()),
        ) else {
            return Err(EngineError::invalid("a cut names no sealed delta"));
        };
        // The hold goes to the shard of the cut's chain: its links are of the chain's files.
        let root = core.root_of_path(dir);
        let owner = owner_dir(&core.settings.system_dir, operation);
        std::fs::create_dir_all(&owner).map_err(|error| EngineError::Io {
            what: "create a hold's owner",
            path: owner.clone(),
            error,
            location: snafu::location!(),
        })?;
        let hold = Hold::create(root, &hold_name(operation), &owner).context(ChainSnafu {
            what: "create a root-disk checkpoint's hold",
        })?;
        let chain = hold.link_chain(dir, &head).context(ChainSnafu {
            what: "link the cut's chain into its hold",
        })?;
        let (kind, base) = chain.base();
        let base = base.to_owned();
        let told = told_base(&core.settings.data_dir, dir, &chain)?
            .filter(|told| kind != ParentKind::RawFile || names_its_layers(core, &told.document));
        let held = match (told, kind) {
            (Some(told), _) => {
                let name = document_name(&base);
                let path = hold.dir().join(&name);
                std::fs::write(&path, told.document.bytes()).map_err(|error| EngineError::Io {
                    what: "hold the base's chain document",
                    path,
                    error,
                    location: snafu::location!(),
                })?;
                if let Some(record) = &told.record {
                    hold.put_device_record(&base, record).context(ChainSnafu {
                        what: "hold a served device's record",
                    })?;
                }
                HeldBase::Chain {
                    document: name,
                    assembly: chain_documents::assembly_text(
                        told.document.assembly_digest().as_bytes(),
                    ),
                }
            }
            (None, ParentKind::RawFile) => {
                let source = dir.join(&base);
                let file = std::fs::canonicalize(&source).map_err(|error| EngineError::Io {
                    what: "resolve the chain's base",
                    path: source.clone(),
                    error,
                    location: snafu::location!(),
                })?;
                // A base on another filesystem is copied: a foreground job of the maintenance
                // ledger by its written bytes. A link writes nothing and takes no charge.
                let _charge = match copied_bytes(&file, hold.dir()) {
                    Some(bytes) => Some(
                        core.ledger
                            .foreground(
                                hold.dir(),
                                &Need {
                                    staging: 0,
                                    output: bytes,
                                    pins: Vec::new(),
                                },
                                Instant::now() + CUT_ROOM_WAIT,
                            )
                            .map_err(|refused| capacity(format!("the cut's base: {refused}")))?,
                    ),
                    None => None,
                };
                link_or_copy(&file, &hold.dir().join(&base)).context(ChainSnafu {
                    what: "hold the chain's base",
                })?;
                HeldBase::File { name: base }
            }
            (None, _) => {
                return Err(served_root("whose chain the node was not told"));
            }
        };
        let blocks = owned_blocks(&hold.dir().join(&head))?;
        Ok((head, held, blocks))
    }

    /// Resumes and thaws each guest a root-disk checkpoint left owed, removes the partial hold
    /// of each capture that was not accepted, and records it `abandoned`: a start runs it, and so
    /// does each maintenance pass, under the sandbox lock (`locked`), which waits for a capture
    /// that runs. A row whose VM the node does not hold owes its guest nothing; one whose VM it
    /// does not hold yet waits for that. `only` names the one sandbox it is for, if any.
    pub(crate) fn mend_rootfs_cuts(&self, only: Option<SandboxId>, locked: bool) {
        let core = &self.core;
        let rows = match rows_in(core, phase::PLANNED) {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(%error, "the planned root-disk checkpoints were not read; mended later");
                return;
            }
        };
        for row in rows {
            let sandbox = row.sandbox;
            if only.is_some_and(|only| only != sandbox) || core.is_unheld(&sandbox) {
                continue;
            }
            // The lock waits for a capture that runs: it leaves its row captured or abandoned.
            let _lock = if locked {
                match core.lock(sandbox, Access::Mutate) {
                    Ok(lock) => Some(lock),
                    Err(_) => continue,
                }
            } else {
                None
            };
            let Ok(Some(stored)) = core
                .store
                .node()
                .read(|view| view.rootfs_cut(&row.operation))
            else {
                continue;
            };
            let Some(mut row) = RootfsRow::decode(&stored) else {
                continue;
            };
            if row.phase != phase::PLANNED {
                continue;
            }
            if row.capture.guest_owed {
                let held = core
                    .live
                    .filed(&sandbox)
                    .filter(|(backend, _)| backend.to_string() == row.capture.backend_id);
                if let Some((backend, generation)) = held {
                    let resumed = core
                        .live
                        .with(&sandbox, |live| {
                            core.driver.unsuspend(row.operation, &live.vm)
                        })
                        .unwrap_or(Ok(()));
                    if let Err(error) = resumed {
                        tracing::warn!(%sandbox, %error, "a guest a root-disk checkpoint left paused did not resume; asked again later");
                        continue;
                    }
                    if let Some(target) = core
                        .row(&sandbox)
                        .and_then(|entry| core.target(&entry, backend, generation))
                    {
                        thaw(core, &target, row.operation);
                    }
                }
                row.capture.guest_owed = false;
            }
            if let Err(error) = release_hold(core, row.operation) {
                tracing::warn!(operation = %row.operation, %error, "a partial hold stays; the lifecycle sweep removes it");
            }
            abandon(
                core,
                &mut row,
                "the capture was interrupted before it was accepted",
            );
            tracing::info!(%sandbox, operation = %row.operation, "a root-disk checkpoint not accepted is abandoned");
        }
    }

    /// Where the root-disk checkpoint `operation` stands; none where no such row is kept.
    pub fn rootfs_disposition(&self, operation: OperationId) -> Result<Option<RootfsDisposition>> {
        let stored = self
            .core
            .store
            .node()
            .read(|view| view.rootfs_cut(&operation))
            .context(StoreSnafu)?;
        let Some(row) = stored.as_ref().and_then(RootfsRow::decode) else {
            return Ok(None);
        };
        use agentrun_error::Disposition;
        let (phase, disposition) = match row.phase.as_str() {
            phase::PLANNED => (OperationPhase::Checkpointing, Disposition::Indeterminate),
            phase::CAPTURED | phase::RELEASING | phase::ENCODED => {
                (OperationPhase::Sealed, Disposition::Applied)
            }
            phase::SEALED => (OperationPhase::Applied, Disposition::Applied),
            // It was accepted, and its caller was told so.
            phase::LOST => (OperationPhase::Failed, Disposition::Applied),
            _ => (OperationPhase::Failed, Disposition::NotApplied),
        };
        let is_reset = row.phase == phase::LOST && row.capture.reason.is_none();
        let reset = || "the host was started again before the origin had the checkpoint".to_owned();
        Ok(Some(RootfsDisposition {
            sandbox: row.sandbox,
            phase,
            disposition,
            reason: row.capture.reason.or_else(|| is_reset.then(reset)),
            changed_at_ms: row.capture.changed_at_ms,
        }))
    }
}

/// Records a capture abandoned for `reason`; a row that is not written stays planned and the
/// next mend abandons it.
pub(crate) fn abandon<D: Driver + 'static>(core: &Core<D>, row: &mut RootfsRow, reason: &str) {
    row.moves_to(phase::ABANDONED, core.now_ms());
    row.capture.reason = Some(reason.to_owned());
    if let Err(error) = put_row(core, row) {
        tracing::warn!(operation = %row.operation, %error, "an abandoned root-disk checkpoint was not recorded; mended later");
    }
}

#[cfg(test)]
#[path = "rootfs_cut.test.rs"]
pub(crate) mod tests;
