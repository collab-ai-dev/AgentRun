//! A create that restores a checkpoint the node does not hold, and the publication steps of a
//! checkpoint it holds, both through the remote process.
//!
//! A restore of a checkpoint not held locally fetches the checkpoint's closure from the durable
//! origin into a staging directory within the create's budget, places it under `snapshots/`,
//! records it in the node database, then runs the create by restore over it: a crash after the
//! fetch leaves a closure no row stands on, which the restart's reconcile and the sweep remove,
//! and a redelivery fetches it again. A checkpoint the node holds restores as it is.
//!
//! A disk the publication stores as a chain is laid out under the placed closure before the
//! closure is recorded: the image of its lowest layers (from the decoded store, else fetched
//! into it, else holes) and one sealed delta of the layers above, read through the chain reader
//! from the objects the node's publication store holds, else from the origin. Memory the
//! publication stores as a chain, on a node whose remote process serves no memory device, is
//! decoded by the remote process into the file the chain stands for before the closure is placed.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use agentrun_artifact_format::{DiskChainDocument, MemoryChainDocument};
use agentrun_domain::{BootShape, Size};
use agentrun_identity::{ArtifactId, ObjectDigest, OperationId, SandboxId, TenantId};
use agentrun_launch::{Refusal, RefusalCode, RefusalSubject};
use agentrun_node_channel::records::backing::Grant;
use agentrun_publication::ChainBase;
use agentrun_vmm_driver::Driver;

use crate::engine::ObjectRead;
use crate::engine::{CheckpointRecord, Core, Engine, SNAPSHOT_KIND};
use crate::entry::capture::{place, prepare_staging, record_checkpoint, remove_checkpoint};
use crate::entry::create::load_checkpoint;
use crate::entry::decoded;
use crate::entry::disk_settle::{ClosureWait, whole_in};
use crate::entry::round_disk;
use crate::entry::{CreateOutcome, CreateRequest, RootSet, StartOptions, StartSource};
use crate::error::{EngineError, Result};
use crate::kp;
use crate::restore::describe;
use crate::subsystems::{
    CancelFlag, FetchPurpose, PublishedDisk, RemoteFile, SERVED_CLOSURE, ServedChain,
    ServedClosure, ServedDisk, chain_documents,
};

/// A served memory chain a node that serves no memory device decodes into the closure's file.
struct LaidMemory<'a> {
    served: &'a ServedClosure,
    chain: &'a ServedChain,
    document: MemoryChainDocument,
    file: &'a str,
}

/// A checkpoint as its authorized descriptor names it: what the node fetches, and what its
/// record keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteCheckpoint {
    /// The checkpoint.
    pub artifact_id: ArtifactId,
    /// The sandbox it captured.
    pub source_sandbox: SandboxId,
    /// The closure's files: the backend's checkpoint files and each disk's image.
    pub files: Vec<RemoteFile>,
    /// The template the captured sandbox started from.
    pub template: Option<String>,
    /// The boot shape every checkpoint of the VM keeps.
    pub boot_shape: BootShape,
    /// The size at the capture.
    pub size: Size,
    /// The writable disk, in MiB.
    pub disk_mib: u64,
    /// The guest holds a `before_checkpoint` hook.
    pub before_checkpoint: bool,
    /// The guest holds an `after_restore` hook.
    pub after_restore: bool,
    /// The agent's wire major.
    pub agent_wire: u32,
    /// The CPU template the captured run started as.
    pub cpu_template: String,
    /// The startup checkpoint whose memory lies under this one's, as its descriptor names it.
    pub memory_base: Option<ArtifactId>,
    /// The closure's files whose bytes the start already holds (what a publication root
    /// carries): written in place, never fetched.
    pub carried: Vec<CarriedFile>,
    /// The closure's VMM checkpoint manifest, whose paths a publication wrote under the
    /// artifact's placeholder: each is laid out under the placed directory again.
    pub manifest_file: Option<String>,
    /// What the remote process serves the closure from, where its publication stores its
    /// memory or a disk as a chain: each restore of the closure opens backings of them.
    pub served: Option<ServedClosure>,
    /// The closure's files a served chain stands for, each laid out as a hole of its size.
    pub holes: Vec<(String, u64)>,
    /// The checkpoint's toolkit mounts, export path and exports, as its root carries them.
    pub toolkits: Option<crate::entry::toolkits::ToolkitStart>,
    /// The image-reads document the root names, with the key of its copy
    /// (`objects/<name>.<copy>`): the first reads of the template's images a hot node warms.
    pub image_reads: Option<(agentrun_artifact_format::SizedObject, String)>,
    /// The manifest a peer reads the closure by and every object its root references, which
    /// the node holds once the closure is laid out; none where the root is not read.
    pub holds: Option<(ObjectDigest, Vec<ObjectDigest>)>,
}

/// A file of a closure whose bytes the start holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarriedFile {
    /// Its name in the checkpoint directory.
    pub name: String,
    /// Its bytes.
    pub bytes: Vec<u8>,
}

/// The placeholder a published checkpoint manifest names the closure's directory by.
pub const ARTIFACT_PLACEHOLDER: &str = "$ARTIFACT";

/// Rewrites every string of the JSON `value` that names the placeholder or a path under it to
/// the same path under `directory`. Answers whether anything changed.
fn localize(value: &mut serde_json::Value, directory: &str) -> bool {
    match value {
        serde_json::Value::String(text) => {
            let rest = match text.strip_prefix(ARTIFACT_PLACEHOLDER) {
                Some("") => Some(""),
                Some(rest) => rest.strip_prefix('/'),
                None => None,
            };
            match rest {
                Some(rest) => {
                    *text = if rest.is_empty() {
                        directory.to_owned()
                    } else {
                        format!("{directory}/{rest}")
                    };
                    true
                }
                None => false,
            }
        }
        // Every item is visited: a change of one does not stop the others'.
        serde_json::Value::Array(items) => {
            let mut changed = false;
            for item in items.iter_mut() {
                changed |= localize(item, directory);
            }
            changed
        }
        serde_json::Value::Object(map) => {
            let mut changed = false;
            for item in map.values_mut() {
                changed |= localize(item, directory);
            }
            changed
        }
        serde_json::Value::Null | serde_json::Value::Bool(_) | serde_json::Value::Number(_) => {
            false
        }
    }
}

