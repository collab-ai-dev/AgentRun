//! The `encode` step: lay the closure out, encode its chains, name its blobs by content, answer
//! its manifest.
//!
//! The step compares the laid-out closure with the seal's layout before it encodes anything,
//! checks each plan against the artifact's row, and refuses a plan that disagrees. What it makes
//! is kept as `published/<artifact>.encoded.json`; a step retried after that answers from it.
//! Every name it gives is a content name or comes from the index of encoded deltas, so a step
//! retried after a crash names the objects it named before.

use std::path::{Path, PathBuf};
use std::time::Duration;

use agentrun_artifact_format::{
    AgentVersion, Blob, ChainedFile, Closure, Extent, Frozen, Manifest, ObjectName, VmmIdentity,
};
use agentrun_identity::{ArtifactId, ChainIdentity, ContentDigest, ObjectDigest, OperationId};
use serde::{Deserialize, Serialize};
use snafu::ResultExt;

use crate::canonical::canonical_manifest;
use crate::disk::{DiskEncoder, EncodedDisk, LocalBase, hash_file, read_document};
use crate::error::{ArtifactGoneSnafu, FormatSnafu, IoSnafu, Result, refused};
use crate::memory::{EncodedMemory, SeedInput, encode_seed, extended_chain};
use crate::metrics::{METRICS, PublicationPhase};
use crate::phases::Phases;
use crate::record::{
    ArtifactRow, ChainBase, DiskBase, DiskPlan, EncodeOrder, EncodedContent, LocalDisk, MemoryPlan,
    ToolsDrive,
};
use crate::stop::Stop;
use crate::store::{PublicationStore, RECLAIM_WAIT, StoredObject, encoded_name};

/// A chain the root names: its document and the objects the publication stores for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EncodedChain {
    /// The chain document as an object.
    pub document: StoredObject,
    /// The chain's objects; a referenced registered layer is left out.
    pub objects: Vec<StoredObject>,
    /// The registered layers the chain references, which the origin holds already.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub referenced: Vec<StoredObject>,
    /// The objects a restore reads before its guest runs: bitmaps and frame indexes.
    #[serde(default)]
    pub bundled: Vec<StoredObject>,
}

impl EncodedChain {
    /// The chain's identity.
    pub fn identity(&self) -> Option<ChainIdentity> {
        self.document
            .name
            .content()
            .map(|d| ChainIdentity::from_bytes(*d.as_bytes()))
    }

    fn of_disk(disk: &EncodedDisk) -> Self {
        EncodedChain {
            document: disk.document_object.clone(),
            objects: disk.layers.clone(),
            referenced: disk.referenced.clone(),
            bundled: Vec::new(),
        }
    }

    fn of_memory(memory: &EncodedMemory) -> Self {
        EncodedChain {
            document: memory.document_object.clone(),
            objects: memory.objects.clone(),
            referenced: memory.referenced.clone(),
            bundled: memory.bitmaps_and_indexes(),
        }
    }
}

/// A file a chain stands for, laid out by a reader as a hole of its size.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChainedEntry {
    /// Its name in the closure.
    pub name: String,
    /// Its size.
    pub size: u64,
}

/// What `encode` made of a closure: everything `send` stores and the root names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EncodedPublication {
    /// The artifact.
    pub artifact_id: ArtifactId,
    /// The operation that publishes it.
    pub operation_id: OperationId,
    /// The manifest's canonical encoding.
    pub manifest: String,
    /// Its content digest.
    pub manifest_digest: ContentDigest,
    /// The checkpoint's template reference.
    pub template: String,
    /// The agent wire version of the checkpoint's guest.
    #[serde(with = "crate::record::agent_version_text")]
    pub agent_version: AgentVersion,
    /// The closure's checkpoint manifest file.
    pub manifest_file: String,
    /// The memory file a chain stands for.
    #[serde(default)]
    pub memory_image: Option<ChainedEntry>,
    /// The disk file a chain stands for.
    #[serde(default)]
    pub rootfs: Option<ChainedEntry>,
    /// The memory chain.
    #[serde(default)]
    pub memory_chain: Option<EncodedChain>,
    /// The disk chain.
    #[serde(default)]
    pub rootfs_chain: Option<EncodedChain>,
    /// The lowest layers of the disk chain that its template shares with other chains.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rootfs_base: Option<ChainBase>,
    /// The tools drive.
    #[serde(default)]
    pub tools: Option<ToolsDrive>,
    /// The checkpoint's toolkits, as compact JSON.
    #[serde(default)]
    pub toolkits: Option<String>,
    /// The image-reads document the root names: never bundled, its copy bound like any object's.
    #[serde(default)]
    pub image_reads: Option<StoredObject>,
    /// The manifest's blobs as objects, in the manifest's order.
    pub blobs: Vec<StoredObject>,
    /// The checkpoint manifest's canonical object.
    #[serde(with = "crate::record::object_name_text")]
    pub manifest_object: ObjectName,
}

