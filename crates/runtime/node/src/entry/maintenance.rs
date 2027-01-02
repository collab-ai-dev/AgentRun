//! The node's maintenance loop (`remote_block.maintenance_interval_secs`): in order, the export
//! of due root-disk checkpoints, the compaction of chains near their ceiling, the publication of
//! chain heads, and the retirement of objects nothing names. Publication comes last because
//! what a consumer is owed is the chain the node settled on.
//!
//! - **Export** of a `captured` cut, whatever became of its sandbox: the held chain encoded into
//!   the publication store (over the chain the node was told its base is, whose layers the result
//!   references and does not own, else over its base image), its objects recorded as reclamation
//!   candidates, then in one transaction the result written to the cut's row, the cut moved to
//!   `releasing` and, while the sandbox is at the captured execution, the head installed; then the
//!   hold and its owner removed and the cut `encoded`. Encoding holds no sandbox lock. The cuts of
//!   one sandbox go in their order: a miss ends the sandbox's turn, and is tried again at the next
//!   pass. A cut whose hold is damaged for good is released and `lost`.
//! - **Storing** of each result in the origin: see [`crate::entry::rootfs_result`].
//! - **Compaction** of a head whose layers plus a reserve of [`COMPACTION_RESERVE`] reach its
//!   ceiling, only while its sandbox runs at the head's execution with no cut unfinished: the
//!   newest run of layers the store holds whole (at most [`WINDOW_LAYERS`] layers and
//!   [`WINDOW_BYTES`] encoded) rewritten into one, spliced, installed at the next revision.
//! - **Publication** of each head that a compaction made and the origin does not hold at its
//!   revision: every object it owns checked at its encoded size and stored under a fresh copy
//!   where the origin has none, the document last, then the copies recorded by compare-and-set on
//!   the same revision. The head of a sandbox that is gone is dropped.
//! - **Retirement** of candidates older than `lifecycle.orphan_age_guard_secs` that no owner of
//!   the publication store names and no unfinished cut still owns, whatever their names: each
//!   leaves the store, and an object named by its content that no other served store holds is
//!   forgotten by the held index. Before it, each entry of the encode cache that nobody used for
//!   [`CACHE_KEPT`] records its object as a candidate and goes, and so does one whose object is
//!   gone; another is kept for a reuse, and so is one whose object an owner names. A layer that an
//!   encode named, and no index entry after it, is a candidate too: what an encode that failed or
//!   died left behind. What a writer left half made for [`HALF_MADE_KEPT`] goes at once.
//!
//! An export and a compaction are background jobs of the maintenance ledger, refused where the
//! publication store's filesystem has no room for them now and tried again at the next pass: an
//! export holds its deltas' written bytes as staging and again as output, a compaction twice its
//! window's decoded size as staging, once as output, and the window's objects pinned. Each
//! charge is held until its head is installed. Each encoder holds the store's activity lock shared
//! across its encode and its head's install, and is put off to the next pass while reclamation
//! holds it. Retirement holds it exclusive, and runs only while the ledger is idle and the owners
//! can be gathered; the lifecycle sweep runs it too.

use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::MetadataExt as _;
use std::path::Path;
use std::time::Duration;

use agentrun_artifact_format::{DiskChainDocument, Frozen, ObjectName};
use agentrun_chains::DiskChain;
use agentrun_error::BoxError;
use agentrun_identity::{CopyId, ExecutionId, OperationId, SandboxId, TenantId};
use agentrun_node_store::{BodyCodec, NodeState, RootfsHeadRow, RootfsObjectRow, WriterUse};
use agentrun_publication::disk::{
    DiskEncoder, EncodedDisk, LocalBase, depth_ceiling, read_document,
};
use agentrun_publication::store::{PublicationStore, StoredObject};
use agentrun_publication::{Compression, Stop};
use agentrun_vmm_driver::Driver;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::{Access, Core, Engine};
use crate::entry::owners::{Except, Gathered, Owners, object_path};
use crate::entry::rootfs_cut::{
    HeldBase, RootfsRow, phase, put_row, release_hold, rows_in, rows_of,
};
use crate::entry::rootfs_result::{
    CutResult, damage_of_hold, known_copies, object_key, referenced_copies, refuses_head,
};
use crate::error::{ChainSnafu, EngineError, Result, StoreSnafu};
use crate::ledger::{Charge, Need};
use crate::metrics::ReclaimWait;
use crate::subsystems::chain_documents;

/// The table a head's record is encoded for.
const HEADS: &str = "rootfs_heads";

/// The table a reclamation candidate's record is encoded for.
const OBJECTS: &str = "rootfs_objects";

/// The layers of headroom below its ceiling that make a chain due for compaction.
pub const COMPACTION_RESERVE: usize = 8;

/// The most layers a compaction window spans.
pub const WINDOW_LAYERS: usize = 16;

/// The most encoded bytes a compaction window spans.
pub const WINDOW_BYTES: u64 = 4 << 30;

/// The most reclamation candidates one pass reads.
const RETIRE_BATCH: usize = 256;

/// How long an entry of the encode cache is kept for its next use; past it, the object it names
/// is a reclamation candidate and the entry goes.
pub const CACHE_KEPT: Duration = Duration::from_secs(3600);

/// How long a file that a writer of the publication store left half made is kept: longer than any
/// encode runs.
pub const HALF_MADE_KEPT: Duration = Duration::from_secs(24 * 3600);

/// The bound of one object's upload.
pub(crate) const STORE_BOUND: Duration = Duration::from_secs(600);

/// The directory of the publication store under the artifact root.
const PUBLISHED_DIR: &str = "published";

