//! The reads of a publication the node restores from and does not hold: the root a durable
//! location names, read through the remote process and kept frozen under its location, in memory
//! and as a file, so later restores of the checkpoint read none again; and the start the root makes: the closure's files
//! (each by the physical copy the root binds, or written from the bytes the root carries), the
//! disks the publication stores as chains, and what the checkpoint's record keeps.
//!
//! The root anchors the restore: it must bind the artifact and the manifest the descriptor
//! names, and name the same disk and memory chains. The root of a checkpoint only peers hold is
//! the one the hold imported into the node's publication store, read there by its name, as are
//! the chain documents and objects the import installed. A blob is read from the copy the root binds,
//! never through the store. Memory the publication stores as a chain is served by the remote
//! process's memory device: the closure names the chain and its memory file is a hole.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_artifact_format::{
    ChainedFile, Closure, CopyEntry, DecodedRoot, DiskChainDocument, MemoryChainDocument,
    ObjectName, PublicationRoot, root_name,
};
use agentrun_domain::{BootShape, Size};
use agentrun_error::BoxError;
use agentrun_identity::{ArtifactId, ContentDigest, ObjectDigest, SandboxId, TenantId};
use agentrun_network_policy::MAX_DOCUMENT_BYTES;
use agentrun_node_channel::records::backing::Grant;
use agentrun_node_channel::records::peer::{PeerSeed, SeedPeer};
use agentrun_publication::ChainBase;
use agentrun_publication::store::{OBJECTS_DIR, ROOTS_DIR};
use ahash::AHashMap;
use parking_lot::Mutex;

use crate::entry::carried_policy::NETWORK_POLICY;
use crate::entry::{CarriedFile, RemoteCheckpoint, RemoteDisk};
use crate::error::EngineError;
use crate::subsystems::assembly::{ServedChain, ServedClosure};
use crate::subsystems::read_roots::{READ_ROOTS_BYTES, ReadRoots};
use crate::subsystems::remote::{RemoteChannel, RemoteFile, RootRead, StatedObject};

/// The most bytes of roots the reader keeps.
pub const KEPT_ROOT_BYTES: usize = 64 << 20;

/// Where a publication's root and documents are read: the remote process.
pub trait PublicationReads: Send + Sync {
    /// The stored root `read` names, validated against the artifact and manifest it must bind.
    fn read_root(&self, read: RootRead<'_>) -> Result<Vec<u8>, BoxError>;
    /// The document at `key` of the durable origin, whole.
    fn fetch_document(&self, key: &str, deadline_unix_ms: u64) -> Result<Vec<u8>, BoxError>;

    /// Whether each of `objects` holds the bytes its digest names, read whole from the durable
    /// origin.
    fn verify_objects(
        &self,
        objects: &[StatedObject],
        deadline_unix_ms: u64,
    ) -> Result<Vec<bool>, BoxError> {
        let holds =
            |object: &StatedObject| {
                let bytes = self.fetch_document(&object.key, deadline_unix_ms)?;
                Ok(bytes.len() as u64 == object.size
                    && ObjectDigest::of_bytes(&bytes) == object.digest)
            };
        objects.iter().map(holds).collect()
    }

    /// Names the peers that hold what a restore is about to read, until the seed expires.
    fn seed_peers(&self, _seed: &PeerSeed) -> Result<(), BoxError> {
        Ok(())
    }
}

impl PublicationReads for RemoteChannel {
    fn verify_objects(
        &self,
        objects: &[StatedObject],
        deadline_unix_ms: u64,
    ) -> Result<Vec<bool>, BoxError> {
        RemoteChannel::verify_objects(self, objects, deadline_unix_ms).map_err(BoxError::new)
    }

    fn seed_peers(&self, seed: &PeerSeed) -> Result<(), BoxError> {
        RemoteChannel::seed_peers(self, seed).map_err(BoxError::new)
    }

    fn read_root(&self, read: RootRead<'_>) -> Result<Vec<u8>, BoxError> {
        RemoteChannel::read_root(self, read).map_err(BoxError::new)
    }