impl EncodedPublication {
    /// The frozen manifest.
    pub fn frozen_manifest(&self) -> Result<Frozen<Manifest>> {
        Manifest::decode(self.manifest.as_bytes()).context(FormatSnafu {
            what: "the laid-out manifest",
        })
    }

    /// How a restore lays the closure out.
    pub fn closure(&self) -> Closure {
        let chained = |entry: &Option<ChainedEntry>| {
            entry.as_ref().map(|e| ChainedFile {
                name: e.name.clone(),
                size: e.size,
            })
        };
        Closure::Directory {
            manifest: self.manifest_file.clone(),
            memory_image: chained(&self.memory_image),
            rootfs: chained(&self.rootfs),
        }
    }

    /// Every object the publication stores, each once: the blobs, each chain's document and
    /// objects, the tools drive and the image-reads document.
    pub fn objects(&self) -> Vec<StoredObject> {
        let mut out: Vec<StoredObject> = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        let mut push = |object: &StoredObject| {
            if seen.insert(object.name) {
                out.push(object.clone());
            }
        };
        self.blobs.iter().for_each(&mut push);
        for chain in [&self.memory_chain, &self.rootfs_chain]
            .into_iter()
            .flatten()
        {
            push(&chain.document);
            chain.objects.iter().for_each(&mut push);
        }
        if let Some(tools) = &self.tools {
            push(&tools_object(tools));
        }
        if let Some(image_reads) = &self.image_reads {
            push(image_reads);
        }
        out
    }

    /// The objects the root binds a copy of and the publication does not store, each once: the
    /// layers that its disk stands on and the data that its memory lies over, where the durable
    /// origin holds them.
    pub fn referenced(&self) -> Vec<StoredObject> {
        let mut seen: std::collections::BTreeSet<ObjectName> =
            self.objects().iter().map(|object| object.name).collect();
        let chains = [&self.memory_chain, &self.rootfs_chain];
        (chains.into_iter().flatten())
            .flat_map(|chain| &chain.referenced)
            .filter(|object| seen.insert(object.name))
            .cloned()
            .collect()
    }

    /// The content `encode` answers.
    pub fn content(&self) -> EncodedContent {
        let objects = self.objects();
        EncodedContent {
            manifest_digest: self.manifest_digest,
            manifest: self.manifest.clone(),
            memory_chain: self.memory_chain.as_ref().and_then(EncodedChain::identity),
            rootfs_chain: self.rootfs_chain.as_ref().and_then(EncodedChain::identity),
            objects: (objects.len() + self.referenced().len()) as u64,
            bytes: objects.iter().map(|o| o.size).sum(),
        }
    }

    /// Reads the record `encode` kept for `artifact`.
    pub fn read(store: &PublicationStore, artifact: &ArtifactId) -> Result<Option<Self>> {
        Self::read_in(store.root(), artifact)
    }

    /// Reads the record `encode` kept for `artifact` in the store at `root`, which need not stand.
    pub fn read_in(root: &Path, artifact: &ArtifactId) -> Result<Option<Self>> {
        PublicationStore::read_record(&root.join(encoded_name(artifact)))
    }
}

/// The media type of a tools drive.
const TOOLS_MEDIA_TYPE: &str = "application/octet-stream";

fn tools_object(tools: &ToolsDrive) -> StoredObject {
    StoredObject {
        name: ObjectName::Content(tools.digest),
        size: tools.size,
        media_type: TOOLS_MEDIA_TYPE.to_owned(),
    }
}

/// The chained files the plans name, checked against the row.
struct Chained<'a> {
    memory: Option<&'a str>,
    disk: Option<&'a str>,
}