/// Where a head's objects are stored: the durable origin, through the remote process.
pub trait HeadStore: Send + Sync {
    /// Stores the file at `path`, `size` bytes, as the physical copy that `key` names, within
    /// `bound`. What uploads it checks it against a content name.
    fn store(
        &self,
        key: &str,
        path: &Path,
        size: u64,
        bound: Duration,
    ) -> std::result::Result<(), BoxError>;
}

impl HeadStore for crate::subsystems::RemoteChannel {
    fn store(
        &self,
        key: &str,
        path: &Path,
        size: u64,
        bound: Duration,
    ) -> std::result::Result<(), BoxError> {
        self.store_copy(key, path, size, bound)
            .map(drop)
            .map_err(BoxError::new)
    }
}

/// An object a head owns.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HeadObject {
    /// The object's name.
    pub name: String,
    /// Its encoded size.
    pub size: u64,
    /// Its media type.
    pub media_type: String,
}

impl From<&StoredObject> for HeadObject {
    fn from(object: &StoredObject) -> Self {
        HeadObject {
            name: object.name.to_string(),
            size: object.size,
            media_type: object.media_type.clone(),
        }
    }
}

/// What the origin holds of a head.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct PublishedHead {
    /// The revision stored.
    pub revision: u64,
    /// The copy each object was stored under.
    pub copies: BTreeMap<String, String>,
    /// The document's key in the origin.
    pub location: String,
}

/// A head's record, the body of its `rootfs_heads` row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HeadRecord {
    /// The capture or compaction that installed it.
    pub operation_id: String,
    /// The chain document, as its canonical text.
    pub document: String,
    /// The objects the head owns, its document last: every layer not of a referenced chain.
    pub objects: Vec<HeadObject>,
    /// What the origin holds of the head.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published: Option<PublishedHead>,
}

impl HeadRecord {
    fn of(operation: OperationId, disk: &EncodedDisk) -> Result<Self> {
        let document = String::from_utf8(disk.document.bytes().to_vec())
            .map_err(|_| EngineError::invalid("a chain document that is not UTF-8"))?;
        let mut objects: Vec<HeadObject> = disk.layers.iter().map(HeadObject::from).collect();
        objects.push(HeadObject::from(&disk.document_object));
        Ok(HeadRecord {
            operation_id: operation.to_string(),
            document,
            objects,
            published: None,
        })
    }

    fn document(&self) -> Result<Frozen<DiskChainDocument>> {
        DiskChainDocument::decode(self.document.as_bytes()).map_err(|error| {
            EngineError::invalid(format!("a head's chain document does not decode: {error}"))
        })
    }

    pub(crate) fn row(
        &self,
        sandbox: SandboxId,
        execution: ExecutionId,
        revision: u64,
    ) -> Result<RootfsHeadRow> {
        Ok(RootfsHeadRow {
            sandbox_id: sandbox,
            execution_id: execution,
            revision,
            body: BodyCodec::json(HEADS, self).context(StoreSnafu)?,
        })
    }
}

/// What a reclamation candidate records: who produced it; nothing for an object the encode cache
/// left.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CandidateRecord {
    /// The sandbox whose chain named it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    sandbox_id: String,
    /// The cut or compaction that produced or replaced it.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    operation_id: String,
}

/// What one maintenance pass did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MaintenanceReport {
    /// Cuts whose result was encoded.
    pub exported: usize,
    /// Cuts whose hold was released.
    pub released: usize,
    /// Accepted cuts whose hold or result is damaged for good.
    pub lost: usize,
    /// Cuts whose export failed or waits for its turn; tried again at the next pass.
    pub waiting: usize,
    /// Chains compacted.
    pub compacted: usize,
    /// Chains due whose window had fewer than two layers.
    pub unselectable: usize,
    /// Chains due whose compaction the maintenance ledger had no room for; tried again at the
    /// next pass.
    pub deferred: usize,
    /// Compactions refused or failed.
    pub refused: usize,
    /// Results of cuts stored in the origin.
    pub stored: usize,
    /// Compacted heads stored in the origin.
    pub published: usize,
    /// Objects retired from the publication store.
    pub retired: usize,
}

pub(crate) fn decode_head(row: &RootfsHeadRow) -> Result<HeadRecord> {
    row.body.decode::<HeadRecord>(HEADS).context(StoreSnafu)
}

fn chain_error(what: &'static str) -> impl FnOnce(agentrun_chains::ChainError) -> EngineError {
    move |source| ChainSnafu { what }.into_error(source)
}

pub(crate) fn publication(
    what: &'static str,
) -> impl FnOnce(agentrun_publication::PublicationError) -> EngineError {
    move |error| EngineError::Subsystem {
        subsystem: "publication store",
        what,
        error: BoxError::new(error),
        location: snafu::location!(),
    }
}

use snafu::IntoError as _;

/// The window a compaction of `document` rewrites: walked from the newest layer down while each
/// layer's object is held whole, before it passes [`WINDOW_LAYERS`] layers or [`WINDOW_BYTES`];
/// none where it spans fewer than two.
pub(crate) fn compaction_window(
    document: &DiskChainDocument,
    holds: impl Fn(&ObjectName, u64) -> bool,
) -> Option<std::ops::Range<usize>> {
    let end = document.lowers.len();
    let mut start = end;
    let mut bytes = 0u64;
    for lower in document.lowers.iter().rev() {
        if end - start >= WINDOW_LAYERS
            || bytes.saturating_add(lower.encoded_size) > WINDOW_BYTES
            || !holds(&lower.name, lower.encoded_size)
        {
            break;
        }
        bytes = bytes.saturating_add(lower.encoded_size);
        start -= 1;
    }
    (end - start >= 2).then_some(start..end)
}

/// Whether a chain of `depth` layers under `max_layer_depth` is due for compaction.
pub(crate) fn compaction_due(depth: usize, max_layer_depth: u16) -> bool {
    depth + COMPACTION_RESERVE >= depth_ceiling(max_layer_depth)
}