    fn fetch_document(&self, key: &str, deadline_unix_ms: u64) -> Result<Vec<u8>, BoxError> {
        RemoteChannel::fetch_document(self, key, deadline_unix_ms).map_err(BoxError::new)
    }
}

/// A published checkpoint a start restores, as its authorized descriptor names it.
#[derive(Clone, Copy, Debug)]
pub struct PublishedCheckpoint<'a> {
    /// The checkpoint.
    pub artifact: ArtifactId,
    /// Its manifest's content digest.
    pub manifest: ContentDigest,
    /// Its durable location: the root.
    pub location: &'a str,
    /// The tenant the restore reads for.
    pub reader: TenantId,
    /// The sandbox the restore creates, which the fetched record names.
    pub sandbox: SandboxId,
    /// The disk chain's document the descriptor names.
    pub rootfs_chain: Option<ObjectDigest>,
    /// The memory chain's document the descriptor names.
    pub memory_chain: Option<ObjectDigest>,
    /// The CPU template the captured run started as.
    pub cpu_template: &'a str,
    /// The startup checkpoint whose memory lies under this one's, as the descriptor names it.
    pub memory_base: Option<ArtifactId>,
    /// The size at the capture, where the descriptor names it; the closure's own description
    /// is the truth once it is laid out.
    pub size: Option<Size>,
    /// The writable disk, in MiB, where the descriptor names it.
    pub disk_mib: Option<u64>,
    /// When the reads give up, Unix milliseconds.
    pub deadline_unix_ms: u64,
    /// The nodes the descriptor names as holders of the checkpoint: a restore reads from them
    /// from its first read.
    pub holders: &'a [SeedPeer],
    /// The root of a checkpoint only peers hold, which the hold imported into the node's
    /// publication store: read there, by its name, and never from an origin.
    pub held_root: Option<ObjectDigest>,
}

/// The most digests and the most peers one seed names.
pub const SEED_MOST: usize = 8;
/// How long a seed is good for.
pub const SEED_LIFE_SECS: u64 = 120;

/// The seed a restore of `asked` tells the remote process before it reads anything: the
/// holders, and the digests of the root, which is read first, of the manifest and of each chain
/// document, for 120 s. None where the descriptor names no holder.
pub fn seed_of(asked: &PublishedCheckpoint<'_>, now_unix_secs: u64) -> Option<PeerSeed> {
    if asked.holders.is_empty() {
        return None;
    }
    let mut digests = Vec::with_capacity(4);
    digests.extend(asked.held_root.or_else(|| root_at(asked.location)));
    digests.push(ObjectDigest::from_bytes(*asked.manifest.as_bytes()));
    digests.extend(asked.rootfs_chain);
    digests.extend(asked.memory_chain);
    digests.truncate(SEED_MOST);
    Some(PeerSeed {
        digests,
        peers: asked.holders.iter().take(SEED_MOST).cloned().collect(),
        expires_at: now_unix_secs + SEED_LIFE_SECS,
    })
}

/// The digest in a root's durable location, whose last part is `<digest>.<copy>`.
fn root_at(location: &str) -> Option<ObjectDigest> {
    let (digest, _) = location.rsplit(['/', '@']).next()?.split_once('.')?;
    ObjectDigest::parse(digest).ok()
}

/// The `stored` root of `asked`, decoded, where it binds the artifact and the manifest asked for.
fn bound_root<'a>(
    asked: &PublishedCheckpoint<'_>,
    stored: &'a [u8],
) -> Result<DecodedRoot<'a>, EngineError> {
    let decoded = PublicationRoot::decode(stored).map_err(|error| {
        EngineError::undecoded(format!("the root of {}", asked.artifact), &error)
    })?;
    let root = decoded.root();
    if root.artifact_id != asked.artifact {
        return Err(unavailable(format!(
            "the root names {}, not {}",
            root.artifact_id, asked.artifact
        )));
    }
    if root.manifest_digest() != asked.manifest {
        return Err(unavailable(format!(
            "the root binds manifest {}, not {}",
            root.manifest_digest(),
            asked.manifest
        )));
    }
    Ok(decoded)
}

/// The roots read, kept by location, oldest first out.
#[derive(Debug, Default)]
struct Kept {
    roots: AHashMap<String, Arc<[u8]>>,
    order: VecDeque<String>,
    bytes: usize,
}

