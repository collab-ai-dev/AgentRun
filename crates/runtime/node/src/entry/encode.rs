//! Memory encodes and their selected result, over the node's two stores.
//!
//! A checkpoint whose memory is still owed as a chain has a `memory_encodes` row in the node
//! database. Its encode commits one immutable selected result first and installs every other
//! place that names the chain from it:
//!
//! 1. Encode: the generation's objects under fresh names; nothing names them yet.
//! 2. Select, in one transaction of the node database: a `pending` row takes the result; a row
//!    already `selected` makes this encode adopt that result; no row writes nothing.
//! 3. Install the artifact projection: the artifact row's memory chain is set where empty,
//!    left where equal, repaired where another chain stands.
//! 4. Install the sandbox projection under the shard's writer, where the row is still paused
//!    at the checkpoint; where it moved on, nothing.
//! 5. Finish: the row is removed.
//!
//! Every step starts from the row and is idempotent, so a crash at any boundary (kill points
//! E1 to E4) leaves what the next caller completes: a `selected` row is installed and never
//! encoded again. One singleflight per artifact runs the encode: a caller that finds it running
//! waits for that run.
//!
//! A caller may hold the lock of the encode's sandbox while it waits for the flight, so nothing in
//! the flight waits for that lock: where another call has it, the row stays `selected`, and the
//! node's own pass over the rows ([`crate::entry::owed_encodes`]) finishes it later.

use std::future::Future;
use std::sync::Arc;

use agentrun_artifact_format::{MemoryChainDocument, ObjectName};
use agentrun_error::BoxError;
use agentrun_identity::{ArtifactId, ChainIdentity, OperationId, SandboxId};
use agentrun_node_store::{
    BodyCodec, EncodeOwner as RowOwner, MemoryEncodeRow, NodeState, SealGuard, Section, WriterUse,
};
use agentrun_publication::selected::{
    EncodeOwner, EncodeState, EncodeStores, PendingEncode, Projection, SelectedResult, Selection,
    Settled, settle,
};
use agentrun_publication::store::StoredObject;
use agentrun_vmm_driver::Driver;
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::engine::{Access, CheckpointRecord, Core, Engine};
use crate::entry::create::load_checkpoint;
use crate::error::{EngineError, Result, StoreSnafu};
use crate::kp;

/// The table an encode's record is encoded for.
const TABLE: &str = "memory_encodes";

/// One object of a selected result, as the row keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectedObject {
    /// The object's name.
    pub name: String,
    /// Its size.
    pub size: u64,
    /// Its media type.
    pub media_type: String,
}

/// A selected result as the row keeps it: the chain document's canonical text and its objects.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SelectedRecord {
    /// The chain document, as its canonical text.
    pub document: String,
    /// The objects it names.
    pub objects: Vec<SelectedObject>,
}

/// An encode's record: where it stands and, once selected, its result.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EncodeRecord {
    /// `pending`, `selected` or `installed`.
    pub state: String,
    /// The selected result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<SelectedRecord>,
    /// The chain the memory is one more generation of: a running handoff's rounds, which the
    /// held capture's diff completes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// When it was owed, in Unix milliseconds.
    #[serde(default)]
    pub owed_at_ms: i64,
}

impl EncodeRecord {
    /// A record no encode answered yet, owed at `owed_at_ms` as a generation of `parent`.
    pub fn owed(parent: Option<ChainIdentity>, owed_at_ms: i64) -> Self {
        EncodeRecord {
            state: "pending".to_owned(),
            selected: None,
            parent: parent.map(|chain| chain.to_string()),
            owed_at_ms,
        }
    }

    /// The chains it stands on and made: what an encode of it reads, and its selected result.
    pub(crate) fn chains(&self) -> impl Iterator<Item = ChainIdentity> {
        let selected = (self.selected.as_ref())
            .map(|result| ChainIdentity::of_bytes(result.document.as_bytes()));
        self.parent().into_iter().chain(selected)
    }

    /// Whether the node alone cannot settle it: it names no chain to encode over and holds no
    /// result, so only who owed it knows what to encode.
    pub(crate) fn waits_for_caller(&self) -> bool {
        self.selected.is_none() && self.parent().is_none()
    }