/// Checks each plan against the artifact's row: the files it names are in the layout, the
/// chain a `sealed` plan carries is the row's, and an `encode` plan meets a row with no chain.
fn check_plans<'a>(order: &'a EncodeOrder, row: &'a ArtifactRow) -> Result<Chained<'a>> {
    let in_layout = |name: &str, what: &str| -> Result<()> {
        if row.entry(name).is_none() {
            return refused(format!("{what} `{name}` the seal's layout does not name"));
        }
        if name == row.manifest_file {
            return refused(format!("{what} that is the checkpoint manifest"));
        }
        Ok(())
    };
    let memory = match &order.memory {
        None | Some(MemoryPlan::Blob) => None,
        Some(MemoryPlan::Encode { image, file }) => {
            if let Some(chain) = row.memory_chain {
                return refused(format!(
                    "an encode plan for a memory whose row names the chain {chain}"
                ));
            }
            in_layout(&image.image, "a memory image")?;
            in_layout(&image.state, "a VMM state")?;
            in_layout(file, "a memory file")?;
            if image.state == *file {
                return refused("a VMM state that is the memory file");
            }
            Some(file.as_str())
        }
        Some(MemoryPlan::Sealed { file, chain, .. }) => {
            if row.memory_chain != Some(*chain) {
                return refused(format!("a sealed plan of {chain}, not the row's chain"));
            }
            in_layout(file, "a memory file")?;
            Some(file.as_str())
        }
    };
    let disk = match &order.disk {
        None | Some(DiskPlan::Blob) => None,
        Some(DiskPlan::Flat(flat)) => Some(flat.blob.as_str()),
        Some(DiskPlan::Local(local)) => Some(local.file.as_str()),
        Some(DiskPlan::Cut(cut)) => Some(cut.file.as_str()),
    };
    if let Some(disk) = disk {
        in_layout(disk, "a disk file")?;
        if memory == Some(disk) {
            return refused("one file for the memory and the disk");
        }
    }
    // The file of a written drive is its base: sent as it lies, the checkpoint would hold the
    // guest's memory over a disk without its writes.
    match order.written_drives[..] {
        [] => {}
        [drive] if disk == Some(agentrun_chains::names::image_name(drive).as_str()) => {}
        [drive] => return refused(format!("drive {drive} holds writes and no plan sends them")),
        _ => {
            return refused(format!(
                "drives {:?} hold writes and a publication carries one disk",
                order.written_drives
            ));
        }
    }
    Ok(Chained { memory, disk })
}

/// Runs the `encode` step of `order` in `store`, naming `producer` in the chain documents. It
/// waits up to [`RECLAIM_WAIT`] for a reclamation of the store.
pub fn encode(
    store: &PublicationStore,
    order: &EncodeOrder,
    producer: &str,
    stop: &Stop,
) -> Result<EncodedPublication> {
    encode_within(store, order, producer, stop, RECLAIM_WAIT)
}