impl Kept {
    fn get(&self, location: &str) -> Option<Arc<[u8]>> {
        self.roots.get(location).cloned()
    }

    fn keep(&mut self, location: &str, bytes: Arc<[u8]>, limit: usize) {
        if bytes.len() > limit || self.roots.contains_key(location) {
            return;
        }
        while self.bytes + bytes.len() > limit {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(dropped) = self.roots.remove(&oldest) {
                self.bytes -= dropped.len();
            }
        }
        self.bytes += bytes.len();
        self.order.push_back(location.to_owned());
        self.roots.insert(location.to_owned(), bytes);
    }
}

/// The reader of the publications the node restores from.
pub struct PublishedReader {
    reads: Arc<dyn PublicationReads>,
    kept: Mutex<Kept>,
    limit: usize,
    /// The node's publication store, where a hold's import keeps the roots and documents it
    /// installed.
    store: Option<PathBuf>,
    /// The roots read, as files.
    files: Option<ReadRoots>,
}

impl std::fmt::Debug for PublishedReader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let kept = self.kept.lock();
        f.debug_struct("PublishedReader")
            .field("roots", &kept.roots.len())
            .field("bytes", &kept.bytes)
            .finish_non_exhaustive()
    }
}

fn unavailable(what: impl Into<String>) -> EngineError {
    EngineError::ArtifactUnavailable {
        what: what.into(),
        location: snafu::location!(),
    }
}

fn unsupported(what: impl Into<String>) -> EngineError {
    EngineError::Unsupported {
        what: what.into(),
        location: snafu::location!(),
    }
}

/// The key a closure's object is read by: the physical copy the root binds, else its name.
fn object_key(root: &PublicationRoot, name: ObjectName) -> String {
    match root.copy_of(&name) {
        Some(copy) => CopyEntry { name, copy }.object_key(),
        None => name.to_string(),
    }
}

/// The drive a chained disk file stands for: `drive-<index>.img`.
fn drive_of(file: &ChainedFile) -> Option<u32> {
    let index = file.name.strip_prefix("drive-")?.strip_suffix(".img")?;
    if index.is_empty() || (index.len() > 1 && index.starts_with('0')) {
        return None;
    }
    index.parse().ok()
}

impl PublishedReader {
    /// The reader over `reads`, keeping at most [`KEPT_ROOT_BYTES`] of roots.
    pub fn new(reads: Arc<dyn PublicationReads>) -> Self {
        PublishedReader::with_limit(reads, KEPT_ROOT_BYTES)
    }

    /// The reader over `reads`, keeping at most `limit` bytes of roots.
    pub fn with_limit(reads: Arc<dyn PublicationReads>, limit: usize) -> Self {
        PublishedReader {
            reads,
            kept: Mutex::new(Kept::default()),
            limit,
            store: None,
            files: None,
        }
    }

    /// The same reader finding what a hold imported in the publication store at `published`, and
    /// keeping there the roots it read.
    pub fn with_store(mut self, published: PathBuf) -> Self {
        self.files = Some(ReadRoots::new(
            published.join("read-roots"),
            READ_ROOTS_BYTES,
        ));
        self.store = Some(published);
        self
    }

    /// The bytes the publication store keeps under `relative`, where it keeps them.
    fn stored(&self, relative: &Path) -> Option<Vec<u8>> {
        std::fs::read(self.store.as_ref()?.join(relative)).ok()
    }

    /// The documents of the registered template `reference` names, read before
    /// `deadline_unix_ms`.
    pub fn registered(
        &self,
        reference: &agentrun_internal_api::models::RegisteredTemplateRef,
        deadline_unix_ms: u64,
    ) -> Result<crate::entry::RegisteredRoot, BoxError> {
        crate::entry::read_reference(&*self.reads, reference, deadline_unix_ms)
    }

    /// Whether each of `objects` holds the bytes its digest names, read whole from the durable
    /// origin before `deadline_unix_ms`.
    pub fn verify_objects(
        &self,
        objects: &[StatedObject],
        deadline_unix_ms: u64,
    ) -> Result<Vec<bool>, BoxError> {
        self.reads.verify_objects(objects, deadline_unix_ms)
    }

    /// The roots kept, and their bytes.
    pub fn kept(&self) -> (usize, usize) {
        let kept = self.kept.lock();
        (kept.roots.len(), kept.bytes)
    }