    /// The chain it is one more generation of.
    pub fn parent(&self) -> Option<ChainIdentity> {
        self.parent
            .as_deref()
            .and_then(|text| ChainIdentity::parse(text).ok())
    }
}

/// The chain a projection names: its document's identity.
fn projection(result: &SelectedResult) -> serde_json::Value {
    serde_json::json!({ "document": result.identity().to_string() })
}

/// The chain a memory chain projection names.
pub(crate) fn identity_of(value: &serde_json::Value) -> Option<ChainIdentity> {
    value
        .get("document")
        .and_then(serde_json::Value::as_str)
        .and_then(|text| ChainIdentity::parse(text).ok())
}

fn record_of(result: &SelectedResult) -> SelectedRecord {
    SelectedRecord::of(result)
}

impl SelectedRecord {
    /// The record the row keeps of `result`.
    pub fn of(result: &SelectedResult) -> SelectedRecord {
        SelectedRecord {
            document: String::from_utf8_lossy(result.document.bytes()).into_owned(),
            objects: result
                .objects
                .iter()
                .map(|object| SelectedObject {
                    name: object.name.to_string(),
                    size: object.size,
                    media_type: object.media_type.clone(),
                })
                .collect(),
        }
    }
}

fn result_of(record: &SelectedRecord) -> std::result::Result<SelectedResult, BoxError> {
    let document =
        MemoryChainDocument::decode(record.document.as_bytes()).map_err(BoxError::new)?;
    let objects = record
        .objects
        .iter()
        .map(|object| {
            Ok(StoredObject {
                name: ObjectName::parse(&object.name).map_err(BoxError::new)?,
                size: object.size,
                media_type: object.media_type.clone(),
            })
        })
        .collect::<std::result::Result<Vec<_>, BoxError>>()?;
    Ok(SelectedResult { document, objects })
}

fn boxed(error: EngineError) -> BoxError {
    BoxError::new(error)
}

/// The encodes running: one lock for each artifact, which a second caller waits on.
#[derive(Debug, Default)]
pub(crate) struct EncodeFlights {
    running: parking_lot::Mutex<ahash::AHashMap<ArtifactId, Arc<parking_lot::Mutex<()>>>>,
}

impl EncodeFlights {
    /// The flight of `artifact`, joined.
    pub(crate) fn enter(&self, artifact: ArtifactId) -> Arc<parking_lot::Mutex<()>> {
        Arc::clone(self.running.lock().entry(artifact).or_default())
    }

    /// Leaves the flight of `artifact`; the last to leave forgets it.
    pub(crate) fn leave(&self, artifact: ArtifactId, flight: &Arc<parking_lot::Mutex<()>>) {
        let mut running = self.running.lock();
        // This caller's handle and the map's are all that hold it.
        if Arc::strong_count(flight) <= 2 {
            running.remove(&artifact);
        }
    }
}

/// The node's stores as one encode's selected result reaches them.
struct NodeStores<'a, D: Driver + 'static> {
    core: &'a Arc<Core<D>>,
    operation: OperationId,
}

impl<D: Driver + 'static> NodeStores<'_, D> {
    fn row(&self, artifact: ArtifactId) -> Result<Option<MemoryEncodeRow>> {
        self.core
            .store
            .node()
            .read(|view| view.memory_encode(&artifact))
            .context(StoreSnafu)
    }

    fn pending_now(&self, artifact: ArtifactId) -> Result<Option<PendingEncode>> {
        let Some(row) = self.row(artifact)? else {
            return Ok(None);
        };
        let record = record_of_row(&row)?;
        let state = match record.state.as_str() {
            "pending" => EncodeState::Pending,
            "selected" => EncodeState::Selected,
            _ => EncodeState::Installed,
        };
        let selected = record
            .selected
            .as_ref()
            .map(result_of)
            .transpose()
            .map_err(|error| EngineError::ArtifactUnavailable {
                what: format!("the selected result of {artifact} does not decode: {error}"),
                location: snafu::location!(),
            })?;
        Ok(Some(PendingEncode {
            artifact_id: artifact,
            owner: match row.owner {
                RowOwner::Pause => EncodeOwner::Pause,
                RowOwner::ForkSource => EncodeOwner::ForkSource,
            },
            state,
            selected,
        }))
    }