/// The publication store the node's encodes write: `published/` under the artifact root.
pub(crate) fn publication_store(
    settings: &crate::settings::EngineSettings,
) -> Result<PublicationStore> {
    PublicationStore::open(&publication_root(settings))
        .map_err(publication("open the publication store"))
}

/// The publication store's directory: `published/` under the artifact root.
pub(crate) fn publication_root(settings: &crate::settings::EngineSettings) -> std::path::PathBuf {
    settings
        .artifact_root
        .clone()
        .unwrap_or_else(|| settings.data_dir.join("artifacts"))
        .join(PUBLISHED_DIR)
}

impl<D: Driver + 'static> Engine<D> {
    /// The publication store the node's exports write.
    fn publication_store(&self) -> Result<PublicationStore> {
        publication_store(&self.core.settings)
    }

    fn encoder<'a>(
        store: &'a PublicationStore,
        compression: Compression,
        tenant: TenantId,
        producer: &'a str,
        stop: &'a Stop,
    ) -> DiskEncoder<'a> {
        DiskEncoder {
            store,
            compression,
            tenant,
            producer,
            stop,
            reserve: 0,
        }
    }

    /// One pass of the maintenance loop: the mend of captures cut short, the export of due cuts,
    /// the release of their holds, the compaction of chains near their ceiling, the storing of
    /// results and of compacted heads where `heads` stores them, and the retirement of objects
    /// nothing names.
    pub fn maintain(&self, heads: Option<&dyn HeadStore>) -> MaintenanceReport {
        let mut report = MaintenanceReport::default();
        if self.core.check_alive().is_err() {
            return report;
        }
        self.mend_rootfs_cuts(None, true);
        self.sample_host_bytes();
        let store = match self.publication_store() {
            Ok(store) => store,
            Err(error) => {
                tracing::warn!(%error, "the maintenance pass has no publication store");
                return report;
            }
        };
        self.export_due(&store, &mut report);
        self.release_exported(&mut report);
        self.drop_left_heads();
        self.compact_heads(&store, &mut report);
        if let Some(heads) = heads {
            self.store_results(&store, heads, &mut report);
            self.publish_heads(&store, heads, &mut report);
        }
        self.retire_objects(&store, &mut report);
        report
    }

    fn export_due(&self, store: &PublicationStore, report: &mut MaintenanceReport) {
        let mut rows = match rows_in(&self.core, phase::CAPTURED) {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(%error, "the captured root-disk checkpoints were not read");
                return;
            }
        };
        // Execution IDs are ordered by the time they were made, as text too.
        rows.sort_by_cached_key(|row| {
            let capture = &row.capture;
            (
                row.sandbox,
                capture.execution_id.clone(),
                capture.installs_revision,
            )
        });
        let mut behind = BTreeSet::new();
        for row in rows {
            let sandbox = row.sandbox;
            // Behind a cut that waits, so that no head is older than the one before it.
            if behind.contains(&sandbox) {
                report.waiting += 1;
                continue;
            }
            match self.export_cut(store, row) {
                Ok(Export::Encoded) => report.exported += 1,
                Ok(Export::Lost) => report.lost += 1,
                Ok(Export::Waiting) => {
                    report.waiting += 1;
                    behind.insert(sandbox);
                }
                Err((operation, error)) => {
                    report.waiting += 1;
                    behind.insert(sandbox);
                    tracing::warn!(%operation, %error, "a root-disk checkpoint's export failed; tried again at the next pass");
                }
            }
        }
    }

    /// Exports one captured cut: encode, record its objects, keep its result, and install its
    /// head where the sandbox is still at the captured execution.
    fn export_cut(
        &self,
        store: &PublicationStore,
        mut row: RootfsRow,
    ) -> std::result::Result<Export, (OperationId, EngineError)> {
        let core = &self.core;
        let operation = row.operation;
        let fail = |error: EngineError| (operation, error);
        let execution = ExecutionId::parse(&row.capture.execution_id)
            .map_err(|_| fail(EngineError::invalid("a cut row names no execution")))?;
        // Held shared across the encode and the head's install: reclamation waits for both.
        let Some(_activity) = store
            .encoding()
            .map_err(publication("take the store's activity lock"))
            .map_err(fail)?
        else {
            return Ok(Export::Waiting);
        };
        let (disk, _charge) = match self.encode_hold(store, &row) {
            Ok(Some(encoded)) => encoded,
            Ok(None) => return Ok(Export::Waiting),
            Err(error) => {
                let Some(damage) = damage_of_hold(core, &row) else {
                    return Err(fail(error));
                };
                self.lose_cut(&mut row, damage).map_err(fail)?;
                return Ok(Export::Lost);
            }
        };
        let head = HeadRecord::of(operation, &disk).map_err(fail)?;
        record_candidates(
            core,
            row.sandbox,
            operation,
            head.objects.iter().map(|o| o.name.clone()),
        )
        .map_err(fail)?;
        let revision = row.capture.installs_revision;
        let head_row = head.row(row.sandbox, execution, revision).map_err(fail)?;
        let referenced = referenced_copies(core, &row);
        // The sandbox does not leave its execution before the head is told of it.
        let _lock = core.lock(row.sandbox, Access::Mutate).map_err(fail)?;
        let left = !at_execution(core, row.sandbox, execution);
        let current = core
            .store
            .node()
            .read(|view| view.rootfs_head(&row.sandbox))
            .context(StoreSnafu)
            .map_err(fail)?;
        let refused = refuses_head(current.as_ref(), execution, revision, left);
        // What the head before it owned alone is nobody's from here on.
        let replaced = match &current {
            Some(current) if refused.is_none() => {
                let before = decode_head(current).map_err(fail)?.objects.into_iter();
                let mut alone = before.map(|object| object.name).collect::<BTreeSet<_>>();
                for object in &head.objects {
                    alone.remove(&object.name);
                }
                alone
            }
            _ => BTreeSet::new(),
        };
        let replaced = candidate_rows(row.sandbox, operation, core.now_ms(), replaced.into_iter())
            .map_err(fail)?;
        let mut result = CutResult::of(&head, referenced);
        result.no_head = refused.map(str::to_owned);
        row.capture.result = Some(result);
        row.moves_to(phase::RELEASING, core.now_ms());
        let releasing_row = row.encode().map_err(fail)?;
        let kept = core
            .store
            .node()
            .write(WriterUse::DiskRecords, |txn| {
                let still = txn
                    .rootfs_cut(&operation)?
                    .is_some_and(|stored| stored.phase == phase::CAPTURED);
                if !still {
                    return Ok(false);
                }
                let stands = refused.is_some()
                    || match &current {
                        None => txn.insert_rootfs_head(&head_row)?,
                        Some(current) => txn.swap_rootfs_head(
                            (&current.execution_id, current.revision),
                            &head_row,
                        )?,
                    };
                if stands {
                    txn.put_rootfs_cut(&releasing_row)?;
                    for candidate in &replaced {
                        txn.put_rootfs_object(candidate)?;
                    }
                }
                Ok(stands)
            })
            .context(StoreSnafu)
            .map_err(fail)?;
        if !kept {
            return Ok(Export::Waiting);
        }
        tracing::info!(sandbox = %row.sandbox, %operation, revision, no_head = refused, "a root-disk checkpoint is encoded");
        Ok(Export::Encoded)
    }

    /// Encodes a captured cut's hold into the publication store: over the chain its base is,
    /// referencing that chain's layers, where the hold keeps the chain's document; else over
    /// its base image, encoded as the chain's first layer. Answers none where the maintenance
    /// ledger has no room for it; the charge it answers is held until the result is recorded.
    fn encode_hold(
        &self,
        store: &PublicationStore,
        row: &RootfsRow,
    ) -> Result<Option<(EncodedDisk, Charge<'_>)>> {
        let core = &self.core;
        let (Some(hold), Some(head), Some(base)) =
            (&row.capture.hold, &row.capture.head, &row.capture.base)
        else {
            return Err(EngineError::invalid("a captured cut names no hold"));
        };
        let dir = core.hold_root(hold).holds().join(hold);
        let chain =
            DiskChain::from_head(&dir, head).map_err(chain_error("walk a held cut's chain"))?;
        let deltas: Vec<_> = chain.sealed().iter().map(|s| dir.join(&s.name)).collect();
        // The deltas' written bytes, staged and then kept as the encoded layer.
        let written = deltas
            .iter()
            .filter_map(|delta| std::fs::metadata(delta).ok())
            .fold(0u64, |sum, meta| {
                sum.saturating_add(meta.blocks().saturating_mul(512))
            });
        let need = Need {
            staging: written,
            output: written,
            pins: Vec::new(),
        };
        let charge = match core.ledger.background(&store.objects(), &need) {
            Ok(charge) => charge,
            Err(refused) => {
                tracing::debug!(operation = %row.operation, %refused, "a root-disk checkpoint's export waits for room");
                return Ok(None);
            }
        };
        let tenant = TenantId::parse(&row.capture.tenant_id)
            .map_err(|_| EngineError::invalid("a cut row names no tenant"))?;
        let compression = Compression::parse(&row.capture.compression)
            .map_err(|error| EngineError::invalid(error.to_string()))?;
        let producer = producer();
        let stop = Stop::new();
        let mut charge = charge;
        let encoder = Self::encoder(store, compression, tenant, &producer, &stop);
        let disk = match base {
            HeldBase::File { name } => encoder
                .local(LocalBase::Image(&dir.join(name)), &deltas)
                .map_err(publication("encode a held cut"))?,
            HeldBase::Chain { document, assembly } => {
                let document = read_document(&dir.join(document))
                    .map_err(publication("read a held chain document"))?;
                if chain_documents::assembly_text(document.assembly_digest().as_bytes())
                    != *assembly
                {
                    return Err(EngineError::invalid(
                        "a held chain document is of another assembly than its cut's",
                    ));
                }
                encoder
                    .local(LocalBase::Chain(&document), &deltas)
                    .map_err(publication("encode a held cut over its chain"))?
            }
        };
        charge.staged();
        Ok(Some((disk, charge)))
    }

    /// Releases the hold of each exported cut, and records what the node still owes for it.
    fn release_exported(&self, report: &mut MaintenanceReport) {
        let core = &self.core;
        let Ok(rows) = rows_in(core, phase::RELEASING) else {
            return;
        };
        for mut row in rows {
            if let Err(error) = release_hold(core, row.operation) {
                tracing::warn!(operation = %row.operation, %error, "a hold was not released; tried again at the next pass");
                continue;
            }
            let result = row.capture.result.as_ref();
            let is_stored = result.is_some_and(|result| result.location.is_some());
            let next = if is_stored {
                phase::SEALED
            } else {
                phase::ENCODED
            };
            row.moves_to(next, core.now_ms());
            if let Err(error) = put_row(core, &row) {
                tracing::warn!(operation = %row.operation, %error, "a released cut was not recorded; tried again at the next pass");
                continue;
            }
            report.released += 1;
        }
    }

    fn compact_heads(&self, store: &PublicationStore, report: &mut MaintenanceReport) {
        let heads = match self.core.store.node().read(|view| view.rootfs_heads()) {
            Ok(heads) => heads,
            Err(error) => {
                tracing::warn!(%error, "the heads were not read");
                return;
            }
        };
        for head in heads {
            match self.compact_head(store, &head) {
                Ok(Compaction::NotDue) => {}
                Ok(Compaction::Compacted) => report.compacted += 1,
                Ok(Compaction::Unselectable) => report.unselectable += 1,
                Ok(Compaction::Deferred) => report.deferred += 1,
                Err(error) => {
                    report.refused += 1;
                    tracing::warn!(sandbox = %head.sandbox_id, %error, "a chain's compaction failed");
                }
            }
        }
    }

    /// Compacts one head where it is due.
    fn compact_head(&self, store: &PublicationStore, head: &RootfsHeadRow) -> Result<Compaction> {
        let core = &self.core;
        let sandbox = head.sandbox_id;
        let running = core.row(&sandbox).is_some_and(|entry| {
            entry.state == NodeState::Running
                && entry.record.execution_id == Some(head.execution_id)
        });
        if !running {
            return Ok(Compaction::NotDue);
        }
        let record = decode_head(head)?;
        let document = record.document()?;
        if !compaction_due(document.lowers.len(), document.max_layer_depth) {
            return Ok(Compaction::NotDue);
        }
        if unfinished(core, sandbox)? {
            return Err(EngineError::invalid("a cut of the sandbox is not finished"));
        }
        let Some(window) = compaction_window(&document, |name, size| store.holds(name, size))
        else {
            return Ok(Compaction::Unselectable);
        };
        // Held shared across the encode and the head's install: reclamation waits for both.
        let Some(_activity) = store
            .encoding()
            .map_err(publication("take the store's activity lock"))?
        else {
            return Ok(Compaction::Deferred);
        };
        let tenant = record
            .objects
            .iter()
            .find_map(|object| match ObjectName::parse(&object.name) {
                Ok(ObjectName::Assigned(name)) => Some(name.tenant()),
                _ => None,
            })
            .ok_or_else(|| EngineError::invalid("a head owns no layer of its tenant"))?;
        let operation = OperationId::new_create();
        let producer = producer();
        let stop = Stop::new();
        let replaced: Vec<String> = document.lowers[window.clone()]
            .iter()
            .map(|lower| lower.name.to_string())
            .collect();
        // Staging twice the window's decoded size, its output once, the window's objects pinned;
        // held until the head is installed.
        let decoded = document.lowers[window.clone()]
            .iter()
            .fold(0u64, |sum, lower| sum.saturating_add(lower.layer_size));
        let need = Need {
            staging: decoded.saturating_mul(2),
            output: decoded,
            pins: document.lowers[window.clone()]
                .iter()
                .map(|lower| (lower.name.to_string(), lower.encoded_size))
                .collect(),
        };
        let mut charge = match core.ledger.background(&store.objects(), &need) {
            Ok(charge) => charge,
            Err(refused) => {
                tracing::debug!(%sandbox, %refused, "a chain's compaction waits for room");
                return Ok(Compaction::Deferred);
            }
        };
        let compacted = Self::encoder(
            store,
            core.settings.rootfs.compression,
            tenant,
            &producer,
            &stop,
        )
        .compact(&document, window)
        .map_err(publication("compact a chain"))?;
        // The window is rewritten: its staging is gone, its output held until the install.
        charge.staged();
        let mut next = HeadRecord::of(operation, &compacted)?;
        // The head's own objects: those that remain, then the new layer and document.
        let lowers: BTreeSet<String> = compacted
            .document
            .lowers
            .iter()
            .map(|lower| lower.name.to_string())
            .collect();
        let mut objects: Vec<HeadObject> = record
            .objects
            .iter()
            .filter(|object| lowers.contains(&object.name))
            .cloned()
            .collect();
        objects.append(&mut next.objects);
        next.objects = objects;
        // The origin's copies of what remains are its copies of the next head too.
        next.published = record.published.clone();
        record_candidates(
            core,
            sandbox,
            operation,
            next.objects.iter().map(|o| o.name.clone()),
        )?;
        let row = next.row(sandbox, head.execution_id, head.revision + 1)?;
        let _lock = core.lock(sandbox, Access::Mutate)?;
        if unfinished(core, sandbox)? {
            return Err(EngineError::invalid(
                "a cut of the sandbox was planned meanwhile",
            ));
        }
        let swapped = core
            .store
            .node()
            .write(WriterUse::DiskRecords, |txn| {
                txn.swap_rootfs_head((&head.execution_id, head.revision), &row)
            })
            .context(StoreSnafu)?;
        if !swapped {
            return Err(EngineError::invalid("the head moved meanwhile"));
        }
        // The replaced objects and the old document are candidates once nothing names them.
        let mut old = replaced;
        old.extend(record.objects.last().map(|object| object.name.clone()));
        record_candidates(core, sandbox, operation, old.into_iter())?;
        tracing::info!(%sandbox, revision = head.revision + 1, "a chain near its ceiling is compacted");
        Ok(Compaction::Compacted)
    }

    fn publish_heads(
        &self,
        store: &PublicationStore,
        heads: &dyn HeadStore,
        report: &mut MaintenanceReport,
    ) {
        let rows = match self.core.store.node().read(|view| view.rootfs_heads()) {
            Ok(rows) => rows,
            Err(error) => {
                tracing::warn!(%error, "the heads were not read");
                return;
            }
        };
        for row in rows {
            match self.publish_head(store, heads, &row) {
                Ok(true) => report.published += 1,
                Ok(false) => {}
                Err(error) => {
                    tracing::warn!(sandbox = %row.sandbox_id, %error, "a head was not published; tried again at the next pass");
                }
            }
        }
    }

    /// Stores one head in the origin where it does not hold its revision; answers whether it did.
    fn publish_head(
        &self,
        store: &PublicationStore,
        heads: &dyn HeadStore,
        row: &RootfsHeadRow,
    ) -> Result<bool> {
        let core = &self.core;
        let sandbox = row.sandbox_id;
        let record = decode_head(row)?;
        if record
            .published
            .as_ref()
            .is_some_and(|published| published.revision == row.revision)
            || unfinished(core, sandbox)?
            || self.owes_result(sandbox, &record.operation_id)?
        {
            return Ok(false);
        }
        // The document must be the head's, and every object it owns held at its size.
        let document = record.document()?;
        let Some(last) = record.objects.last() else {
            return Err(EngineError::invalid("a head owns no document"));
        };
        if ObjectName::Content(agentrun_identity::ObjectDigest::from_bytes(
            *document.identity().as_bytes(),
        ))
        .to_string()
            != last.name
        {
            return Err(EngineError::invalid(
                "a head's document is not the one it owns",
            ));
        }
        let earlier = known_copies(core, sandbox)?;
        let mut copies = BTreeMap::new();
        let mut location = String::new();
        for object in &record.objects {
            let name = ObjectName::parse(&object.name)
                .map_err(|_| EngineError::invalid("a head names an object of no name"))?;
            if !store.holds(&name, object.size) {
                return Err(EngineError::ArtifactUnavailable {
                    what: format!("the head's object {} is not held whole", object.name),
                    location: snafu::location!(),
                });
            }
            let copy = match earlier.get(&object.name) {
                Some(copy) => copy.clone(),
                None => {
                    let path = store.object_path(&name);
                    let copy = CopyId::new_v7().to_string();
                    let key = object_key(&object.name, &copy);
                    heads
                        .store(&key, &path, object.size, STORE_BOUND)
                        .map_err(|error| EngineError::Subsystem {
                            subsystem: "remote process",
                            what: "store a head's object",
                            error,
                            location: snafu::location!(),
                        })?;
                    copy
                }
            };
            location = object_key(&object.name, &copy);
            copies.insert(object.name.clone(), copy);
        }
        let mut published = record.clone();
        published.published = Some(PublishedHead {
            revision: row.revision,
            copies,
            location,
        });
        let next = published.row(sandbox, row.execution_id, row.revision)?;
        let _lock = core.lock(sandbox, Access::Mutate)?;
        let swapped = core
            .store
            .node()
            .write(WriterUse::DiskRecords, |txn| {
                txn.swap_rootfs_head((&row.execution_id, row.revision), &next)
            })
            .context(StoreSnafu)?;
        if swapped {
            tracing::info!(%sandbox, revision = row.revision, "a chain head is stored in the origin");
        }
        Ok(swapped)
    }

    /// Whether a retirement would have something to do now: a candidate past the orphan guard, a
    /// layer that only its encode named or an aged entry of the encode cache. It is asked before the store is held, so that an encode
    /// waits for no pass that takes nothing.
    fn retirement_is_due(&self, store: &PublicationStore, cutoff: i64) -> Result<bool> {
        let core = &self.core;
        let candidates = core
            .store
            .node()
            .read(|view| view.rootfs_objects_before(cutoff, 1))
            .context(StoreSnafu)?;
        if !candidates.is_empty() {
            return Ok(true);
        }
        let new = store
            .new_layers()
            .map_err(publication("list the new layers"))?;
        if !new.is_empty() {
            return Ok(true);
        }
        let entries = agentrun_publication::disk::cache_entries(store)
            .map_err(publication("list the encode cache"))?;
        if entries.iter().any(is_aged) {
            return Ok(true);
        }
        let left = store
            .left_half_made(HALF_MADE_KEPT)
            .map_err(publication("list what was left half made"))?;
        Ok(!left.is_empty())
    }

    /// Retires the candidates older than the orphan guard that no owner names, only while the
    /// maintenance ledger is idle: a running job may read an object no row names yet. It first
    /// ages the encode cache: see the module.
    pub(crate) fn retire_objects(&self, store: &PublicationStore, report: &mut MaintenanceReport) {
        let core = &self.core;
        let cutoff = core.now_ms().saturating_sub(
            i64::try_from(core.settings.orphan_age_guard.as_millis()).unwrap_or(i64::MAX),
        );
        let waits = |on: ReclaimWait, why: &str| core.retirement.waits(core.now_ms(), on, why);
        let failed = |what: &str, error: &dyn std::fmt::Display| {
            waits(ReclaimWait::Failed, &format!("{what}: {error}"));
        };
        match self.retirement_is_due(store, cutoff) {
            Ok(true) => {}
            Ok(false) => return core.retirement.waits_no_more(),
            Err(error) => return failed("whether objects are to be retired", &error),
        }
        // Asked before the store is held too: a job of the ledger may run for minutes.
        if !core.ledger.idle() {
            return waits(ReclaimWait::Maintenance, "a maintenance job runs");
        }
        // No encoder writes an object it has not named yet while this is held.
        let _activity = match store.reclaiming() {
            Ok(Some(activity)) => activity,
            Ok(None) => return waits(ReclaimWait::Encoding, "an encoder holds the store"),
            Err(error) => return failed("the store's activity lock", &error),
        };
        take_half_made(store);
        let owners = match core.gather_owners(Except::Nothing) {
            Ok(Gathered::Owners(owners)) => owners,
            Ok(Gathered::Waits(wait)) => return waits(wait.on, &wait.why),
            Err(error) => return failed("the owners of the store's objects", &error),
        };
        self.age_cache(store, &owners);
        self.take_new_layers(store);
        let candidates = match core
            .store
            .node()
            .read(|view| view.rootfs_objects_before(cutoff, RETIRE_BATCH))
        {
            Ok(candidates) => candidates,
            Err(error) => return failed("the candidates", &error),
        };
        core.retirement.waits_no_more();
        let mut taken = Vec::new();
        for candidate in candidates {
            let path = ObjectName::parse(&candidate.digest)
                .ok()
                .map(|name| object_path(&name));
            if let Some(path) = &path
                && !owners.names(path)
                && owned_by_unfinished(core, &candidate)
            {
                continue;
            }
            taken.push((candidate.digest, path));
        }
        let gone = core.take_unowned(
            store.root(),
            taken.iter().filter_map(|(_, path)| path.clone()),
            &owners,
        );
        report.retired += gone.removed.len();
        for (digest, path) in taken {
            // A candidate an owner names, or whose object is gone, is done with; one whose
            // removal failed stays for the next pass.
            let done = path
                .as_ref()
                .is_none_or(|path| owners.names(path) || !store.root().join(path).exists());
            if !done {
                continue;
            }
            if let Err(error) = core.store.node().write(WriterUse::DiskRecords, |txn| {
                txn.delete_rootfs_object(&digest)
            }) {
                tracing::warn!(object = %digest, %error, "a candidate was not dropped");
            }
        }
    }

    /// Records each layer that an encode named, and that no index entry names after it, as a
    /// candidate, and takes its note away. No encoder runs now, so each is what one left that
    /// failed or died, or the layer of a compaction, whose head names it.
    fn take_new_layers(&self, store: &PublicationStore) {
        let new = match store.new_layers() {
            Ok(new) if new.is_empty() => return,
            Ok(new) => new,
            Err(error) => {
                tracing::warn!(%error, "the new layers were not listed");
                return;
            }
        };
        let names = new
            .iter()
            .filter(|name| store.object_path(name).exists())
            .map(ToString::to_string)
            .collect();
        if let Err(error) = record_cache_candidates(&self.core, names) {
            tracing::warn!(%error, "the new layers were not recorded");
            return;
        }
        for name in &new {
            if let Err(error) = store.forget_new_layer(name) {
                tracing::warn!(layer = %name, %error, "the note of a new layer stays");
            }
        }
    }

    /// Ages the encode cache: each entry that nobody used for [`CACHE_KEPT`] records the object it
    /// names as a candidate (where it is not one already), then goes, and so does one whose object
    /// is gone. One whose object an owner names is kept for as long again: it takes no room of its
    /// own, and without it the next publication of the same delta would encode and send it again.
    fn age_cache(&self, store: &PublicationStore, owners: &Owners) {
        let core = &self.core;
        let entries = match agentrun_publication::disk::cache_entries(store) {
            Ok(entries) => entries,
            Err(error) => {
                tracing::warn!(%error, "the encode cache was not listed");
                return;
            }
        };
        let mut aged: Vec<_> = entries.into_iter().filter(is_aged).collect();
        aged.retain(|entry| {
            let owned = (entry.name.as_ref()).is_some_and(|name| owners.names(&object_path(name)));
            !(entry.held && owned && is_renewed(&entry.path))
        });
        if aged.is_empty() {
            return;
        }
        let names: BTreeSet<String> = aged
            .iter()
            .filter_map(|entry| entry.name.as_ref().map(ToString::to_string))
            .collect();
        if let Err(error) = record_cache_candidates(core, names) {
            tracing::warn!(%error, "the encode cache's objects were not recorded");
            return;
        }
        for entry in aged {
            if let Err(error) = std::fs::remove_file(&entry.path)
                && error.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!(path = %entry.path.display(), %error, "an encode cache entry was not pruned");
            }
        }
    }
}