    fn root(&self, asked: &PublishedCheckpoint<'_>) -> Result<Arc<[u8]>, EngineError> {
        // A root only peers hold is the one the hold imported, checked against its name.
        if let Some(name) = asked.held_root {
            let relative = Path::new(ROOTS_DIR).join(name.to_string());
            let bytes = self.stored(&relative).ok_or_else(|| {
                unavailable(format!(
                    "the root {name} of {}, which only peers hold, was not imported",
                    asked.artifact
                ))
            })?;
            if root_name(&bytes) != name {
                return Err(unavailable(format!(
                    "the imported root of {} is not {name}",
                    asked.artifact
                )));
            }
            return Ok(bytes.into());
        }
        if let Some(bytes) = self.kept.lock().get(asked.location) {
            return Ok(bytes);
        }
        let files = self.files.as_ref();
        if let Some(bytes) = files.and_then(|files| files.get(asked.location)) {
            let bytes: Arc<[u8]> = bytes.into();
            let mut kept = self.kept.lock();
            kept.keep(asked.location, Arc::clone(&bytes), self.limit);
            return Ok(bytes);
        }
        let manifest = asked.manifest.to_string();
        let rootfs_chain = asked.rootfs_chain.map(|digest| digest.to_string());
        let bytes: Arc<[u8]> = self
            .reads
            .read_root(RootRead {
                artifact: &asked.artifact,
                manifest: &manifest,
                root: asked.location,
                tenant: &asked.reader,
                rootfs_chain: rootfs_chain.as_deref(),
                deadline_unix_ms: asked.deadline_unix_ms,
            })
            .map_err(|error| EngineError::Subsystem {
                subsystem: "remote process",
                what: "read a publication root",
                error,
                location: snafu::location!(),
            })?
            .into();
        self.kept
            .lock()
            .keep(asked.location, Arc::clone(&bytes), self.limit);
        if let Some(files) = files {
            files.keep(asked.location, &bytes);
        }
        Ok(bytes)
    }

    /// The canonical bytes of the inline network policy that the closure `asked` names carries;
    /// none where it carries none. The root it reads is the one the restore lays the closure out
    /// by, and is read once for both.
    pub fn network_policy(
        &self,
        asked: &PublishedCheckpoint<'_>,
    ) -> Result<Option<Vec<u8>>, EngineError> {
        self.seed(asked);
        let stored = self.root(asked)?;
        let decoded = bound_root(asked, &stored)?;
        let root = decoded.root();
        let mut blobs = root.manifest.document().blobs.iter();
        let Some(blob) = blobs.find(|blob| blob.name == NETWORK_POLICY) else {
            return Ok(None);
        };
        if blob.size > MAX_DOCUMENT_BYTES as u64 {
            return Err(unavailable(format!(
                "the network policy of {} has {} bytes",
                asked.artifact, blob.size
            )));
        }
        let name = ObjectName::Content(blob.digest);
        let mut carried = decoded.carried();
        let carried = carried.find_map(|(object, bytes)| (object.name == name).then_some(bytes));
        self.document(asked, root, carried, blob.digest, "fetch a network policy")
            .map(Some)
    }

    /// Tells the remote process the holders `asked` names, before anything of it is read. A seed
    /// is a hint: one the remote process refuses costs the restore nothing.
    fn seed(&self, asked: &PublishedCheckpoint<'_>) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs());
        if let Some(seed) = seed_of(asked, now)
            && let Err(error) = self.reads.seed_peers(&seed)
        {
            tracing::warn!(artifact = %asked.artifact, %error, "the holders were not seeded");
        }
    }