    fn select_now(&self, artifact: ArtifactId, result: &SelectedResult) -> Result<Selection> {
        kp::kp_e1(&self.operation);
        let selected = record_of(result);
        let selection = self
            .core
            .store
            .node()
            .write(WriterUse::StepRecords, |txn| {
                let Some(mut row) = txn.memory_encode(&artifact)? else {
                    return Ok(Selection::Gone);
                };
                let mut record: EncodeRecord = row.body.decode(TABLE)?;
                if record.state == "pending" {
                    record.state = "selected".to_owned();
                    record.selected = Some(selected.clone());
                    row.body = BodyCodec::json(TABLE, &record)?;
                    txn.put_memory_encode(&row)?;
                    return Ok(Selection::Selected);
                }
                Ok(match &record.selected {
                    Some(theirs) => match result_of(theirs) {
                        Ok(theirs) => Selection::Adopted(Box::new(theirs)),
                        Err(_) => Selection::Selected,
                    },
                    None => Selection::Gone,
                })
            })
            .context(StoreSnafu)?;
        if selection == Selection::Selected {
            kp::kp_e2(&self.operation);
        }
        Ok(selection)
    }

    fn install_artifact_now(
        &self,
        artifact: ArtifactId,
        result: &SelectedResult,
    ) -> Result<Projection> {
        let wanted = projection(result);
        let identity = result.identity();
        let projected = self
            .core
            .store
            .node()
            .write(WriterUse::StepRecords, |txn| {
                let Some(mut row) = txn.artifact(&artifact)? else {
                    return Ok(Projection::Moved);
                };
                let mut record: CheckpointRecord = row.body.decode("artifacts")?;
                let projection = match record.memory_chain.as_ref().and_then(identity_of) {
                    None => Projection::Installed,
                    Some(held) if held == identity => return Ok(Projection::Equal),
                    Some(previous) => Projection::Repaired { previous },
                };
                record.memory_chain = Some(wanted.clone());
                row.body = BodyCodec::json("artifacts", &record)?;
                txn.put_artifact(&row)?;
                Ok(projection)
            })
            .context(StoreSnafu)?;
        kp::kp_e3(&self.operation);
        Ok(projected)
    }

    fn install_sandbox_now(
        &self,
        artifact: ArtifactId,
        sandbox: SandboxId,
        result: &SelectedResult,
    ) -> Result<Projection> {
        let core = self.core;
        // At once or not at all: whoever has the sandbox may wait for this encode.
        let now = std::time::Instant::now();
        let Some(_lock) = core.lock_until(sandbox, Access::Recovery, now)? else {
            return Ok(Projection::Busy);
        };
        let identity = result.identity();
        let Some(entry) = core.row(&sandbox) else {
            kp::kp_e4(&self.operation);
            return Ok(Projection::Moved);
        };
        let paused_here = entry.state == NodeState::Paused
            && entry
                .record
                .snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot.artifact_id == artifact);
        if !paused_here {
            kp::kp_e4(&self.operation);
            return Ok(Projection::Moved);
        }
        let held = entry
            .record
            .snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.memory_chain.as_ref())
            .and_then(|section| identity_of(section.value()));
        let projection = match held {
            None => Projection::Installed,
            Some(held) if held == identity => {
                kp::kp_e4(&self.operation);
                return Ok(Projection::Equal);
            }
            Some(previous) => Projection::Repaired { previous },
        };
        let mut draft = entry.to_draft();
        draft.updated_at_ms = core.now_ms();
        if let Some(snapshot) = draft.record.snapshot.as_mut() {
            snapshot.memory_chain = Section::new(projection_value(result));
        }
        core.commit(
            &self.operation,
            WriterUse::Step,
            sandbox,
            Some(draft),
            &[],
            None,
        )?;
        kp::kp_e4(&self.operation);
        Ok(projection)
    }

    fn finish_now(&self, artifact: ArtifactId) -> Result<()> {
        self.core
            .store
            .node()
            .write(WriterUse::StepRecords, |txn| {
                txn.delete_memory_encode(&artifact)?;
                Ok(())
            })
            .context(StoreSnafu)
    }
}