/// The retirement that is due and does not come to run: since when, and on what it waits. The
/// store grows by every encode meanwhile, so it is told of at once where an operator has to act.
#[derive(Debug, Default)]
pub(crate) struct Retirement {
    waiting: Mutex<Option<Waiting>>,
}

#[derive(Debug)]
struct Waiting {
    since_ms: i64,
    why: String,
}

impl Retirement {
    /// A pass at `now_ms` took nothing, since it waits on `on`.
    fn waits(&self, now_ms: i64, on: ReclaimWait, why: &str) {
        let mut waiting = self.waiting.lock();
        let is_told = waiting.as_ref().is_some_and(|waiting| waiting.why == why);
        let since_ms = waiting.as_ref().map_or(now_ms, |waiting| waiting.since_ms);
        *waiting = Some(Waiting {
            since_ms,
            why: why.to_owned(),
        });
        let waited = u64::try_from(now_ms.saturating_sub(since_ms)).unwrap_or_default();
        for reason in ReclaimWait::ALL {
            let gauge = crate::metrics::METRICS
                .object_reclaim_waits_seconds
                .with(reason);
            let waited = if reason == on { waited } else { 0 };
            gauge.set_duration(std::time::Duration::from_millis(waited));
        }
        match on {
            // It passes by itself, by the end of what runs.
            ReclaimWait::Encoding | ReclaimWait::Maintenance => {
                tracing::debug!(%why, "the retirement of objects waits");
            }
            ReclaimWait::Unreadable | ReclaimWait::Failed if is_told => {}
            ReclaimWait::Unreadable | ReclaimWait::Failed => {
                tracing::warn!(%why, "no object of the publication store is deleted until this is mended");
            }
        }
    }