/// Lays the checkpoint manifest `file` of the staged closure `staging` out for `directory`,
/// where the closure is placed: a manifest that names the placeholder is written again.
fn localize_manifest(staging: &Path, file: &str, directory: &Path) -> Result<()> {
    let path = staging.join(file);
    let io = |what: &'static str, path: &Path| {
        let path = path.to_path_buf();
        move |error| EngineError::Io {
            what,
            path,
            error,
            location: snafu::location!(),
        }
    };
    let bytes = std::fs::read(&path).map_err(io("read a fetched checkpoint manifest", &path))?;
    // A manifest that is not JSON names no placeholder: the driver judges it.
    let Ok(mut value) = serde_json::from_slice::<serde_json::Value>(&bytes) else {
        return Ok(());
    };
    if !localize(&mut value, &directory.to_string_lossy()) {
        return Ok(());
    }
    let encoded = serde_json::to_vec(&value).map_err(|error| EngineError::Record {
        what: "a localized checkpoint manifest",
        error,
        location: snafu::location!(),
    })?;
    std::fs::write(&path, encoded).map_err(io("write a localized checkpoint manifest", &path))
}

/// Writes the served record of a staged closure and a hole for each file a served chain
/// stands for.
fn write_served(
    staging: &Path,
    served: Option<&ServedClosure>,
    holes: &[(String, u64)],
    disks: &[(String, u64)],
) -> Result<()> {
    let Some(served) = served else {
        return Ok(());
    };
    for (name, size) in holes.iter().chain(disks) {
        let path = staging.join(name);
        std::fs::File::create(&path)
            .and_then(|file| file.set_len(*size))
            .map_err(|error| EngineError::Io {
                what: "lay out a served file as a hole",
                path: path.clone(),
                error,
                location: snafu::location!(),
            })?;
    }
    let bytes = serde_json::to_vec(served).map_err(|error| EngineError::Record {
        what: "a closure's served record",
        error,
        location: snafu::location!(),
    })?;
    let path = staging.join(SERVED_CLOSURE);
    std::fs::write(&path, bytes).map_err(|error| EngineError::Io {
        what: "write a closure's served record",
        path,
        error,
        location: snafu::location!(),
    })
}

/// Hard-links each object an import verified (`objects`) into the publication store (`store`)
/// under its name; one the store holds already stays. A link that fails (another filesystem)
/// costs a read from the origin later, never the restore. Answers the content-named objects
/// the store holds of the import.
fn install_imported(objects: &Path, store: &Path) -> Vec<ObjectDigest> {
    let Ok(entries) = std::fs::read_dir(objects) else {
        return Vec::new();
    };
    if let Err(error) = std::fs::create_dir_all(store) {
        tracing::warn!(store = %store.display(), %error, "the publication store is not there");
        return Vec::new();
    }
    let mut held = Vec::new();
    for entry in entries.flatten() {
        let to = store.join(entry.file_name());
        let linked = std::fs::symlink_metadata(&to).is_ok()
            || match std::fs::hard_link(entry.path(), &to) {
                Ok(()) => true,
                Err(error) => {
                    tracing::debug!(object = %to.display(), %error, "an imported object was not linked");
                    false
                }
            };
        if linked
            && let Some(agentrun_artifact_format::ObjectName::Content(digest)) = entry
                .file_name()
                .to_str()
                .and_then(|name| agentrun_artifact_format::ObjectName::parse(name).ok())
        {
            held.push(digest);
        }
    }
    held
}

/// Links what an import fetched besides objects into the publication store at `published`:
/// the root, under `roots/<name>`, and each chain document under `objects/<name>`, where a
/// restore of a checkpoint only peers hold reads them.
fn install_imported_documents(attempt: &Path, published: &Path, root: &ObjectDigest) {
    let link = |from: &Path, to: &Path| {
        if std::fs::symlink_metadata(to).is_ok() {
            return;
        }
        let made = to
            .parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::hard_link(from, to));
        if let Err(error) = made {
            tracing::warn!(file = %to.display(), %error, "an imported document was not linked");
        }
    };
    link(
        &attempt.join("root"),
        &published
            .join(agentrun_publication::store::ROOTS_DIR)
            .join(root.to_string()),
    );
    let Ok(documents) = std::fs::read_dir(attempt.join("documents")) else {
        return;
    };
    for entry in documents.flatten() {
        let name = entry.file_name();
        let Some(digest) = name
            .to_str()
            .and_then(|hex| ObjectDigest::parse(&format!("sha256:{hex}")).ok())
        else {
            continue;
        };
        link(
            &entry.path(),
            &published
                .join(agentrun_publication::store::OBJECTS_DIR)
                .join(agentrun_artifact_format::ObjectName::Content(digest).to_string()),
        );
    }
}

/// The chain the remote process serves for `disk` of `artifact`.
pub(crate) fn served_disk(artifact: &ArtifactId, disk: &RemoteDisk) -> Result<ServedDisk> {
    let manifest =
        String::from_utf8(disk.document.clone()).map_err(|_| EngineError::ArtifactUnavailable {
            what: format!("a disk chain of {artifact} is not text"),
            location: snafu::location!(),
        })?;
    Ok(ServedDisk {
        drive: disk.drive,
        chain: ServedChain {
            manifest,
            document: ObjectDigest::of_bytes(&disk.document),
        },
    })
}

/// A disk of a remote checkpoint the publication stores as a chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteDisk {
    /// The drive's index in the device layout.
    pub drive: u32,
    /// The chain document's bytes, as the publication root carries them.
    pub document: Vec<u8>,
    /// The chain's lowest layers that its template shares with other chains, as the root names
    /// them; none where it names none.
    pub base: Option<ChainBase>,
}