fn projection_value(result: &SelectedResult) -> serde_json::Value {
    projection(result)
}

/// The sandbox an encode's projection is installed in: the row's owner.
struct Owned<'a, D: Driver + 'static> {
    stores: NodeStores<'a, D>,
    sandbox: SandboxId,
}

impl<D: Driver + 'static> EncodeStores for Owned<'_, D> {
    fn pending(
        &self,
        artifact: ArtifactId,
    ) -> impl Future<Output = std::result::Result<Option<PendingEncode>, BoxError>> + Send {
        std::future::ready(self.stores.pending_now(artifact).map_err(boxed))
    }

    fn select(
        &self,
        artifact: ArtifactId,
        result: &SelectedResult,
    ) -> impl Future<Output = std::result::Result<Selection, BoxError>> + Send {
        std::future::ready(self.stores.select_now(artifact, result).map_err(boxed))
    }

    fn install_artifact(
        &self,
        artifact: ArtifactId,
        result: &SelectedResult,
    ) -> impl Future<Output = std::result::Result<Projection, BoxError>> + Send {
        std::future::ready(
            self.stores
                .install_artifact_now(artifact, result)
                .map_err(boxed),
        )
    }

    fn install_sandbox(
        &self,
        artifact: ArtifactId,
        result: &SelectedResult,
    ) -> impl Future<Output = std::result::Result<Projection, BoxError>> + Send {
        std::future::ready(
            self.stores
                .install_sandbox_now(artifact, self.sandbox, result)
                .map_err(boxed),
        )
    }

    fn finish(
        &self,
        artifact: ArtifactId,
    ) -> impl Future<Output = std::result::Result<(), BoxError>> + Send {
        std::future::ready(self.stores.finish_now(artifact).map_err(boxed))
    }
}

fn unavailable(what: String) -> EngineError {
    EngineError::ArtifactUnavailable {
        what,
        location: snafu::location!(),
    }
}

/// The record a row of an encode holds.
pub(crate) fn record_of_row(row: &MemoryEncodeRow) -> Result<EncodeRecord> {
    row.body.decode(TABLE).context(StoreSnafu)
}

/// Encodes the diff that `checkpoint`, a running handoff's held capture, holds as the last
/// generation of the rounds' chain `parent`, by the publisher that encoded the rounds.
fn encode_over_rounds<D: Driver + 'static>(
    core: &Core<D>,
    checkpoint: &CheckpointRecord,
    artifact: ArtifactId,
    parent: ChainIdentity,
) -> std::result::Result<SelectedResult, BoxError> {
    let directory = std::path::Path::new(&checkpoint.directory);
    // The capture holds only the pages written since the last round: without the rounds' chain its
    // memory is not whole.
    let layout = (core.driver.memory_diff_layout(directory))
        .map_err(|error| boxed(unavailable(format!("the diff of {artifact}: {error}"))))?
        .ok_or_else(|| {
            boxed(unavailable(format!(
                "{artifact} holds no diff over its rounds"
            )))
        })?;
    let chain = core
        .publication
        .encode_stop(&crate::subsystems::StopEncode {
            artifact,
            dir: directory,
            layout: &layout,
            cpu_template: &checkpoint.cpu_template,
            parent,
        })?;
    let store = crate::entry::maintenance::publication_store(&core.settings).map_err(boxed)?;
    let sealed = agentrun_publication::memory::sealed_chain(&store, chain, artifact)
        .map_err(BoxError::new)?;
    tracing::info!(%artifact, %parent, %chain, "a held capture's diff is encoded over its rounds");
    // A restore of the capture here, the last attempt of a handoff whose targets fail, maps an
    // image of this chain and never the diff: the build makes it from now, so that the fallback
    // finds it at once rather than a refusal that ends the move.
    core.flat_builds
        .note_whole(chain, checkpoint.sandbox_id.tenant(), directory);
    Ok(SelectedResult {
        document: sealed.document,
        objects: sealed.objects,
    })
}