    /// A pass ran, or nothing is due.
    fn waits_no_more(&self) {
        if self.waiting.lock().take().is_none() {
            return;
        }
        for reason in ReclaimWait::ALL {
            crate::metrics::METRICS
                .object_reclaim_waits_seconds
                .with(reason)
                .set_duration(std::time::Duration::ZERO);
        }
    }
}

/// Whether the entry of the encode cache at `path` is as one used just now.
fn is_renewed(path: &Path) -> bool {
    let renewed = std::fs::File::options()
        .write(true)
        .open(path)
        .and_then(|entry| entry.set_modified(std::time::SystemTime::now()));
    if let Err(error) = &renewed {
        tracing::warn!(path = %path.display(), %error, "an encode cache entry was not renewed");
    }
    renewed.is_ok()
}

/// Removes what writers of `store` left half made more than [`HALF_MADE_KEPT`] ago. No writer runs
/// while the caller holds the store.
fn take_half_made(store: &PublicationStore) {
    let left = match store.left_half_made(HALF_MADE_KEPT) {
        Ok(left) => left,
        Err(error) => {
            tracing::warn!(%error, "what was left half made in the publication store was not listed");
            return;
        }
    };
    for path in left {
        let removed = if path.is_dir() {
            std::fs::remove_dir_all(&path)
        } else {
            std::fs::remove_file(&path)
        };
        match removed {
            Ok(()) => {
                tracing::info!(path = %path.display(), "a file left half made in the publication store was removed");
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "a file left half made in the publication store was not removed");
            }
        }
    }
}