fn encode_within(
    store: &PublicationStore,
    order: &EncodeOrder,
    producer: &str,
    stop: &Stop,
    wait: Duration,
) -> Result<EncodedPublication> {
    let artifact = order.artifact_id;
    if let Some(done) = EncodedPublication::read(store, &artifact)?
        && done.operation_id == order.operation_id
        && done.objects().iter().all(|o| store.holds(&o.name, o.size))
        // One that references layers is not what an order that carries them asks for.
        && (done.referenced().is_empty() || order.references())
    {
        return Ok(done);
    }
    let Some(row) = &order.artifact else {
        return ArtifactGoneSnafu { artifact }.fail();
    };
    let mut phases = Phases::begin();
    // The objects an encode writes are named only once its record is: reclamation waits for it.
    let _activity = store
        .encoding_within(wait, stop)?
        .ok_or_else(crate::PublicationError::reclaiming)?;
    phases.ended(PublicationPhase::Wait);
    let chained = check_plans(order, row)?;
    // A plan that reads no file of the closure for a disk or a memory: its layers lie elsewhere.
    let unread: Vec<&str> = [
        match &order.memory {
            Some(MemoryPlan::Sealed { file, .. }) => Some(file.as_str()),
            None | Some(MemoryPlan::Blob | MemoryPlan::Encode { .. }) => None,
        },
        match &order.disk {
            Some(DiskPlan::Local(local)) => Some(local.file.as_str()),
            Some(DiskPlan::Cut(cut)) => Some(cut.file.as_str()),
            None | Some(DiskPlan::Blob | DiskPlan::Flat(_)) => None,
        },
    ]
    .into_iter()
    .flatten()
    .collect();
    let laid = store.lay_out(
        &artifact,
        &order.operation_id,
        &row.checkpoint,
        &row.layout,
        &unread,
    )?;
    phases.ended(PublicationPhase::Layout);
    stop.check()?;
    let entry_size = |name: &str| row.entry(name).map_or(0, |e| e.size);

    let encoder = DiskEncoder {
        store,
        compression: Default::default(),
        tenant: artifact.tenant(),
        producer,
        stop,
        reserve: 0,
    };
    let disk = match &order.disk {
        None | Some(DiskPlan::Blob) => None,
        Some(DiskPlan::Flat(flat)) => {
            let base = flat.base.as_deref().map(read_document).transpose()?;
            let encoder = DiskEncoder {
                compression: flat.compression,
                ..encoder
            };
            Some(encoder.flat(&laid.dir.join(&flat.blob), base.as_ref())?)
        }
        Some(DiskPlan::Local(local)) => Some(encode_local(encoder, local)?),
        Some(DiskPlan::Cut(cut)) => {
            let encoder = DiskEncoder {
                compression: cut.compression,
                ..encoder
            };
            let base = read_document(&cut.referenced)?;
            Some(encoder.local(LocalBase::Chain(&base), &cut.checkpoints)?)
        }
    };
    if let (Some(disk), Some(file)) = (&disk, chained.disk)
        && disk.document.virtual_size != entry_size(file)
    {
        return refused(format!(
            "a disk chain of {} bytes for `{file}` of {}",
            disk.document.virtual_size,
            entry_size(file)
        ));
    }
    if disk.is_some() {
        phases.ended(PublicationPhase::Disk);
    }
    stop.check()?;

    let memory = match &order.memory {
        None | Some(MemoryPlan::Blob) => None,
        Some(MemoryPlan::Encode { image, .. }) => Some(encode_seed(
            store,
            &SeedInput {
                image: &laid.dir.join(&image.image),
                state: &laid.dir.join(&image.state),
                regions: &image.regions,
                vmm: VmmIdentity {
                    backend: image.backend.clone(),
                    snapshot_format: image.snapshot_format.clone(),
                    cpu_template: image.cpu_template.clone(),
                },
                compression: image.compression,
                subject: artifact,
                producer,
            },
            stop,
        )?),
        Some(MemoryPlan::Sealed {
            chain, referenced, ..
        }) => Some(extended_chain(store, *chain, artifact, referenced)?),
    };
    if let (Some(memory), Some(file)) = (&memory, chained.memory)
        && memory.document.total_pages() * agentrun_artifact_format::PAGE_SIZE != entry_size(file)
    {
        return refused(format!(
            "a memory chain of {} pages for `{file}` of {} bytes",
            memory.document.total_pages(),
            entry_size(file)
        ));
    }
    if memory.is_some() {
        phases.ended(PublicationPhase::Memory);
    }
    stop.check()?;

    let (blobs, objects, manifest_object) = name_blobs(store, row, &laid.dir, &chained, stop)?;
    let manifest = Manifest {
        artifact_id: artifact,
        kind: row.kind,
        parent: row.parent,
        blobs,
    }
    .freeze()
    .context(FormatSnafu {
        what: "the closure's manifest",
    })?;
    if let Some(tools) = &order.tools {
        let object = tools_object(tools);
        store.link_object(&object.name, &tools.path, tools.size)?;
    }
    let chained_entry = |name: Option<&str>| {
        name.map(|name| ChainedEntry {
            name: name.to_owned(),
            size: entry_size(name),
        })
    };
    // An encode that folded the shared layers into others names none.
    let shared = match &order.disk {
        Some(DiskPlan::Local(local)) => local.shared,
        _ => None,
    };
    let rootfs_base = (shared.zip(disk.as_ref()))
        .and_then(|(base, disk)| base.is_under(disk.document.document()).then_some(base));
    let record = EncodedPublication {
        artifact_id: artifact,
        operation_id: order.operation_id,
        manifest: String::from_utf8_lossy(manifest.bytes()).into_owned(),
        manifest_digest: manifest.digest(),
        template: row.template.clone(),
        agent_version: row.agent_version,
        manifest_file: row.manifest_file.clone(),
        memory_image: chained_entry(chained.memory),
        rootfs: chained_entry(chained.disk),
        memory_chain: memory.as_ref().map(EncodedChain::of_memory),
        rootfs_chain: disk.as_ref().map(EncodedChain::of_disk),
        rootfs_base,
        tools: order.tools.clone(),
        toolkits: row.toolkits.clone(),
        // A document the store no longer holds (or one no root may name, not named by its
        // content) costs the root its images' records, nothing else.
        image_reads: row.image_reads.clone().filter(|object| {
            object.name.content().is_some() && store.holds(&object.name, object.size)
        }),
        blobs: objects,
        manifest_object,
    };
    PublicationStore::write_record(&store.encoded_path(&artifact), &record)?;
    phases.ended(PublicationPhase::Files);
    let objects = record.objects();
    METRICS.stored_objects_total.add(objects.len() as u64);
    let bytes: u64 = objects.iter().map(|object| object.size).sum();
    tracing::info!(%artifact, objects = objects.len(), bytes, total_ms = phases.total_ms(), %phases, "a publication is encoded");
    Ok(record)
}