/// Ends the encode a pause of `sandbox` owns, with its paused state: a kill or a resume.
pub(crate) fn end_pause_encode<D: Driver + 'static>(core: &Core<D>, sandbox: SandboxId) {
    let ended = core.store.node().write(WriterUse::StepRecords, |txn| {
        if let Some(row) = txn.pausing_encode(&sandbox)? {
            txn.delete_memory_encode(&row.artifact_id)?;
        }
        Ok(())
    });
    if let Err(error) = ended {
        // The reconcile drops an encode no row stands on.
        tracing::warn!(%sandbox, %error, "a pause's encode did not end with it");
    }
}

/// Owes the encode of the memory of `artifact`, a running handoff's held capture taken after
/// rounds, as one more generation of the rounds' chain `parent`: a pending row the pause owns,
/// written once. A reconcile takes a row away that neither the sandbox's row nor a sealing step
/// stands on, so the caller's step is `_sealing` before the row is written.
pub(crate) fn owe_encode_over<D: Driver + 'static>(
    core: &Core<D>,
    artifact: ArtifactId,
    sandbox: SandboxId,
    parent: ChainIdentity,
    _sealing: &SealGuard,
) -> Result<()> {
    owe(core, artifact, sandbox, RowOwner::Pause, Some(parent))
}

/// Writes the row of the encode of `artifact`, a generation of `parent` where one is named, once:
/// a row already there is left as it is.
fn owe<D: Driver + 'static>(
    core: &Core<D>,
    artifact: ArtifactId,
    sandbox: SandboxId,
    owner: RowOwner,
    parent: Option<ChainIdentity>,
) -> Result<()> {
    let record = EncodeRecord::owed(parent, core.now_ms());
    let body = BodyCodec::json(TABLE, &record).context(StoreSnafu)?;
    core.store
        .node()
        .write(WriterUse::StepRecords, |txn| {
            if txn.memory_encode(&artifact)?.is_some() {
                return Ok(());
            }
            // A sandbox has one pause at a time. The row of the one before stays where the sandbox
            // resumed, or left and came back, until the reconcile; that pause has ended, and a
            // refusal here would end the run whose guest this capture holds.
            if owner == RowOwner::Pause
                && let Some(before) = txn.pausing_encode(&sandbox)?
            {
                txn.delete_memory_encode(&before.artifact_id)?;
            }
            txn.put_memory_encode(&MemoryEncodeRow {
                artifact_id: artifact,
                sandbox_id: sandbox,
                owner,
                body: body.clone(),
            })
        })
        .context(StoreSnafu)
}

/// Polls a future that never waits (every store call above is answered at once) to its end.
fn at_once<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    loop {
        if let std::task::Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return output;
        }
        std::thread::yield_now();
    }
}