/// Whether an entry of the encode cache serves nobody any more: it was kept for its whole hour
/// with no use, or its object is gone.
fn is_aged(entry: &agentrun_publication::disk::CacheEntry) -> bool {
    !entry.held || entry.used.elapsed().is_ok_and(|age| age >= CACHE_KEPT)
}

/// The names of the objects `heads` hold: each head's own and the lower layers its document
/// references. A head that does not read is an error: nothing says what it holds.
pub(crate) fn head_names(heads: &[RootfsHeadRow]) -> Result<BTreeSet<String>> {
    let mut named = BTreeSet::new();
    for head in heads {
        let unread = |error: EngineError| {
            let who = format!("the disk head of {}", head.sandbox_id);
            crate::entry::owners::unreadable(who, &error)
        };
        let record = decode_head(head).map_err(unread)?;
        let document = record.document().map_err(unread)?;
        named.extend(document.lowers.iter().map(|lower| lower.name.to_string()));
        named.extend(record.objects.into_iter().map(|object| object.name));
    }
    Ok(named)
}

/// How an export ended.
enum Export {
    /// The cut has its result.
    Encoded,
    Waiting,
    /// Its hold is damaged for good.
    Lost,
}

/// How a compaction ended.
enum Compaction {
    NotDue,
    Compacted,
    Unselectable,
    /// The maintenance ledger had no room for it.
    Deferred,
}

