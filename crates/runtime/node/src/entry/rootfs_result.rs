//! What an accepted root-disk checkpoint comes to. Its capture was answered with success, so the
//! node owes its result whatever becomes of the sandbox: the cut's row keeps the result from the
//! transaction that ends the capture until the origin holds it, and owns its objects meanwhile.
//! A sandbox's head is another thing: it names the current disk of an execution, and a result
//! becomes one only while the sandbox is still at the captured execution.
//!
//! An object's copy is chosen and recorded before its upload begins, and the end of each upload is
//! recorded: a stop between two of them costs the one that ran, and it goes on under the same key.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use agentrun_artifact_format::{DiskChainDocument, ObjectName};
use agentrun_chains::{ChainError, DiskChain};
use agentrun_identity::{CopyId, OperationId, SandboxId};
use agentrun_node_store::{RootfsHeadRow, WriterUse};
use agentrun_publication::store::PublicationStore;
use agentrun_vmm_driver::Driver;
use serde::{Deserialize, Serialize};
use snafu::ResultExt as _;

use crate::engine::{Core, Engine};
use crate::entry::maintenance::{
    HeadObject, HeadRecord, HeadStore, MaintenanceReport, PublishedHead, STORE_BOUND,
    candidate_rows, decode_head,
};
use crate::entry::owners::object_path;
use crate::entry::rootfs_cut::{
    HeldBase, RootfsRow, phase, put_row, release_hold, rows_in, rows_of,
};
use crate::error::{EngineError, Result, StoreSnafu};
use crate::subsystems::chain_documents::{self, LayerCopies};

/// The result of a cut, in its row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct CutResult {
    /// The chain document, as its canonical text; none once the origin holds it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document: Option<String>,
    /// The objects of the result, its document last.
    pub objects: Vec<ResultObject>,
    /// The copies that the origin holds of the layers that the document references and the result
    /// does not own, by their names; those that the node was told.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub referenced: BTreeMap<String, String>,
    /// Why it became no head; none where it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub no_head: Option<String>,
    /// The document's key in the origin, once every object is there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<String>,
}

/// An object of a result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResultObject {
    /// Its name.
    pub name: String,
    /// Its encoded size.
    pub size: u64,
    /// The copy it is stored as, chosen before its upload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy: Option<String>,
    /// Whether the origin has the copy.
    #[serde(default)]
    pub stored: bool,
}

impl ResultObject {
    fn key(&self) -> Option<String> {
        let copy = self.copy.as_ref()?;
        Some(object_key(&self.name, copy))
    }
}

/// The key of the copy `copy` of the object `name`.
pub(crate) fn object_key(name: &str, copy: &str) -> String {
    format!("objects/{name}.{copy}")
}

impl CutResult {
    /// The result that `head` records.
    pub(crate) fn of(head: &HeadRecord, referenced: BTreeMap<String, String>) -> Self {
        let object = |object: &HeadObject| ResultObject {
            name: object.name.clone(),
            size: object.size,
            copy: None,
            stored: false,
        };
        CutResult {
            document: Some(head.document.clone()),
            objects: head.objects.iter().map(object).collect(),
            referenced,
            no_head: None,
            location: None,
        }
    }

    /// The names of what the result holds in the publication store: its own objects, and the
    /// layers its document references. Nothing once the origin has it.
    pub(crate) fn held(&self) -> Result<BTreeSet<String>> {
        let Some(document) = &self.document else {
            return Ok(BTreeSet::new());
        };
        let document = DiskChainDocument::decode(document.as_bytes()).map_err(|error| {
            EngineError::invalid(format!("a cut's chain document does not decode: {error}"))
        })?;
        let lowers = document.lowers.iter().map(|lower| lower.name.to_string());
        let own = self.objects.iter().map(|object| object.name.clone());
        Ok(lowers.chain(own).collect())
    }