    /// A document of the closure `asked` names, checked against its `digest`: what the root
    /// `carried` of it, else what a hold imported, else its copy at the origin.
    fn document(
        &self,
        asked: &PublishedCheckpoint<'_>,
        root: &PublicationRoot,
        carried: Option<&[u8]>,
        digest: ObjectDigest,
        what: &'static str,
    ) -> Result<Vec<u8>, EngineError> {
        let name = ObjectName::Content(digest);
        // A document a hold imported is in the publication store.
        let imported = asked
            .held_root
            .and_then(|_| self.stored(&Path::new(OBJECTS_DIR).join(name.to_string())));
        let document = match (carried, imported) {
            (Some(bytes), _) => bytes.to_vec(),
            (None, Some(bytes)) => bytes,
            (None, None) => self
                .reads
                .fetch_document(&object_key(root, name), asked.deadline_unix_ms)
                .map_err(|error| EngineError::Subsystem {
                    subsystem: "remote process",
                    what,
                    error,
                    location: snafu::location!(),
                })?,
        };
        if ObjectDigest::of_bytes(&document) != digest {
            return Err(unavailable(format!(
                "a document of {} is not {digest}",
                asked.artifact
            )));
        }
        Ok(document)
    }

    /// The start of the published checkpoint `asked` names: the closure's files and the disks
    /// the publication stores as chains.
    pub fn checkpoint(
        &self,
        asked: &PublishedCheckpoint<'_>,
    ) -> Result<(RemoteCheckpoint, Vec<RemoteDisk>), EngineError> {
        self.seed(asked);
        let stored = self.root(asked)?;
        let decoded = bound_root(asked, &stored)?;
        let root = decoded.root();
        let chain_of = |chain: &Option<agentrun_artifact_format::ChainRef>| {
            chain
                .as_ref()
                .map(|chain| ObjectDigest::from_bytes(*chain.document.as_bytes()))
        };
        let rootfs_document = chain_of(&root.rootfs_chain);
        let memory_document = chain_of(&root.memory_chain);
        if asked.rootfs_chain.is_some() && asked.rootfs_chain != rootfs_document {
            return Err(unavailable(
                "the root names another disk chain than the descriptor",
            ));
        }
        if asked.memory_chain.is_some() && asked.memory_chain != memory_document {
            return Err(unavailable(
                "the root names another memory chain than the descriptor",
            ));
        }
        let Closure::Directory {
            manifest: manifest_file,
            memory_image,
            rootfs,
        } = &root.closure
        else {
            return Err(unsupported(
                "a checkpoint whose closure is a descriptor: this node lays out directories",
            ));
        };
        if memory_image.is_some() != root.memory_chain.is_some() {
            return Err(unavailable(
                "the root names a chained memory file and no memory chain, or the reverse",
            ));
        }
        let carried: AHashMap<ObjectName, &[u8]> = decoded
            .carried()
            .map(|(object, bytes)| (object.name, bytes))
            .collect();
        let document_of = |digest: ObjectDigest, what: &'static str| {
            let carried = carried.get(&ObjectName::Content(digest)).copied();
            self.document(asked, root, carried, digest, what)
        };

        // The memory a publication stores as a chain is served by the remote process: the
        // closure's memory file is a hole of its size.
        let mut holes = Vec::new();
        let mut served_memory = None;
        if let (Some(file), Some(chain)) = (memory_image, &root.memory_chain) {
            let digest = ObjectDigest::from_bytes(*chain.document.as_bytes());
            let document = document_of(digest, "fetch a memory chain document")?;
            let decoded = MemoryChainDocument::decode(&document).map_err(|error| {
                EngineError::undecoded(format!("the memory chain of {}", asked.artifact), &error)
            })?;
            // A round of a running handoff is a chain like any other but for the VMM it lacks.
            if decoded.document().vmm.is_rounds() {
                return Err(unsupported(format!(
                    "the memory chain of {} is a handoff's round, which names no VMM's state",
                    asked.artifact
                )));
            }
            let manifest = String::from_utf8(document).map_err(|_| {
                unavailable(format!(
                    "the memory chain of {} is not text",
                    asked.artifact
                ))
            })?;
            served_memory = Some(ServedChain {
                manifest,
                document: digest,
            });
            holes.push((file.name.clone(), file.size));
        }

        // Each blob: from the bytes the root carries, else from the copy it binds.
        let mut files = Vec::new();
        let mut held = Vec::new();
        for blob in &root.manifest.document().blobs {
            let name = ObjectName::Content(blob.digest);
            match carried.get(&name) {
                Some(bytes) if bytes.len() as u64 == blob.size => held.push(CarriedFile {
                    name: blob.name.clone(),
                    bytes: bytes.to_vec(),
                }),
                _ => files.push(RemoteFile {
                    digest: object_key(root, name),
                    size: blob.size,
                    name: blob.name.clone(),
                    source: Some(ObjectDigest::from_bytes(*asked.manifest.as_bytes())),
                }),
            }
        }