fn producer() -> String {
    format!("agentrun-node {}", env!("CARGO_PKG_VERSION"))
}

/// Whether `sandbox` is still at `execution`.
fn at_execution<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    execution: ExecutionId,
) -> bool {
    core.row(&sandbox)
        .is_some_and(|entry| entry.record.execution_id == Some(execution))
}

/// Whether `sandbox` has a cut not finished.
fn unfinished<D: Driver + 'static>(core: &Core<D>, sandbox: SandboxId) -> Result<bool> {
    Ok(rows_of(core, sandbox)?
        .iter()
        .any(|row| phase::PENDING.contains(&row.phase.as_str())))
}

/// Whether a candidate's producing cut is still unfinished: its objects are not yet installed.
fn owned_by_unfinished<D: Driver + 'static>(core: &Core<D>, candidate: &RootfsObjectRow) -> bool {
    let Ok(record) = candidate.body.decode::<CandidateRecord>(OBJECTS) else {
        return false;
    };
    let Ok(operation) = OperationId::parse(&record.operation_id) else {
        return false;
    };
    core.store
        .node()
        .read(|view| view.rootfs_cut(&operation))
        .ok()
        .flatten()
        .is_some_and(|row| phase::PENDING.contains(&row.phase.as_str()))
}

/// Records each of `names` as a candidate that no cut made, where it is not one already.
pub(crate) fn record_cache_candidates<D: Driver + 'static>(
    core: &Core<D>,
    names: BTreeSet<String>,
) -> Result<()> {
    let body = BodyCodec::json(OBJECTS, &CandidateRecord::default()).context(StoreSnafu)?;
    let now = core.now_ms();
    core.store
        .node()
        .write(WriterUse::DiskRecords, |txn| {
            for digest in &names {
                if txn.rootfs_object(digest)?.is_none() {
                    txn.put_rootfs_object(&RootfsObjectRow {
                        digest: digest.clone(),
                        recorded_at_ms: now,
                        body: body.clone(),
                    })?;
                }
            }
            Ok(())
        })
        .context(StoreSnafu)
}