    /// The copies that the origin has of the result's own objects.
    fn copies(&self) -> impl Iterator<Item = (String, String)> + '_ {
        let stored = self.objects.iter().filter(|object| object.stored);
        stored.filter_map(|object| Some((object.name.clone(), object.copy.clone()?)))
    }
}

/// Whether a result becomes its sandbox's head: `current` is the head that stands, `left` says
/// that the sandbox is at the captured execution no more. Answers why it does not. An earlier cut
/// is never unfinished here, so any lower revision is an older disk.
pub(crate) fn refuses_head(
    current: Option<&RootfsHeadRow>,
    execution: agentrun_identity::ExecutionId,
    revision: u64,
    left: bool,
) -> Option<&'static str> {
    if left {
        return Some("the sandbox left the captured execution");
    }
    current
        .is_some_and(|head| (head.execution_id, head.revision) >= (execution, revision))
        .then_some("a newer disk of the sandbox is its head")
}

/// The copies that the origin has of the layers of the chain that a cut's base is.
pub(crate) fn referenced_copies<D: Driver + 'static>(
    core: &Core<D>,
    row: &RootfsRow,
) -> BTreeMap<String, String> {
    let known = || {
        let Some(HeldBase::Chain { assembly, .. }) = &row.capture.base else {
            return None;
        };
        let assembly = chain_documents::assembly_bytes(assembly)?;
        let data_dir = &core.settings.data_dir;
        let document = chain_documents::told(data_dir, &assembly)?;
        let origin = core.settings.durable_origin.as_deref()?;
        match chain_documents::layer_copies(data_dir, &assembly, &document, origin) {
            LayerCopies::Known(copies) => Some(copies),
            LayerCopies::Elsewhere | LayerCopies::Unknown => None,
        }
    };
    let copies = known().unwrap_or_default().into_iter();
    copies
        .map(|copy| (copy.name.to_string(), copy.copy.to_string()))
        .collect()
}

/// The copies that the origin has of objects that a result or the head of `sandbox` names, by the
/// objects' names. An object that two of them name is sent once.
pub(crate) fn known_copies<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
) -> Result<BTreeMap<String, String>> {
    let mut known = BTreeMap::new();
    for row in rows_of(core, sandbox)? {
        known.extend(row.capture.result.iter().flat_map(CutResult::copies));
    }
    let head = core.store.node().read(|view| view.rootfs_head(&sandbox));
    if let Some(head) = head.context(StoreSnafu)? {
        let published = decode_head(&head)?.published;
        known.extend(published.into_iter().flat_map(|head| head.copies));
    }
    Ok(known)
}

/// The copy that each object of the results of `sandbox` is stored as, or is to be: the results
/// that wait for an origin that is down name the same layers, each of which has one key.
fn chosen_copies<D: Driver + 'static>(
    core: &Core<D>,
    sandbox: SandboxId,
) -> Result<BTreeMap<String, String>> {
    let rows = rows_of(core, sandbox)?.into_iter();
    let objects = rows.flat_map(|row| row.capture.result.map(|result| result.objects));
    let copies = objects.flatten();
    Ok(copies
        .filter_map(|object| Some((object.name, object.copy?)))
        .collect())
}

/// Why the hold of the captured cut `row` can never be encoded; none where it is whole, and where
/// that cannot be said now: a disk that does not answer proves nothing.
pub(crate) fn damage_of_hold<D: Driver + 'static>(
    core: &Core<D>,
    row: &RootfsRow,
) -> Option<String> {
    let (Some(hold), Some(head), Some(base)) =
        (&row.capture.hold, &row.capture.head, &row.capture.base)
    else {
        return Some("the cut's row names no hold".to_owned());
    };
    let dir = core.hold_root(hold).holds().join(hold);
    let chain = match DiskChain::from_head(&dir, head) {
        Ok(chain) => chain,
        Err(error) => {
            return is_damage(&error).then(|| format!("its chain does not read: {error}"));
        }
    };
    for sealed in chain.sealed() {
        if let Err(error) = crate::entry::rootfs_cut::sealed_map(&dir.join(&sealed.name)) {
            let damage = || format!("the sealed delta {} does not read: {error}", sealed.name);
            return is_damaged_file(&error).then(damage);
        }
    }
    match base {
        HeldBase::File { name } => is_missing(&dir.join(name)).then(|| format!("{name} is gone")),
        HeldBase::Chain { document, assembly } => match std::fs::read(dir.join(document)) {
            Ok(bytes) => {
                let read = DiskChainDocument::decode(&bytes).ok();
                let is_its_base = read.is_some_and(|document| {
                    let digest = document.assembly_digest();
                    chain_documents::assembly_text(digest.as_bytes()) == *assembly
                });
                (!is_its_base).then(|| format!("{document} is not the chain of {assembly}"))
            }
            Err(error) => (error.kind() == NOT_FOUND).then(|| format!("{document} is gone")),
        },
    }
}