/// The flat image that the node offers a restore of `remote` for its memory.
pub(crate) fn memory_image<D: Driver + 'static>(
    core: &Core<D>,
    remote: &RemoteCheckpoint,
) -> Option<PathBuf> {
    let chain = remote.served.as_ref()?.memory.as_ref()?;
    let document =
        agentrun_artifact_format::MemoryChainDocument::decode(chain.manifest.as_bytes()).ok()?;
    let generations = crate::flat::GenerationNames::of_chain(document.document());
    core.flat.offer(&generations).map(|offer| offer.image)
}

/// The origin's key of the object `name`: the copy the root grants it, else its name.
pub(crate) fn granted_key(grants: &[Grant], name: agentrun_artifact_format::ObjectName) -> String {
    let blob = name.to_string();
    match grants.iter().find(|grant| grant.blob == blob) {
        Some(grant) => agentrun_artifact_format::CopyEntry {
            name,
            copy: grant.copy,
        }
        .object_key(),
        None => blob,
    }
}

/// Where the node's publication store holds an object: `<data>/published/objects/<name>`.
fn held_object(data_dir: &Path, name: &str, size: u64) -> Option<PathBuf> {
    let path = data_dir.join("published").join("objects").join(name);
    std::fs::symlink_metadata(&path)
        .is_ok_and(|meta| meta.is_file() && meta.len() == size)
        .then_some(path)
}

/// The name a fetched closure's directory starts with, the artifact after it.
pub(crate) const FETCHED_CLOSURE: &str = "remote-";

/// Whether the checkpoint directory `directory` is a closure a restore or a settle fetched.
pub(crate) fn is_fetched_closure(directory: &Path) -> bool {
    directory
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with(FETCHED_CLOSURE))
}

/// The decoded store's file of an image object.
pub(crate) fn decoded_image(data_dir: &Path, digest: &str) -> PathBuf {
    let name: String = digest
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    data_dir.join("decoded").join(format!("{name}.img"))
}

/// Who a closure is fetched for.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FetchFor<'a> {
    /// The operation the closure's record names.
    pub(crate) operation: OperationId,
    /// How long the fetch may take.
    pub(crate) budget: Duration,
    /// The tenant its objects are read for.
    pub(crate) reader: TenantId,
    /// The start's cancel: set, the fetch is given up.
    pub(crate) cancel: &'a CancelFlag,
}