/// The chain of the disk `local`, encoded into the store of `encoder`.
pub(crate) fn encode_local(encoder: DiskEncoder<'_>, local: &LocalDisk) -> Result<EncodedDisk> {
    let encoder = DiskEncoder {
        compression: local.compression,
        ..encoder
    };
    let recorded: Option<Vec<Extent>> = local.recorded.as_ref().map(|recorded| {
        recorded
            .iter()
            .map(|&[offset, length]| Extent { offset, length })
            .collect()
    });
    let encoded = |base| {
        let names = local.content_names;
        encoder.local_recorded(base, &local.deltas, names, recorded.as_deref())
    };
    match &local.base {
        DiskBase::Chain(path) => encoded(LocalBase::Held(&read_document(path)?)),
        DiskBase::Registered(base) => encoded(LocalBase::Chain(&read_document(&base.document)?)),
        DiskBase::Image(path) => {
            let document = local.derived_from.as_deref().map(read_document);
            match &document.transpose()? {
                Some(document) => encoded(LocalBase::Realized(path, document)),
                None => encoded(LocalBase::Image(path)),
            }
        }
    }
}

/// Reads each blob the publication stores once, names it by its content and puts it in the
/// store; the checkpoint manifest is stored as its canonical bytes.
fn name_blobs(
    store: &PublicationStore,
    row: &ArtifactRow,
    dir: &Path,
    chained: &Chained<'_>,
    stop: &Stop,
) -> Result<(Vec<Blob>, Vec<StoredObject>, ObjectName)> {
    let mut blobs = Vec::with_capacity(row.layout.len());
    let mut objects = Vec::with_capacity(row.layout.len());
    let mut manifest_object = None;
    for entry in &row.layout {
        if Some(entry.name.as_str()) == chained.memory || Some(entry.name.as_str()) == chained.disk
        {
            continue;
        }
        stop.check()?;
        let path: PathBuf = dir.join(&entry.name);
        let (digest, size) = if entry.name == row.manifest_file {
            let bytes = std::fs::read(&path).context(IoSnafu {
                op: "read",
                path: &path,
            })?;
            let canonical = canonical_manifest(&bytes, &[&row.checkpoint, dir])?;
            let digest = ObjectDigest::of_bytes(&canonical);
            store.write_object(&ObjectName::Content(digest), &canonical)?;
            manifest_object = Some(ObjectName::Content(digest));
            (digest, canonical.len() as u64)
        } else {
            let digest = hash_file(&path)?;
            store.link_object(&ObjectName::Content(digest), &path, entry.size)?;
            (digest, entry.size)
        };
        blobs.push(Blob {
            name: entry.name.clone(),
            digest,
            size,
            media_type: entry.media_type.clone(),
        });
        objects.push(StoredObject {
            name: ObjectName::Content(digest),
            size,
            media_type: entry.media_type.clone(),
        });
    }
    let Some(manifest_object) = manifest_object else {
        return refused("a closure without its checkpoint manifest");
    };
    Ok((blobs, objects, manifest_object))
}

#[cfg(test)]
#[path = "encode.test.rs"]
mod tests;