impl<D: Driver + 'static> Engine<D> {
    /// Owes the encode of `artifact`'s memory, owned by `sandbox` as `owner`: a pending row,
    /// written once; a row already there is left as it is.
    pub fn owe_memory_encode(
        &self,
        artifact: ArtifactId,
        sandbox: SandboxId,
        owner: agentrun_node_store::EncodeOwner,
    ) -> Result<()> {
        let core = &self.core;
        core.check_alive()?;
        owe(core, artifact, sandbox, owner, None)
    }

    /// The record of the encode of `artifact`, where the node owes one.
    fn owed_record(&self, artifact: ArtifactId) -> Result<Option<EncodeRecord>> {
        let row = self
            .core
            .store
            .node()
            .read(|view| view.memory_encode(&artifact))
            .context(StoreSnafu)?;
        row.map(|row| record_of_row(&row)).transpose()
    }

    /// The chain the pending encode of `artifact` is one more generation of, where a row owes
    /// one.
    pub(crate) fn pending_parent(&self, artifact: ArtifactId) -> Result<Option<ChainIdentity>> {
        Ok((self.owed_record(artifact)?).and_then(|record| record.parent()))
    }

    /// The chain of the memory of `artifact`, a held capture that a running handoff took after its
    /// rounds: the one its encode selected, encoded now where nobody did, else the one an earlier
    /// settle installed. None where neither is. The caller may hold the sandbox's lock.
    pub(crate) fn chain_over_rounds(&self, artifact: ArtifactId) -> Result<Option<ChainIdentity>> {
        let core = &self.core;
        let Some(record) = self.owed_record(artifact)? else {
            return self.installed_memory_chain(artifact);
        };
        if record.waits_for_caller() {
            return Ok(None);
        }
        let parent = record.parent();
        let checkpoint = load_checkpoint(core, &artifact)?;
        // No row names what the encode writes before it is selected: until then no reclaim of the
        // store runs.
        let store = crate::entry::maintenance::publication_store(&core.settings)?;
        let _encoding = match record.selected {
            Some(_) => None,
            None => Some(crate::entry::publish::encoding(&store).map_err(|error| {
                unavailable(format!("the memory encode of {artifact}: {error}"))
            })?),
        };
        let settled = self.settle_memory_encode(artifact, || match parent {
            Some(parent) => encode_over_rounds(core, &checkpoint, artifact, parent),
            None => Err(boxed(unavailable(format!(
                "the encode of {artifact} names no chain of rounds"
            )))),
        })?;
        match settled {
            Settled::Installed { result, .. } | Settled::Selected { result, .. } => {
                Ok(Some(result.identity()))
            }
            Settled::Gone => self.installed_memory_chain(artifact),
        }
    }

    /// Settles the encode of `artifact` from its row: encodes with `encoder` only where the
    /// row is `pending`, selects, installs both projections and removes the row. One run at a
    /// time per artifact: a caller that finds it running waits for that run's end and then
    /// settles from the row it left. Answers how it settled.
    pub fn settle_memory_encode(
        &self,
        artifact: ArtifactId,
        encoder: impl FnOnce() -> std::result::Result<SelectedResult, BoxError>,
    ) -> Result<Settled> {
        let core = &self.core;
        core.check_alive()?;
        let flight = core.encodes.enter(artifact);
        let running = flight.lock();
        let settled = self.settle_alone(artifact, encoder);
        drop(running);
        core.encodes.leave(artifact, &flight);
        settled
    }

    /// [`Engine::settle_memory_encode`] of a caller that runs alone for `artifact`.
    fn settle_alone(
        &self,
        artifact: ArtifactId,
        encoder: impl FnOnce() -> std::result::Result<SelectedResult, BoxError>,
    ) -> Result<Settled> {
        let core = &self.core;
        let stores = NodeStores {
            core,
            operation: OperationId::new_create(),
        };
        let Some(row) = stores.row(artifact)? else {
            return Ok(Settled::Gone);
        };
        let owned = Owned {
            stores,
            sandbox: row.sandbox_id,
        };
        let settled = at_once(settle(&owned, artifact, || {
            std::future::ready(encoder().map_err(|source| {
                agentrun_publication::PublicationError::Encoder {
                    source,
                    location: snafu::location!(),
                }
            }))
        }));
        settled.map_err(|error| unavailable(format!("the memory encode of {artifact}: {error}")))
    }

    /// The memory chain the artifact row of `artifact` names, once an encode installed it.
    pub fn installed_memory_chain(&self, artifact: ArtifactId) -> Result<Option<ChainIdentity>> {
        let record = load_checkpoint(&self.core, &artifact)?;
        Ok(record.memory_chain.as_ref().and_then(identity_of))
    }

    /// The memory chain the row of `sandbox` names for its checkpoint, once an encode installed
    /// it there.
    pub fn sandbox_memory_chain(&self, sandbox: SandboxId) -> Option<ChainIdentity> {
        self.core
            .row(&sandbox)?
            .record
            .snapshot
            .as_ref()?
            .memory_chain
            .as_ref()
            .and_then(|section| identity_of(section.value()))
    }

    /// The pending encodes the node owes.
    pub fn pending_memory_encodes(&self) -> Result<Vec<MemoryEncodeRow>> {
        self.core
            .store
            .node()
            .read(|view| view.memory_encodes())
            .context(StoreSnafu)
    }
}

#[cfg(test)]
#[path = "encode.test.rs"]
mod tests;