impl<D: Driver + 'static> Engine<D> {
    /// Creates a sandbox by a restore of a checkpoint the node may not hold: its closure is
    /// fetched through the remote process first, within the create's budget.
    pub fn create_from_remote(
        &self,
        request: CreateRequest,
        remote: RemoteCheckpoint,
    ) -> Result<CreateOutcome> {
        self.create_from_published(request, remote, Vec::new())
    }

    /// Creates a sandbox by a restore of a published checkpoint the node may not hold, whose
    /// `disks` the publication stores as chains: the closure is fetched and each disk laid out
    /// under it before the closure is recorded, within the create's budget.
    pub fn create_from_published(
        &self,
        request: CreateRequest,
        remote: RemoteCheckpoint,
        disks: Vec<RemoteDisk>,
    ) -> Result<CreateOutcome> {
        self.create_from_published_with(request, remote, disks, StartOptions::default())
    }

    /// [`Engine::create_from_published`] that binds `options` beside its request.
    pub fn create_from_published_with(
        &self,
        request: CreateRequest,
        remote: RemoteCheckpoint,
        disks: Vec<RemoteDisk>,
        options: StartOptions,
    ) -> Result<CreateOutcome> {
        self.create_from_published_as(request, remote, disks, None, options)
    }

    /// A restore of a published checkpoint, as a create or, where `warm` names it, as stock: the
    /// node that holds the checkpoint restores it as it lies, any other fetches its closure
    /// first.
    pub(crate) fn create_from_published_as(
        &self,
        request: CreateRequest,
        remote: RemoteCheckpoint,
        disks: Vec<RemoteDisk>,
        warm: Option<&crate::entry::warm::WarmSpec>,
        options: StartOptions,
    ) -> Result<CreateOutcome> {
        let core = &self.core;
        core.check_alive()?;
        let StartSource::Checkpoint { artifact_id } = &request.source else {
            return Err(EngineError::invalid(
                "a restore of a remote checkpoint names the checkpoint",
            ));
        };
        if *artifact_id != remote.artifact_id {
            return Err(EngineError::invalid(
                "the create names another checkpoint than its descriptor",
            ));
        }
        if self.holds_checkpoint(artifact_id) {
            self.core.disk_settling.recall(&remote, &disks);
            return self.create_with(&request, warm, &options);
        }
        let cancel = CancelFlag::new();
        let sealing = self.fetch_unheld(&request, &remote, &disks, options.roots, &cancel)?;
        let created = self.create_with(&request, warm, &options);
        drop(sealing);
        created
    }

    /// Fetches the closure of `remote`'s checkpoint where the node does not hold it, under the
    /// closure's lock, which a create waits for within its budget: a settle that fetches the
    /// closure meanwhile leaves it held, and nothing is fetched again; the create goes on as soon
    /// as it is held, while the settle lays its disks out. The closure stays while
    /// the answered guard does, which the caller keeps until its create ran. The fetch is given
    /// up once `cancel` is set.
    pub fn fetch_unheld(
        &self,
        request: &CreateRequest,
        remote: &RemoteCheckpoint,
        disks: &[RemoteDisk],
        roots: RootSet,
        cancel: &CancelFlag,
    ) -> Result<Option<agentrun_node_store::SealGuard>> {
        let core = &self.core;
        let deadline = Instant::now() + request.budget;
        let _closure = match core.disk_settling.wait(remote.artifact_id, deadline) {
            ClosureWait::Locked(closure) => closure,
            ClosureWait::Held => return Ok(None),
            ClosureWait::Late => {
                return Err(EngineError::RemoteRefused {
                    what: format!("the closure of {}", remote.artifact_id),
                    reason: "another fetch of it ran past the create's budget".to_owned(),
                    retryable: true,
                    location: snafu::location!(),
                });
            }
        };
        if self.holds_checkpoint(&remote.artifact_id) {
            return Ok(None);
        }
        let asked = FetchFor {
            operation: request
                .placement_operation_id
                .unwrap_or_else(OperationId::new_create),
            budget: request.budget,
            reader: request.sandbox_id.tenant(),
            cancel,
        };
        self.fetch_closure_as(asked, remote, disks, roots).map(Some)
    }

    /// Fetches the closure of a checkpoint the node does not hold, within the budget of `asked`:
    /// placed under `snapshots/`, each chained disk laid out under it, and recorded. Answers the
    /// guard of the record, which a create holds while it restores.
    pub(crate) fn fetch_closure_as(
        &self,
        asked: FetchFor<'_>,
        remote: &RemoteCheckpoint,
        disks: &[RemoteDisk],
        roots: RootSet,
    ) -> Result<agentrun_node_store::SealGuard> {
        let core = &self.core;
        let FetchFor {
            operation,
            budget,
            reader,
            cancel,
        } = asked;
        let artifact_id = &remote.artifact_id;
        let still_wanted = || {
            if cancel.is_cancelled() {
                return Err(EngineError::RemoteRefused {
                    what: format!("the closure of {artifact_id}"),
                    reason: "its start was cancelled".to_owned(),
                    retryable: false,
                    location: snafu::location!(),
                });
            }
            Ok(())
        };
        if core.gate.in_inventory() {
            return Err(EngineError::recovering("its inventory"));
        }
        if remote.files.is_empty() && remote.carried.is_empty() {
            return Err(EngineError::invalid("a remote checkpoint names its files"));
        }
        // A served closure stands on the remote process's devices: a node that opens no
        // backing restores memory from a file, decoded from the chain into the file the chain
        // stands for, and lays every disk out.
        let serves = core.assembly.offers_remote();
        // A pager serves the memory chain of a process that presents no device too.
        let serves_memory = serves || core.assembly.pages_memory();
        // A chained disk is served where the start allows it and the node serves, laid out
        // where the start allows assembly, and refused before any fetch otherwise.
        let serve_disks = serves && roots.served && remote.served.is_some();
        if !disks.is_empty() && !serve_disks && !roots.assembled {
            let (code, detail) = if roots.served && !serves {
                (RefusalCode::NodeFault, "the node serves no disks now")
            } else {
                (
                    RefusalCode::NodeInfeasible,
                    "the allowed root realizations exclude laying the disk out",
                )
            };
            return Err(EngineError::refused(
                Refusal::new(code, detail)
                    .with_subject(RefusalSubject::RootRealization(roots.subject())),
            ));
        }
        let laid_memory = match (&remote.served, serves_memory) {
            (Some(served), false) => served.memory.as_ref().map(|chain| (served, chain)),
            _ => None,
        };
        let laid_memory = match (laid_memory, remote.holes.as_slice()) {
            (None, _) => None,
            (Some((served, chain)), [(file, _)]) => {
                let document = MemoryChainDocument::decode(chain.manifest.as_bytes())
                    .map_err(|error| EngineError::ArtifactUnavailable {
                        what: format!("the memory chain of {artifact_id} does not decode: {error}"),
                        location: snafu::location!(),
                    })?
                    .into_parts()
                    .0;
                Some(LaidMemory {
                    served,
                    chain,
                    document,
                    file: file.as_str(),
                })
            }
            (Some(_), _) => {
                return Err(EngineError::Unsupported {
                    what: "a served closure whose memory chain stands for other than one file, on a node that serves no remote memory".to_owned(),
                    location: snafu::location!(),
                });
            }
        };
        // Everything the start may read, on record until its closure's row is: a copy an enforced
        // condemnation took is never read (the start asks again and is handed the artifact's
        // current copies), and one the start reads is claimed by the node's answer.
        let mut objects: Vec<ObjectRead> = (remote.files.iter())
            .map(|file| ObjectRead::of_key(&file.digest))
            .collect();
        if let Some(served) = &remote.served {
            objects.extend(ObjectRead::of_closure(served));
        }
        if let Some((_, key)) = &remote.image_reads {
            objects.push(ObjectRead::of_key(key));
        }
        let _reading = core.reads.admit(objects)?;
        let documents = disks
            .iter()
            .map(|disk| {
                DiskChainDocument::decode(&disk.document)
                    .map(|frozen| frozen.into_parts().0)
                    .map_err(|error| EngineError::ArtifactUnavailable {
                        what: format!("a disk chain of {artifact_id} does not decode: {error}"),
                        location: snafu::location!(),
                    })
            })
            .collect::<Result<Vec<_>>>()?;
        let received = Instant::now();
        // Beside what it stands on: the memory image that its restore maps, or the image under
        // its disks.
        let template = (disks.iter())
            .find_map(|disk| disk.base)
            .map(|base| chain_documents::decoded_name(base.image.as_bytes()));
        let directory = core.closure_directory(artifact_id, template.as_deref(), |shards| {
            memory_image(core, remote).or_else(|| {
                (documents.iter())
                    .find_map(|document| chain_documents::template_base(shards, document))
                    .map(|(image, _)| image)
            })
        });
        let name = format!("{FETCHED_CLOSURE}{artifact_id}");
        let staging = directory.with_file_name(format!(".{name}.tmp"));
        prepare_staging(&staging)?;
        let budget_left = budget.saturating_sub(received.elapsed());
        let deadline_ms = core
            .now_ms()
            .saturating_add(i64::try_from(budget_left.as_millis()).unwrap_or(i64::MAX));
        // What the start holds is written in place; the rest is fetched.
        for file in &remote.carried {
            let path = staging.join(&file.name);
            let written = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&path, &file.bytes));
            if let Err(error) = written {
                let _ = std::fs::remove_dir_all(&staging);
                return Err(EngineError::Io {
                    what: "write a carried file of a closure",
                    path,
                    error,
                    location: snafu::location!(),
                });
            }
        }
        // An object that a store of the node holds whole (a hold's import installed it, this node
        // published it, or a served disk's fill completed it) is linked; the rest is fetched.
        let stores = core.chain_object_dirs();
        let mut wanted = Vec::with_capacity(remote.files.len());
        for file in &remote.files {
            let held = whole_in(&stores, &ObjectRead::of_key(&file.digest).name, file.size);
            let linked = held.is_some_and(|object| {
                let path = staging.join(&file.name);
                path.parent()
                    .map_or(Ok(()), std::fs::create_dir_all)
                    .and_then(|()| {
                        std::fs::hard_link(&object, &path)
                            .or_else(|_| std::fs::copy(&object, &path).map(|_| ()))
                    })
                    .is_ok()
            });
            if !linked {
                wanted.push(file.clone());
            }
        }
        if !wanted.is_empty() {
            let fetched = core.remote.fetch_unless(
                &wanted,
                &staging,
                u64::try_from(deadline_ms).unwrap_or(0),
                Some(reader),
                &FetchPurpose::start_waits(),
                cancel,
            );
            if let Err(error) = fetched {
                let _ = std::fs::remove_dir_all(&staging);
                return Err(Core::<D>::subsystem(
                    "remote process",
                    "fetch a checkpoint's closure",
                    error,
                ));
            }
        }
        if let Some(file) = &remote.manifest_file
            && let Err(error) = localize_manifest(&staging, file, &directory)
        {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error);
        }
        if let Some(memory) = &laid_memory
            && let Err(error) = still_wanted().and_then(|()| {
                self.lay_out_remote_memory(
                    &staging,
                    memory,
                    u64::try_from(deadline_ms).unwrap_or(0),
                    reader,
                )
            })
        {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error);
        }
        // What the remote process serves: the record each restore opens backings by, and a
        // hole for each file a served chain stands for. A served disk is laid out by no fetch.
        let mut served_disks = Vec::new();
        // The disk that a handoff's rounds brought here is laid out from their delta, whatever
        // else the start allows: it waits for nothing but the stop's layers.
        let (mut brought, mut chained) = (Vec::new(), Vec::new());
        for (disk, document) in disks.iter().zip(documents) {
            let ready = (roots.assembled)
                .then(|| round_disk::finish(core, *artifact_id, disk.drive, &document))
                .flatten();
            match ready {
                Some(ready) => brought.push(ready),
                None => chained.push((disk, document)),
            }
        }
        let (laid_disks, served) = match (&remote.served, serves_memory) {
            (Some(served), true) => {
                let mut served = served.clone();
                if !serves {
                    // No device presents an image: the start maps those that it decodes.
                    served.images.clear();
                }
                let mut laid = Vec::new();
                for (disk, document) in chained {
                    if !serve_disks {
                        // The start allows no served root: the remote process serves the
                        // memory alone, and the disk is laid out.
                        laid.push((disk, document));
                        continue;
                    }
                    served.disks.push(served_disk(artifact_id, disk)?);
                    served_disks.push((
                        agentrun_chains::names::image_name(disk.drive),
                        document.virtual_size,
                    ));
                }
                // A closure that names only its template's images still serves them.
                let served = (served.memory.is_some()
                    || !served.disks.is_empty()
                    || !served.images.is_empty())
                .then_some(served);
                (laid, served)
            }
            _ => (chained, None),
        };
        // A closure's served record is this node's, written from the root: one the closure
        // carries as a file names the devices its source stood on, not what the root serves.
        match std::fs::remove_file(staging.join(SERVED_CLOSURE)) {
            Ok(()) => {
                tracing::debug!(artifact = %artifact_id, "a carried served record is dropped");
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                let _ = std::fs::remove_dir_all(&staging);
                return Err(EngineError::Io {
                    what: "drop a carried served record",
                    path: staging.join(SERVED_CLOSURE),
                    error,
                    location: snafu::location!(),
                });
            }
        }
        if let Err(error) = write_served(&staging, served.as_ref(), &remote.holes, &served_disks) {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error);
        }
        if let Err(error) = self.settle_diff_memory(
            operation,
            &staging,
            remote,
            laid_memory.as_ref(),
            serves_memory,
        ) {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error);
        }
        if directory.exists() {
            remove_checkpoint(core, operation, &directory)?;
        }
        place(&staging, &directory)?;
        for (disk, delta) in brought {
            let laid = (core.assembly).lay_out_published(&directory, &disk, Some(delta));
            if let Err(error) = laid {
                let _ = remove_checkpoint(core, operation, &directory);
                return Err(Core::<D>::subsystem(
                    "start assembly",
                    "lay out the disk that a handoff's rounds brought",
                    error,
                ));
            }
        }
        for (disk, document) in laid_disks {
            let laid = still_wanted().and_then(|()| {
                self.lay_out_remote_disk(
                    &directory,
                    disk,
                    document,
                    remote.served.as_ref(),
                    u64::try_from(deadline_ms).unwrap_or(0),
                    reader,
                )
            });
            if let Err(error) = laid {
                let _ = remove_checkpoint(core, operation, &directory);
                return Err(error);
            }
        }
        let described = crate::restore::describe_with_format(core, &directory);
        let Some((described, restore_format)) = described else {
            let _ = remove_checkpoint(core, operation, &directory);
            return Err(EngineError::ArtifactUnavailable {
                what: format!("the fetched closure of {artifact_id} does not describe itself"),
                location: snafu::location!(),
            });
        };
        let scratch = match crate::entry::carried_scratch::read(&directory) {
            Ok(scratch) => scratch,
            Err(error) => {
                let _ = remove_checkpoint(core, operation, &directory);
                return Err(error);
            }
        };
        // The closure's own description is the truth of its shape and size; what the start
        // named stands only for what the closure does not say.
        let record = CheckpointRecord {
            sandbox_id: remote.source_sandbox,
            operation_id: operation,
            directory: directory.display().to_string(),
            template: remote.template.clone(),
            boot_shape: described.spec().boot,
            size: described.spec().size,
            disk_mib: remote.disk_mib,
            memory_form: "image".to_owned(),
            before_checkpoint: remote.before_checkpoint,
            after_restore: remote.after_restore,
            agent_wire: remote.agent_wire,
            cpu_template: remote.cpu_template.clone(),
            restore_format,
            guest_link: crate::restore::saved_link(&directory, described.spec()),
            memory_base: remote.memory_base,
            tenancy: 0,
            generation: 0,
            disk_chain: None,
            memory_chain: None,
            toolkits: remote.toolkits.clone(),
            // No scratch disk's data is published, but where the guest mounts each is.
            scratch,
            // A publication does not say what its memory holds of the SDK daemon.
            envd: None,
            layout: crate::entry::capture::sealed_layout(&directory),
        };
        // What it takes is measured from now on, and no more estimated.
        core.homes.decoded(&name);
        let sealing = record_checkpoint(core, *artifact_id, SNAPSHOT_KIND, &record, &operation)?;
        kp::kp_rr1(&operation);
        let grants = remote.served.as_ref().map(|served| &served.grants[..]);
        self.tell_bases(disks, grants.unwrap_or_default());
        if let Some((manifest, objects)) = &remote.holds {
            core.held.learn(*manifest, objects.iter().copied(), None);
            crate::entry::held::keep_entry(
                &directory.join(crate::entry::held::HELD_ENTRY),
                *manifest,
                objects,
            );
        }
        // A served disk is laid out by a settle once its layers are held here: the settle reads
        // only what the node holds, so no grant is asked again.
        if !served_disks.is_empty() {
            core.disk_settling.note(remote, disks);
        }
        Ok(sealing)
    }

    /// Settles the memory of the closure staged in `staging` where its record names a diff (a
    /// running handoff's held capture taken after rounds), which is whole only over the chain
    /// the diff completes: this node serves that chain's device in the diff file's place, or
    /// `laid` the chain out whole into the file, which its record names an image from then on.
    /// A diff the closure carries as a file of its own would answer zeros for every page it does
    /// not hold: it is refused before the closure is placed or any VMM taken.
    fn settle_diff_memory(
        &self,
        operation: OperationId,
        staging: &Path,
        remote: &RemoteCheckpoint,
        laid: Option<&LaidMemory<'_>>,
        serves: bool,
    ) -> Result<()> {
        let core = &self.core;
        let artifact_id = &remote.artifact_id;
        let unavailable = |what: String| EngineError::ArtifactUnavailable {
            what,
            location: snafu::location!(),
        };
        let Some(diff) = core.driver.memory_diff_layout(staging).map_err(|error| {
            unavailable(format!(
                "the memory of the closure of {artifact_id} does not read: {error}"
            ))
        })?
        else {
            return Ok(());
        };
        if laid.is_some_and(|laid| laid.file == diff.image) {
            return core
                .driver
                .memory_laid_whole(operation, staging)
                .map_err(|error| {
                    unavailable(format!(
                        "the memory of the closure of {artifact_id}, laid out whole, is not \
                         recorded as an image: {error}"
                    ))
                });
        }
        let served = serves
            && remote
                .served
                .as_ref()
                .is_some_and(|served| served.memory.is_some())
            && remote.holes.iter().any(|(file, _)| *file == diff.image);
        if served {
            return Ok(());
        }
        Err(unavailable(format!(
            "the closure of {artifact_id} carries its memory as a diff that no chain of it \
             stands for: its own file would answer zeros for every page it does not hold"
        )))
    }

    /// Decodes a served memory chain into `file` of the closure staged in `staging`, on a node
    /// whose remote process serves no memory device: the chain's objects the publication store
    /// holds whole are read in place, the rest fetched beside the staging first, and the remote
    /// process writes the newest owner of each page, leaving holes where a page reads as zero.
    fn lay_out_remote_memory(
        &self,
        staging: &Path,
        memory: &LaidMemory<'_>,
        deadline_unix_ms: u64,
        reader: TenantId,
    ) -> Result<()> {
        use agentrun_artifact_format::{ChainObject, GenerationData};
        use agentrun_node_channel::records::jobs::{FlattenEnd, FlattenJob};
        let core = &self.core;
        let LaidMemory {
            served,
            chain,
            document,
            file,
        } = memory;
        let mut objects: Vec<&ChainObject> = Vec::new();
        for generation in &document.generations {
            objects.push(&generation.owned);
            objects.push(&generation.zero);
            match &generation.data {
                GenerationData::Empty => {}
                GenerationData::Raw { object } => objects.push(object),
                GenerationData::Zfile { object, index, .. } => {
                    objects.push(object);
                    objects.push(index);
                }
            }
        }
        objects.push(&document.state);
        let store = core.settings.data_dir.join("published").join("objects");
        let fetched = staging.with_file_name(format!(
            "{}.memory",
            staging
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
        ));
        let mut wanted: Vec<RemoteFile> = Vec::new();
        for object in objects {
            let name = object.name.to_string();
            if held_object(&core.settings.data_dir, &name, object.size).is_some()
                || wanted.iter().any(|file| file.name == name)
            {
                continue;
            }
            wanted.push(RemoteFile {
                digest: granted_key(&served.grants, object.name),
                size: object.size,
                name,
                source: served.holder_source(),
            });
        }
        prepare_staging(&fetched)?;
        let laid = (|| -> Result<()> {
            if !wanted.is_empty() {
                core.remote
                    .fetch(
                        &wanted,
                        &fetched,
                        deadline_unix_ms,
                        Some(reader),
                        &FetchPurpose::start_waits(),
                    )
                    .map_err(|error| {
                        Core::<D>::subsystem(
                            "remote process",
                            "fetch a memory chain's objects",
                            error,
                        )
                    })?;
            }
            let job = FlattenJob {
                version: agentrun_node_channel::records::RecordVersion::CURRENT,
                // Two starts of one closure write two files.
                key: format!("closure-{}", agentrun_identity::OperationId::new_create()),
                manifest: chain.manifest.clone(),
                source: served.source.clone(),
                tenant_id: reader,
                grants: served.grants.clone(),
                roots: vec![store, fetched.clone()],
                chunks: false,
                output: staging.join(file),
                onto: None,
                keep_writable: false,
                into: None,
            };
            // A flatten takes a free name: whatever the closure's files left under this one is not
            // the chain's memory.
            let _ = std::fs::remove_file(&job.output);
            let outcome = core.remote.flatten(&job).map_err(|error| {
                // It may go on writing where its caller removes the files.
                if let Err(refused) = core.remote.cancel_flatten(&job.key) {
                    tracing::warn!(key = %job.key, %refused, "a decode that gave no answer may still run");
                }
                Core::<D>::subsystem("remote process", "decode a memory chain", error)
            })?;
            match outcome.end {
                FlattenEnd::Flattened { .. } => Ok(()),
                FlattenEnd::Failed {
                    reason, retryable, ..
                } => Err(EngineError::RemoteRefused {
                    what: "a memory chain's decode".to_owned(),
                    reason,
                    retryable,
                    location: snafu::location!(),
                }),
                FlattenEnd::Cancelled => Err(EngineError::RemoteRefused {
                    what: "a memory chain's decode".to_owned(),
                    reason: "cancelled".to_owned(),
                    retryable: true,
                    location: snafu::location!(),
                }),
            }
        })();
        let _ = std::fs::remove_dir_all(&fetched);
        laid
    }

    /// Tells the node the template under each of `disks`, whose layers have the copies `grants`.
    fn tell_bases(&self, disks: &[RemoteDisk], grants: &[Grant]) {
        let settings = &self.core.settings;
        let Some(origin) = settings.durable_origin.as_deref() else {
            return;
        };
        let copies = (grants.iter())
            .map(|grant| (grant.blob.clone(), grant.copy.to_string()))
            .collect();
        for disk in disks {
            let (Some(base), Ok(document)) =
                (&disk.base, DiskChainDocument::decode(&disk.document))
            else {
                continue;
            };
            if !base.is_under(&document) {
                tracing::warn!(drive = disk.drive, base = %base.image, "a root names layers that its disk's chain does not begin with: they are not used");
                continue;
            }
            let held = chain_documents::HeldAt {
                origin,
                copies: &copies,
            };
            chain_documents::tell_base(&settings.data_dir, &document, base, held);
        }
    }

    /// Lays out one chained disk of a placed closure: its layers from the publication store or
    /// the origin, over the image of its template. One that the decoded store does not hold and the
    /// root names is decoded there first, once for every checkpoint over it.
    fn lay_out_remote_disk(
        &self,
        directory: &Path,
        disk: &RemoteDisk,
        document: DiskChainDocument,
        served: Option<&ServedClosure>,
        deadline_unix_ms: u64,
        reader: TenantId,
    ) -> Result<()> {
        let grants = served.map_or(&[][..], |served| served.grants.as_slice());
        let core = &self.core;
        // A link crosses no filesystem: the image is of the closure's own data directory.
        let data = core.data_dir_of(directory);
        let fetched = directory.with_file_name(format!(
            ".{}.d{}.layers.tmp",
            directory
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
            disk.drive
        ));
        prepare_staging(&fetched)?;
        let laid = (|| -> Result<()> {
            let stores = core.chain_object_dirs();
            // The files of the layers in `range`, each a link to what a store holds or fetched.
            let bring = |range: std::ops::Range<usize>| -> Result<Vec<PathBuf>> {
                let mut layers = Vec::with_capacity(range.len());
                let mut wanted = Vec::new();
                let first = range.start;
                for (at, layer) in (document.lowers.iter().enumerate())
                    .take(range.end)
                    .skip(first)
                {
                    let name = layer.name.to_string();
                    let path = fetched.join(format!("layer-{at}"));
                    // Linked, so that the disk guard may take the store's own name meanwhile.
                    let held = whole_in(&stores, &name, layer.encoded_size).is_some_and(|object| {
                        agentrun_chains::link_or_copy(&object, &path).is_ok()
                    });
                    if !held {
                        wanted.push(RemoteFile {
                            digest: granted_key(grants, layer.name),
                            size: layer.encoded_size,
                            name: format!("layer-{at}"),
                            source: served.and_then(ServedClosure::holder_source),
                        });
                    }
                    layers.push(path);
                }
                if !wanted.is_empty() {
                    core.remote
                        .fetch(
                            &wanted,
                            &fetched,
                            deadline_unix_ms,
                            Some(reader),
                            &FetchPurpose::start_waits(),
                        )
                        .map_err(|error| {
                            Core::<D>::subsystem(
                                "remote process",
                                "fetch a disk chain's objects",
                                error,
                            )
                        })?;
                }
                Ok(layers)
            };
            // A chain over a template that this node holds decoded stands on that image: the
            // template's layers are not read again, and its pages are shared.
            let named = disk.base.filter(|base| base.is_under(&document));
            let left =
                deadline_unix_ms.saturating_sub(u64::try_from(core.now_ms()).unwrap_or(u64::MAX));
            let until = Instant::now() + Duration::from_millis(left);
            // What is brought and decoded has its room before the first byte of it comes.
            let room = |range: std::ops::Range<usize>| {
                let layers = document.lowers.get(range).unwrap_or(&document.lowers);
                let need = crate::entry::pull::need_of(layers, &|layer| {
                    whole_in(&stores, &layer.name.to_string(), layer.encoded_size).is_some()
                });
                core.room_to_bring(data, &need, true, until)
            };
            let base = match (chain_documents::template_base(&[data], &document), named) {
                (Some(held), _) => Some(held),
                (None, Some(named)) => {
                    let count = usize::try_from(named.layers).unwrap_or(usize::MAX);
                    let _room = room(0..count)?;
                    let below = || bring(0..count);
                    Some(decoded::hold_base(data, &document, &named, until, below)?)
                }
                (None, None) => None,
            };
            let below = base.as_ref().map_or(0, |(_, count)| *count);
            let _room = room(below..document.lowers.len())?;
            // No layer beneath the image is read.
            let mut layers: Vec<PathBuf> = (0..below)
                .map(|at| fetched.join(format!("layer-{at}")))
                .collect();
            layers.extend(bring(below..document.lowers.len())?);
            core.assembly
                .lay_out_published(
                    directory,
                    &PublishedDisk {
                        drive: disk.drive,
                        document,
                        layers,
                        base,
                    },
                    None,
                )
                .map_err(|error| {
                    Core::<D>::subsystem("start assembly", "lay out a published disk", error)
                })
        })();
        let _ = std::fs::remove_dir_all(&fetched);
        laid
    }

    /// Imports the closure of `import`'s checkpoint from the named peer before a restore reads
    /// it: the remote process fetches the root, the chain documents and every object from that
    /// peer alone, and the node hard-links the verified objects into its publication store,
    /// which every read of the node finds before an origin. The import is in custody from
    /// before it is asked until a sweep releases it; it is answered only once journaled `held`.
    /// Answers how the import ended; a failure leaves the restore to read the closure from the
    /// durable origin.
    pub fn import_from_peer(
        &self,
        import: &agentrun_node_channel::records::peer::PeerImport,
    ) -> Result<agentrun_node_channel::records::peer::PeerImported> {
        use crate::entry::custody::{CustodyPhase, CustodyRecord, attempt_dir, to_link};
        let core = &self.core;
        core.check_alive()?;
        let attempt = import.attempt;
        let mut record = CustodyRecord {
            artifact: import.artifact,
            manifest: import.manifest,
            root: import.root,
            holder: import.holder.clone(),
            linked: Vec::new(),
            settlement: None,
        };
        core.journal_custody(attempt, CustodyPhase::Importing, &record)?;
        let imported = match core.remote.import_peer(import) {
            Ok(imported) => imported,
            Err(error) => {
                core.abandon_import(attempt, &record);
                return Err(Core::<D>::subsystem(
                    "remote process",
                    "import a closure from a peer",
                    error,
                ));
            }
        };
        if let Some(root) = &core.settings.peer_imports {
            let attempt = attempt_dir(root, import.attempt);
            let published = core.settings.data_dir.join("published");
            // What the install links is journaled before it links it.
            record.linked = to_link(&attempt, &published, &imported.root);
            if let Err(error) =
                core.journal_custody(import.attempt, CustodyPhase::Importing, &record)
            {
                core.abandon_import(import.attempt, &record);
                return Err(error);
            }
            let objects = install_imported(&attempt.join("objects"), &published.join("objects"));
            install_imported_documents(&attempt, &published, &imported.root);
            // The import holds its closure for the node's peers as a publication would, and
            // keeps its entry for a restart to learn again.
            let manifest = ObjectDigest::from_bytes(*imported.manifest.as_bytes());
            let objects: Vec<ObjectDigest> = objects.into_iter().collect();
            crate::entry::held::keep_entry(
                &crate::entry::held::imports_dir(&core.settings.data_dir)
                    .join(format!("{manifest}.entry")),
                manifest,
                &objects,
            );
            core.held.learn(manifest, objects, None);
        }
        // An install not journaled `held` is no grant: its row stays `importing`, which a sweep
        // cancels and releases once stale.
        core.journal_custody(attempt, CustodyPhase::Held, &record)?;
        Ok(imported)
    }

    /// The record of a checkpoint the node holds, as its seal wrote it.
    pub fn checkpoint_record(&self, artifact_id: &ArtifactId) -> Result<CheckpointRecord> {
        self.core.check_alive()?;
        load_checkpoint(&self.core, artifact_id)
    }

    /// Whether the node holds the checkpoint `artifact_id` (its record and its files), so a
    /// restore of it needs nothing fetched.
    pub fn holds_artifact(&self, artifact_id: &ArtifactId) -> bool {
        self.holds_checkpoint(artifact_id)
    }

    /// The canonical bytes of the inline network policy that the checkpoint `artifact_id`, which
    /// the node holds, carries; none where it carries none.
    pub fn carried_policy(&self, artifact_id: &ArtifactId) -> Result<Option<Vec<u8>>> {
        let record = load_checkpoint(&self.core, artifact_id)?;
        crate::entry::carried_policy::read(std::path::Path::new(&record.directory))
    }

    /// Whether the node holds the checkpoint `artifact_id` as one it captured, not as a closure
    /// it fetched.
    pub fn built_artifact(&self, artifact_id: &ArtifactId) -> bool {
        load_checkpoint(&self.core, artifact_id).is_ok_and(|record| {
            let directory = std::path::Path::new(&record.directory);
            !is_fetched_closure(directory) && describe(&self.core, directory).is_some()
        })
    }

    /// Whether the node holds the checkpoint: its record and its files.
    pub(crate) fn holds_checkpoint(&self, artifact_id: &ArtifactId) -> bool {
        load_checkpoint(&self.core, artifact_id).is_ok_and(|record| {
            describe(&self.core, std::path::Path::new(&record.directory)).is_some()
        })
    }

    /// Carries out one publication step of a checkpoint the node holds, under the job's
    /// `fence`, through the publication plane; answers the step's outcome. The caller records
    /// the outcome, then acknowledges it ([`Engine::acknowledge_publication`]).
    pub fn publish_step(
        &self,
        artifact_id: ArtifactId,
        fence: u64,
        step: &serde_json::Value,
    ) -> Result<serde_json::Value> {
        let core = &self.core;
        core.check_alive()?;
        let record = load_checkpoint(core, &artifact_id)?;
        core.publication
            .publish(record.sandbox_id, artifact_id, fence, step)
            .map_err(|error| Core::<D>::subsystem("publication", "carry out a step", error))
    }

    /// The outcome of the job's last step is recorded: the publisher forgets it.
    pub fn acknowledge_publication(&self, artifact_id: ArtifactId, fence: u64) -> Result<()> {
        self.core
            .publication
            .acknowledge(artifact_id, fence)
            .map_err(|error| Core::<D>::subsystem("publication", "forget a step", error))
    }
}

#[cfg(test)]
#[path = "remote.test.rs"]
mod tests;