/// The rows that make each of `names` a reclamation candidate of `operation` at `now_ms`.
pub(crate) fn candidate_rows(
    sandbox: SandboxId,
    operation: OperationId,
    now_ms: i64,
    names: impl Iterator<Item = String>,
) -> Result<Vec<RootfsObjectRow>> {
    let body = BodyCodec::json(
        OBJECTS,
        &CandidateRecord {
            sandbox_id: sandbox.to_string(),
            operation_id: operation.to_string(),
        },
    )
    .context(StoreSnafu)?;
    let rows = names.map(|digest| RootfsObjectRow {
        digest,
        recorded_at_ms: now_ms,
        body: body.clone(),
    });
    Ok(rows.collect())
}

/// Records each of `names` as a reclamation candidate of `operation`.
pub(crate) fn record_candidates<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
    operation: OperationId,
    names: impl Iterator<Item = String>,
) -> Result<()> {
    let rows = candidate_rows(sandbox, operation, core.now_ms(), names)?;
    core.store
        .node()
        .write(WriterUse::DiskRecords, |txn| {
            for row in &rows {
                txn.put_rootfs_object(row)?;
            }
            Ok(())
        })
        .context(StoreSnafu)
}

#[cfg(test)]
#[path = "maintenance.test.rs"]
pub(crate) mod tests;