const NOT_FOUND: std::io::ErrorKind = std::io::ErrorKind::NotFound;

fn is_missing(path: &Path) -> bool {
    std::fs::metadata(path).is_err_and(|error| error.kind() == NOT_FOUND)
}

/// Whether `error` says that a chain's files are not what was held, and not that they cannot be
/// read now.
fn is_damage(error: &ChainError) -> bool {
    match error {
        ChainError::Format { .. } | ChainError::Name { .. } | ChainError::Refused { .. } => true,
        ChainError::Delta { source, .. } => is_damaged_file(source),
        ChainError::Io { error, .. } => error.kind() == NOT_FOUND,
        _ => false,
    }
}

fn is_damaged_file(error: &agentrun_cow::EngineError) -> bool {
    use agentrun_cow::EngineError as Fault;
    match error {
        Fault::Format { .. } | Fault::File { .. } | Fault::Short { .. } => true,
        Fault::Io { error, .. } | Fault::PathIo { error, .. } => error.kind() == NOT_FOUND,
        _ => false,
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Records that the accepted cut `row` has no result and never will, for `reason`.
    pub(crate) fn lose_cut(&self, row: &mut RootfsRow, reason: String) -> Result<()> {
        let core = &self.core;
        if let Err(error) = release_hold(core, row.operation) {
            tracing::warn!(operation = %row.operation, %error, "the hold of a lost cut stays; the lifecycle sweep removes it");
        }
        tracing::error!(sandbox = %row.sandbox, operation = %row.operation, %reason, "an accepted root-disk checkpoint is lost");
        row.capture.reason = Some(reason);
        row.capture.result = None;
        row.moves_to(phase::LOST, core.now_ms());
        put_row(core, row)
    }

    /// Stores each result that the origin does not hold yet. One that fails is tried again at the
    /// next pass, and stops no other.
    pub(crate) fn store_results(
        &self,
        store: &PublicationStore,
        origin: &dyn HeadStore,
        report: &mut MaintenanceReport,
    ) {
        for owing in [phase::RELEASING, phase::ENCODED] {
            let rows = match rows_in(&self.core, owing) {
                Ok(rows) => rows,
                Err(error) => {
                    tracing::warn!(%error, "the results of root-disk checkpoints were not read");
                    return;
                }
            };
            for row in rows {
                let operation = row.operation;
                match self.store_result(store, origin, row) {
                    Ok(Stored::Whole) => report.stored += 1,
                    Ok(Stored::NothingOwed) => {}
                    Ok(Stored::Lost) => report.lost += 1,
                    Err(error) => {
                        tracing::warn!(%operation, %error, "a root-disk checkpoint's result was not stored; tried again at the next pass");
                    }
                }
            }
        }
    }

    fn store_result(
        &self,
        store: &PublicationStore,
        origin: &dyn HeadStore,
        mut row: RootfsRow,
    ) -> Result<Stored> {
        let core = &self.core;
        let Some(mut result) = row.capture.result.take() else {
            return Ok(Stored::NothingOwed);
        };
        if result.location.is_some() {
            return Ok(Stored::NothingOwed);
        }
        let gone = result.objects.iter().find(|object| {
            let name = ObjectName::parse(&object.name);
            !object.stored && name.is_ok_and(|name| is_missing(&store.object_path(&name)))
        });
        if let Some(gone) = gone {
            let reason = format!("its object {} is gone from the store", gone.name);
            self.lose_cut(&mut row, reason)?;
            return Ok(Stored::Lost);
        }
        // Every copy is on record before the first upload: one that a stop cuts short goes on
        // under its key, and leaves no other behind.
        let known = known_copies(core, row.sandbox)?;
        let chosen = chosen_copies(core, row.sandbox)?;
        for object in result.objects.iter_mut().filter(|o| !o.stored) {
            let held = known.get(&object.name);
            let copy = object.copy.take();
            let copy = copy
                .or_else(|| held.or_else(|| chosen.get(&object.name)).cloned())
                .unwrap_or_else(|| CopyId::new_v7().to_string());
            object.stored = held == Some(&copy);
            object.copy = Some(copy);
        }
        row.capture.result = Some(result.clone());
        put_row(core, &row)?;
        for at in 0..result.objects.len() {
            let object = &mut result.objects[at];
            if object.stored {
                continue;
            }
            store_object(store, origin, object)?;
            object.stored = true;
            row.capture.result = Some(result.clone());
            put_row(core, &row)?;
        }
        let location = result.objects.last().and_then(ResultObject::key);
        let location = location.ok_or_else(|| EngineError::invalid("a result has no document"))?;
        let published = PublishedHead {
            revision: row.capture.installs_revision,
            copies: result.copies().collect(),
            location: location.clone(),
        };
        // From here on the origin's objects are the result, and the store's are nobody's but the
        // head's.
        let own = result.objects.iter().map(|object| object.name.clone());
        let candidates = candidate_rows(row.sandbox, row.operation, core.now_ms(), own)?;
        result.document = None;
        result.location = Some(location);
        row.capture.result = Some(result);
        if row.phase == phase::ENCODED {
            row.moves_to(phase::SEALED, core.now_ms());
        }
        let encoded = row.encode()?;
        core.store
            .node()
            .write(WriterUse::DiskRecords, |txn| {
                txn.put_rootfs_cut(&encoded)?;
                for candidate in &candidates {
                    txn.put_rootfs_object(candidate)?;
                }
                Ok(())
            })
            .context(StoreSnafu)?;
        self.publish_head_of(&row, published)?;
        tracing::info!(sandbox = %row.sandbox, operation = %row.operation, "a root-disk checkpoint is stored in the origin");
        Ok(Stored::Whole)
    }

    /// Records in the head that the cut `row` installed, where it still stands, what the origin
    /// holds of it.
    fn publish_head_of(&self, row: &RootfsRow, published: PublishedHead) -> Result<()> {
        let core = &self.core;
        let head = core
            .store
            .node()
            .read(|view| view.rootfs_head(&row.sandbox))
            .context(StoreSnafu)?;
        let Some(head) = head else {
            return Ok(());
        };
        let mut record = decode_head(&head)?;
        if record.operation_id != row.operation.to_string() {
            return Ok(());
        }
        record.published = Some(published);
        let next = record.row(row.sandbox, head.execution_id, head.revision)?;
        core.store
            .node()
            .write(WriterUse::DiskRecords, |txn| {
                txn.swap_rootfs_head((&head.execution_id, head.revision), &next)
            })
            .context(StoreSnafu)?;
        Ok(())
    }

    /// Whether the origin is still owed the result of the cut `operation`: its head has nothing to
    /// store of its own.
    pub(crate) fn owes_result(&self, sandbox: SandboxId, operation: &str) -> Result<bool> {
        let owed = |row: &RootfsRow| {
            let result = row.capture.result.as_ref();
            row.operation.to_string() == operation && result.is_some_and(|r| r.location.is_none())
        };
        Ok(rows_of(&self.core, sandbox)?.iter().any(owed))
    }

    /// Drops the head of each sandbox that the node has no row of any more, and leaves its objects
    /// to the retirement: it named the current disk of nothing.
    pub(crate) fn drop_left_heads(&self) {
        let core = &self.core;
        let heads = match core.store.node().read(|view| view.rootfs_heads()) {
            Ok(heads) => heads,
            Err(error) => {
                tracing::warn!(%error, "the heads were not read");
                return;
            }
        };
        for head in heads {
            let sandbox = head.sandbox_id;
            if core.row(&sandbox).is_some() {
                continue;
            }
            if let Err(error) = self.drop_head(&head) {
                tracing::warn!(%sandbox, %error, "the head of a sandbox that is gone stays; tried again at the next pass");
            }
        }
    }

    fn drop_head(&self, head: &RootfsHeadRow) -> Result<()> {
        let core = &self.core;
        let record = decode_head(head)?;
        let operation = OperationId::parse(&record.operation_id)
            .map_err(|_| EngineError::invalid("a head names no operation"))?;
        let own = record.objects.into_iter().map(|object| object.name);
        let candidates = candidate_rows(head.sandbox_id, operation, core.now_ms(), own)?;
        core.store
            .node()
            .write(WriterUse::DiskRecords, |txn| {
                txn.delete_rootfs_head(&head.sandbox_id)?;
                for candidate in &candidates {
                    txn.put_rootfs_object(candidate)?;
                }
                Ok(())
            })
            .context(StoreSnafu)
    }

    /// Forgets each cut that ended before `cutoff_ms`: nobody asks for its outcome any more.
    pub(crate) fn forget_ended_cuts(&self, cutoff_ms: i64) {
        let core = &self.core;
        for ended in phase::ENDED {
            let rows = match rows_in(core, ended) {
                Ok(rows) => rows,
                Err(error) => {
                    tracing::warn!(%error, "the ended root-disk checkpoints were not read");
                    return;
                }
            };
            let old = rows
                .iter()
                .filter(|row| row.capture.changed_at_ms < cutoff_ms);
            for row in old {
                let forgotten = core.store.node().write(WriterUse::DiskRecords, |txn| {
                    txn.delete_rootfs_cut(&row.operation)
                });
                if let Err(error) = forgotten {
                    tracing::warn!(operation = %row.operation, %error, "an ended root-disk checkpoint was not forgotten");
                }
            }
        }
    }
}

/// How the storing of a result ended.
enum Stored {
    Whole,
    NothingOwed,
    Lost,
}

/// Uploads `object` as the copy that its record names.
fn store_object(
    store: &PublicationStore,
    origin: &dyn HeadStore,
    object: &ResultObject,
) -> Result<()> {
    let name = ObjectName::parse(&object.name)
        .map_err(|_| EngineError::invalid("a result names an object of no name"))?;
    if !store.holds(&name, object.size) {
        return Err(EngineError::ArtifactUnavailable {
            what: format!("the object {} is not held whole", object.name),
            location: snafu::location!(),
        });
    }
    let key = object.key();
    let key = key.ok_or_else(|| EngineError::invalid("an object has no copy to be stored as"))?;
    origin
        .store(&key, &store.object_path(&name), object.size, STORE_BOUND)
        .map_err(|error| EngineError::Subsystem {
            subsystem: "remote process",
            what: "store an object of a root-disk checkpoint",
            error,
            location: snafu::location!(),
        })
}

/// The paths in the publication store of what the result of the cut `row` holds.
pub(crate) fn result_paths(row: &RootfsRow) -> Result<BTreeSet<String>> {
    let Some(result) = &row.capture.result else {
        return Ok(BTreeSet::new());
    };
    let names = result.held()?.into_iter();
    let paths = names.map(|name| {
        let name = ObjectName::parse(&name)
            .map_err(|_| EngineError::invalid("a result names an object of no name"))?;
        Ok(object_path(&name))
    });
    paths.collect()
}

#[cfg(test)]
#[path = "rootfs_result.test.rs"]
mod tests;