        // The disk the publication stores as a chain.
        let mut disks = Vec::new();
        if let Some(file) = rootfs {
            let Some(chain) = &root.rootfs_chain else {
                return Err(unavailable(
                    "the root names a chained disk and no disk chain",
                ));
            };
            let Some(drive) = drive_of(file) else {
                return Err(unsupported(format!(
                    "a chained disk `{}` that names no drive",
                    file.name
                )));
            };
            let digest = ObjectDigest::from_bytes(*chain.document.as_bytes());
            let document = document_of(digest, "fetch a disk chain document")?;
            let decoded = DiskChainDocument::decode(&document).map_err(|error| {
                EngineError::undecoded(format!("the disk chain of {}", asked.artifact), &error)
            })?;
            if decoded.document().virtual_size != file.size {
                return Err(unavailable(format!(
                    "a disk chain of {} bytes for `{}` of {}",
                    decoded.document().virtual_size,
                    file.name,
                    file.size
                )));
            }
            let base = root.rootfs_base.as_ref().and_then(|base| {
                Some(ChainBase {
                    layers: base.layers,
                    image: base.image.name.content()?,
                    size: base.image.size,
                })
            });
            disks.push(RemoteDisk {
                drive,
                document,
                base,
            });
        }

        // The checkpoint's toolkits, which the start takes at their indexes.
        let toolkits = root
            .toolkits
            .as_ref()
            .map(|text| serde_json::from_str::<crate::entry::toolkits::ToolkitStart>(text.as_str()))
            .transpose()
            .map_err(|error| {
                unavailable(format!(
                    "the toolkits of the root of {} do not read: {error}",
                    asked.artifact
                ))
            })?;
        let size = match asked.size {
            Some(size) => size,
            None => Size::new(1, 1).map_err(|error| EngineError::invalid(error.to_string()))?,
        };
        let boot_shape = BootShape::new(size.vcpus(), size.mem_mib(), false, None, false)
            .map_err(|error| EngineError::invalid(error.to_string()))?;
        let disk_mib = asked
            .disk_mib
            .or_else(|| rootfs.as_ref().map(|file| file.size.div_ceil(1 << 20)))
            .unwrap_or(0);
        Ok((
            RemoteCheckpoint {
                artifact_id: asked.artifact,
                source_sandbox: asked.sandbox,
                files,
                template: (!root.template.is_empty()).then(|| root.template.clone()),
                boot_shape,
                size,
                disk_mib,
                // The guest knows its hooks: one it does not hold answers that none ran.
                before_checkpoint: true,
                after_restore: true,
                agent_wire: root.agent_version.major,
                cpu_template: asked.cpu_template.to_owned(),
                memory_base: asked.memory_base,
                carried: held,
                manifest_file: Some(manifest_file.clone()),
                served: (served_memory.is_some() || !disks.is_empty()).then(|| ServedClosure {
                    source: asked.manifest.to_string(),
                    artifact: Some(asked.artifact),
                    grants: root
                        .copies
                        .iter()
                        .map(|entry| Grant {
                            blob: entry.name.to_string(),
                            copy: entry.copy,
                        })
                        .collect(),
                    memory: served_memory,
                    disks: Vec::new(),
                    // The template's images are named where the start learns the template.
                    images: Vec::new(),
                    image_reads: root.image_reads.map(|object| {
                        agentrun_node_channel::records::backing::ImageReadsRef {
                            digest: object.name.to_string(),
                            size: object.size,
                        }
                    }),
                }),
                holes,
                toolkits,
                image_reads: root
                    .image_reads
                    .map(|object| (object, object_key(root, object.name))),
                holds: Some((
                    ObjectDigest::from_bytes(*asked.manifest.as_bytes()),
                    root.referenced()
                        .into_iter()
                        .filter_map(|name| match name {
                            ObjectName::Content(digest) => Some(digest),
                            ObjectName::Assigned(_) => None,
                        })
                        .collect(),
                )),
            },
            disks,
        ))
    }
}

#[cfg(test)]
#[path = "published.test.rs"]
mod tests;
