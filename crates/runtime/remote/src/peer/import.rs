//! Reads from one named peer, with no origin and no discovery: an explicit import of a
//! handoff's recovery closure, and a running handoff's documents and objects.
//!
//! A peer answers busy while its view of the members trails the cell (a node that has just
//! started again asks it) or its share for this node is spent. Where the read has that one peer to
//! ask, it asks again until its deadline; an import with another holder to try answers busy at
//! once. A failed exchange is made again a few times. Any other answer ends the read.
//!
//! An import is refused before a worker is admitted where its deadline is not ahead or more
//! than 30 min ahead, its limits are out of range, or its source names no address or more
//! than 32. Two imports run at once; one past them waits for a worker in arrival order until its
//! deadline. The worker binds the attempt (`attempts/<attempt>/order.json`; a different request
//! for the same attempt is refused as invalid), fetches the root, then the chain documents,
//! links each complete local object and fetches the others 4 at a time from the named peer
//! alone (`super::objects`); after one object fails it starts no other and drives every started one
//! to its end. What it fetched whole is in the hydration store then, where the next attempt links
//! it.
//! A cancel writes a permanent marker; a busy writer makes the cancel retryable and leaves its
//! files intact.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Write};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_artifact_format::{
    ChainObject, ChainRef, DiskChainDocument, FormatError, GenerationData, MemoryChainDocument,
    ObjectName, PublicationRoot,
};
use agentrun_identity::{ObjectDigest, OperationId};
use agentrun_remote_reads::{PeerEndpoint, RequestClass, RequestScheduler};
use bytes::Bytes;
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;
use tokio::time::Instant;

use super::client::PeerClient;
use super::objects::{
    self, Fetched, Patience, Place, REQUESTS_AT_ONCE, Reads, TRIES_AGAIN, TRIES_AGAIN_OF_MANY,
    asked, fetch_object,
};
use super::wire::{DocumentRead, RootRead, version};
use crate::clock::{deadline, unix_millis};
use crate::durable::check_root;
use crate::error::{RemoteError, Result};
use crate::fill::StoreDirs;
use crate::records::peer::{
    CancelPeerImport, NamedPeer, PeerDocumentFetch, PeerFetched, PeerImport, PeerImported,
    PeerObjectsFetch, SizedDigest,
};

/// Imports run at once.
pub const IMPORT_WORKERS: usize = 2;
/// Objects fetched at once by one import or peer fetch.
pub const OBJECTS_AT_ONCE: usize = 4;
/// Bytes of one range read of an object.
pub const PEER_EXTENT: u64 = 4 << 20;
/// Named-peer fetches run at once.
pub const PEER_FETCHES: usize = 2;

/// The marker a cancel leaves in an attempt's directory.
pub const CANCELLED: &str = agentrun_node_channel::records::peer::IMPORT_CANCELLED;
/// The request an attempt is bound to.
pub const ORDER: &str = "order.json";

/// The endpoint a named peer is.
pub fn peer_of(source: &NamedPeer) -> Result<PeerEndpoint> {
    PeerEndpoint::parse(&source.endpoint, &source.instance, source.addresses.clone())
        .map_err(|e| RemoteError::refused(format!("the source is not a peer: {e}"), false))
}

/// Imports and named-peer fetches of one process.
#[derive(Debug)]
pub struct PeerImports {
    client: Arc<PeerClient>,
    root: PathBuf,
    object_dirs: Vec<PathBuf>,
    store: Option<Arc<StoreDirs>>,
    scheduler: RequestScheduler,
    workers: Arc<Semaphore>,
    fetches: Arc<Semaphore>,
    running: Mutex<HashSet<OperationId>>,
    /// The turn of each closure's imports: one imports at a time, and the next links what it
    /// installed.
    turns: Mutex<HashMap<agentrun_identity::ArtifactId, Arc<tokio::sync::Mutex<()>>>>,
}

struct RunningAttempt<'a> {
    imports: &'a PeerImports,
    attempt: OperationId,
}

impl Drop for RunningAttempt<'_> {
    fn drop(&mut self) {
        self.imports.running.lock().remove(&self.attempt);
    }
}

fn hex_digest(digest: &ObjectDigest) -> String {
    hex::encode(digest.as_bytes())
}

/// The key by which the request scheduler tells one requester from another.
fn key_of(of: &impl std::hash::Hash) -> u64 {
    use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
    BuildHasherDefault::<DefaultHasher>::default().hash_one(of)
}

fn blocking_error(error: tokio::task::JoinError) -> RemoteError {
    RemoteError::refused(error.to_string(), true)
}

impl PeerImports {
    /// Imports into `root/attempts/`, linking complete objects of `object_dirs` and keeping what
    /// it fetches in `store` too, where there is one.
    pub fn new(
        client: Arc<PeerClient>,
        root: PathBuf,
        object_dirs: Vec<PathBuf>,
        store: Option<Arc<StoreDirs>>,
        scheduler: RequestScheduler,
    ) -> Arc<Self> {
        Arc::new(PeerImports {
            client,
            root,
            object_dirs,
            store,
            scheduler,
            workers: Arc::new(Semaphore::new(IMPORT_WORKERS)),
            fetches: Arc::new(Semaphore::new(PEER_FETCHES)),
            running: Mutex::new(HashSet::new()),
            turns: Mutex::new(HashMap::new()),
        })
    }

    /// The turn of `artifact`'s imports; every turn no import waits for any more is forgotten.
    pub(crate) fn turn_of(
        &self,
        artifact: agentrun_identity::ArtifactId,
    ) -> Arc<tokio::sync::Mutex<()>> {
        let mut turns = self.turns.lock();
        turns.retain(|_, turn| Arc::strong_count(turn) > 1);
        Arc::clone(turns.entry(artifact).or_default())
    }

    /// The closures with a turn kept.
    #[cfg(test)]
    pub(crate) fn turns(&self) -> usize {
        self.turns.lock().len()
    }

    /// The client.
    pub fn client(&self) -> &Arc<PeerClient> {
        &self.client
    }

    fn attempt_dir(&self, attempt: &OperationId) -> PathBuf {
        self.root.join("attempts").join(attempt.to_string())
    }

    /// Imports the closure `request` names.
    pub async fn import(self: &Arc<Self>, request: PeerImport) -> Result<PeerImported> {
        if let Some(reason) = request.refusal(unix_millis()) {
            return Err(RemoteError::refused(reason, false));
        }
        let peer = peer_of(&request.source)?;
        let dir = self.attempt_dir(&request.attempt);
        if dir.join(CANCELLED).exists() {
            return Err(RemoteError::refused("the import was cancelled", false));
        }
        let Some(until) = deadline(request.deadline_unix_millis) else {
            return Err(RemoteError::refused("the import's deadline passed", true));
        };
        // Imports of one closure take turns: a hold sent again while the first still fetches
        // links what the first installed instead of fetching it a second time.
        let turn = self.turn_of(request.artifact);
        let _turn = tokio::time::timeout_at(until, turn.lock())
            .await
            .map_err(|_| RemoteError::refused("the import's deadline passed", true))?;
        let worker = tokio::time::timeout_at(until, Arc::clone(&self.workers).acquire_owned())
            .await
            .map_err(|_| RemoteError::refused("no import worker before the deadline", true))?
            .map_err(|_| RemoteError::refused("the import workers closed", true))?;
        if !self.running.lock().insert(request.attempt) {
            return Err(RemoteError::refused(
                "the attempt is already importing",
                true,
            ));
        }
        let _running = RunningAttempt {
            imports: self,
            attempt: request.attempt,
        };
        let outcome = tokio::time::timeout_at(until, self.run_import(&request, &peer, &dir, until))
            .await
            .unwrap_or_else(|_| Err(RemoteError::refused("the import's deadline passed", true)));
        drop(worker);
        outcome
    }

    async fn run_import(
        self: &Arc<Self>,
        request: &PeerImport,
        peer: &PeerEndpoint,
        dir: &Path,
        until: Instant,
    ) -> Result<PeerImported> {
        self.bind(request, dir).await?;
        let mut fetched_bytes = 0u64;
        let patience = Patience {
            busy_until: if request.sole_source {
                until
            } else {
                Instant::now()
            },
            again: if request.sole_source {
                TRIES_AGAIN
            } else {
                TRIES_AGAIN_OF_MANY
            },
            until,
        };
        let root = asked(patience, "a closure's root", || {
            self.client.root(
                peer,
                RootRead {
                    version: version(),
                    request_id: PeerClient::request_id(),
                    artifact_id: request.artifact.to_string(),
                    manifest_digest: request.manifest.as_bytes().to_vec(),
                    root_digest: request.root.as_bytes().to_vec(),
                    tenant_id: String::new(),
                    ends: Some(self.client.ends(peer)),
                    operation_id: request.attempt.as_bytes().to_vec(),
                    maximum_bytes: request.limits.document_bytes.min(4 << 20),
                },
                until,
            )
        })
        .await
        .map_err(RemoteError::from)?;
        check_root(&root, &request.root, &request.artifact, &request.manifest)?;
        fetched_bytes += root.len() as u64;
        let mut document_bytes = root.len() as u64;
        write_file(dir.join("root"), root.clone()).await?;
        let decoded = PublicationRoot::decode(&root)
            .map_err(|e| RemoteError::refused(format!("the root is refused: {e}"), false))?
            .into_root();
        for chain in [&decoded.memory_chain, &decoded.rootfs_chain]
            .into_iter()
            .flatten()
        {
            self.check_cancelled(dir)?;
            let digest = ObjectDigest::from_bytes(*chain.document.as_bytes());
            let left = request.limits.document_bytes.saturating_sub(document_bytes);
            if left == 0 {
                return Err(RemoteError::refused(
                    "the closure's documents pass the import's limit",
                    false,
                ));
            }
            let document = self.document(peer, &digest, left, patience).await?;
            fetched_bytes += document.len() as u64;
            document_bytes += document.len() as u64;
            agrees(chain, &document)?;
            write_file(dir.join("documents").join(hex_digest(&digest)), document).await?;
        }
        let mut objects: BTreeMap<ObjectDigest, u64> = BTreeMap::new();
        for chain in [&decoded.memory_chain, &decoded.rootfs_chain]
            .into_iter()
            .flatten()
        {
            for object in &chain.objects {
                if let ObjectName::Content(digest) = object.name {
                    objects.insert(digest, object.size);
                }
            }
        }
        for blob in &decoded.manifest.document().blobs {
            objects.insert(blob.digest, blob.size);
        }
        for named in [&decoded.tools, &decoded.image_reads].into_iter().flatten() {
            if let ObjectName::Content(digest) = named.name {
                objects.insert(digest, named.size);
            }
        }
        let count = objects.len() as u64;
        let bytes: u64 = objects.values().sum();
        if count > u64::from(request.limits.objects) || bytes > request.limits.bytes {
            return Err(RemoteError::refused(
                format!("the closure's {count} objects of {bytes} bytes pass the import's limits"),
                false,
            ));
        }
        let objects_dir = dir.join("objects");
        let wanted: Vec<SizedDigest> = objects
            .into_iter()
            .map(|(digest, size)| SizedDigest { digest, size })
            .collect();
        let started = Instant::now();
        let to_fetch = {
            let imports = Arc::clone(self);
            let (wanted, attempt, into) = (wanted.clone(), dir.to_path_buf(), objects_dir.clone());
            objects::blocking(move || imports.link_or_place(&wanted, &attempt, &into)).await?
        };
        let linked = wanted.len() - to_fetch.len();
        let reads = self.reads(peer, Gather::Import, key_of(&request.attempt), patience);
        let (fetched_objects, fetched, failure) = self.gather(&reads, to_fetch, Some(dir)).await;
        fetched_bytes += fetched;
        tracing::info!(
            attempt = %request.attempt,
            artifact = %request.artifact,
            linked,
            fetched = fetched_objects.len(),
            fetched_bytes,
            bytes,
            took_ms = started.elapsed().as_millis(),
            whole = failure.is_none(),
            "the objects of a closure were gathered from a peer"
        );
        if let Some(failure) = failure {
            return Err(failure);
        }
        let check = objects_dir.clone();
        let sizes: Vec<SizedDigest> = wanted.clone();
        tokio::task::spawn_blocking(move || {
            for object in sizes {
                let path = check.join(ObjectName::Content(object.digest).to_string());
                let held = std::fs::metadata(&path)
                    .map(|m| m.len())
                    .unwrap_or(u64::MAX);
                if held != object.size {
                    return Err(RemoteError::refused(
                        format!("{} holds {held} bytes, not {}", path.display(), object.size),
                        true,
                    ));
                }
            }
            Ok(())
        })
        .await
        .map_err(blocking_error)??;
        Ok(PeerImported {
            attempt: request.attempt,
            artifact: request.artifact,
            manifest: request.manifest,
            root: request.root,
            objects: u32::try_from(count).unwrap_or(u32::MAX),
            bytes,
            fetched_bytes,
        })
    }

    async fn bind(&self, request: &PeerImport, dir: &Path) -> Result<()> {
        let order = serde_json::to_vec(request)
            .map_err(|e| RemoteError::refused(format!("the order does not encode: {e}"), false))?;
        let path = dir.join(ORDER);
        let dir = dir.to_path_buf();
        tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&dir).map_err(|e| RemoteError::refused(e.to_string(), true))?;
            match std::fs::read(&path) {
                Ok(held) => {
                    let held: Option<PeerImport> = serde_json::from_slice(&held).ok();
                    let ours: Option<PeerImport> = serde_json::from_slice(&order).ok();
                    if held != ours {
                        return Err(RemoteError::refused(
                            "a different request is bound to this attempt",
                            false,
                        ));
                    }
                    Ok(())
                }
                Err(_) => crate::records::store_bytes(&path, &order),
            }
        })
        .await
        .map_err(blocking_error)?
    }

    fn check_cancelled(&self, dir: &Path) -> Result<()> {
        if dir.join(CANCELLED).exists() {
            return Err(RemoteError::refused("the import was cancelled", false));
        }
        Ok(())
    }

    /// Fences an import: a permanent marker; a busy writer makes the cancel retryable.
    pub async fn cancel(&self, request: CancelPeerImport) -> Result<()> {
        let dir = self.attempt_dir(&request.attempt);
        let marker = dir.join(CANCELLED);
        tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&dir)
                .and_then(|()| std::fs::write(&marker, b""))
                .map_err(|e| RemoteError::refused(e.to_string(), true))
        })
        .await
        .map_err(blocking_error)??;
        if self.running.lock().contains(&request.attempt) {
            return Err(RemoteError::refused(
                "the import's writer is busy; its files stay",
                true,
            ));
        }
        Ok(())
    }

    /// Reads one document from `peer`, repeated as `patience` says.
    async fn document(
        &self,
        peer: &PeerEndpoint,
        digest: &ObjectDigest,
        maximum: u64,
        patience: Patience,
    ) -> Result<Bytes> {
        let document = asked(patience, "a document", || {
            self.client.document(
                peer,
                DocumentRead {
                    version: version(),
                    request_id: PeerClient::request_id(),
                    digest: digest.as_bytes().to_vec(),
                    ends: Some(self.client.ends(peer)),
                    maximum_bytes: maximum.clamp(1, 16 << 20),
                },
                patience.until,
            )
        })
        .await
        .map_err(RemoteError::from)?;
        let hashed: [u8; 32] = Sha256::digest(&document).into();
        if hashed != *digest.as_bytes() {
            return Err(RemoteError::refused(
                format!("the document {digest} does not hash to its digest"),
                false,
            ));
        }
        Ok(document)
    }

    /// Reads one document whole from the named peer.
    pub async fn fetch_document(&self, request: PeerDocumentFetch) -> Result<Bytes> {
        if let Some(reason) = request.refusal() {
            return Err(RemoteError::refused(reason, false));
        }
        let peer = peer_of(&request.source)?;
        let Some(until) = deadline(request.deadline_unix_millis) else {
            return Err(RemoteError::refused("the fetch's deadline passed", true));
        };
        let _turn = tokio::time::timeout_at(until, Arc::clone(&self.fetches).acquire_owned())
            .await
            .map_err(|_| RemoteError::refused("the fetch's deadline passed", true))?;
        let patience = Patience::of_the_only_holder(until);
        self.document(&peer, &request.digest, request.maximum_bytes, patience)
            .await
    }

    /// Fetches into `store` the objects of `request` it does not hold complete.
    pub async fn fetch_objects(
        &self,
        request: PeerObjectsFetch,
        store: &StoreDirs,
    ) -> Result<PeerFetched> {
        if let Some(reason) = request.refusal() {
            return Err(RemoteError::refused(reason, false));
        }
        let peer = peer_of(&request.source)?;
        let Some(until) = deadline(request.deadline_unix_millis) else {
            return Err(RemoteError::refused("the fetch's deadline passed", true));
        };
        let _turn = tokio::time::timeout_at(until, Arc::clone(&self.fetches).acquire_owned())
            .await
            .map_err(|_| RemoteError::refused("the fetch's deadline passed", true))?;
        let mut held = Vec::new();
        let mut missing = Vec::new();
        for object in &request.objects {
            if store
                .holder(&ObjectName::Content(object.digest), object.size)
                .is_some()
            {
                held.push(*object);
                continue;
            }
            let Some(dir) = store.place(&ObjectName::Content(object.digest), object.size) else {
                return Err(RemoteError::refused("the store has no directory", false));
            };
            missing.push((*object, Placed::Store(Place::in_store(&dir, object))));
        }
        let reads = self.reads(
            &peer,
            Gather::Ahead,
            key_of(&request.manifest),
            Patience::of_the_only_holder(until),
        );
        let (fetched, fetched_bytes, failure) = self.gather(&reads, missing, None).await;
        held.extend(fetched);
        Ok(PeerFetched {
            objects: held.iter().map(|o| o.digest).collect(),
            bytes: held.iter().map(|o| o.size).sum(),
            fetched_bytes,
            failure: failure.map(|error| error.to_string()),
        })
    }

    /// The reads of one gathering from `peer`.
    fn reads(&self, peer: &PeerEndpoint, gather: Gather, key: u64, patience: Patience) -> Reads {
        Reads {
            client: Arc::clone(&self.client),
            peer: peer.clone(),
            scheduler: self.scheduler.clone(),
            class: gather.class(),
            key,
            places: Arc::new(Semaphore::new(REQUESTS_AT_ONCE)),
            patience,
        }
    }

    /// Fetches each of `objects` to its place, [`OBJECTS_AT_ONCE`] at a time. After one fails no
    /// other starts; the started ones run to their end. Answers the objects now at their
    /// places, the bytes the peer sent, and the first failure.
    async fn gather(
        &self,
        reads: &Reads,
        objects: Vec<(SizedDigest, Placed)>,
        attempt: Option<&Path>,
    ) -> (Vec<SizedDigest>, u64, Option<RemoteError>) {
        let mut done = Vec::new();
        let mut fetched_bytes = 0u64;
        let mut failure: Option<RemoteError> = None;
        let mut tasks = tokio::task::JoinSet::new();
        let mut queue = objects.into_iter();
        loop {
            while failure.is_none() && tasks.len() < OBJECTS_AT_ONCE {
                if let Some(dir) = attempt
                    && dir.join(CANCELLED).exists()
                {
                    failure = Some(RemoteError::refused("the import was cancelled", false));
                    break;
                }
                let Some((object, placed)) = queue.next() else {
                    break;
                };
                let reads = reads.clone();
                tasks.spawn(async move {
                    let fetched = placed.fetch(&reads, object).await?;
                    Ok::<_, RemoteError>((object, fetched))
                });
            }
            let Some(joined) = tasks.join_next().await else {
                break;
            };
            match joined {
                Ok(Ok((object, fetched))) => {
                    fetched_bytes += fetched;
                    done.push(object);
                }
                Ok(Err(error)) => {
                    failure.get_or_insert(error);
                }
                Err(error) => {
                    failure.get_or_insert(blocking_error(error));
                }
            }
        }
        (done, fetched_bytes, failure)
    }

    /// Links into `objects_dir` what the node holds of `wanted`, and answers where each of the
    /// others is to be fetched to. Blocking.
    fn link_or_place(
        &self,
        wanted: &[SizedDigest],
        attempt: &Path,
        objects_dir: &Path,
    ) -> std::io::Result<Vec<(SizedDigest, Placed)>> {
        std::fs::create_dir_all(objects_dir)?;
        // A store on another filesystem would hold a second copy of every object: the import
        // keeps its own only.
        let here = std::fs::metadata(objects_dir)?.dev();
        let beside = |dir: &PathBuf| std::fs::metadata(dir).is_ok_and(|held| held.dev() == here);
        let mut to_fetch = Vec::new();
        for object in wanted {
            let name = ObjectName::Content(object.digest);
            let target = objects_dir.join(name.to_string());
            if link_held(&self.object_dirs, object, &target) {
                continue;
            }
            let store = (self.store.as_ref())
                .and_then(|store| store.place(&name, object.size))
                .filter(beside);
            to_fetch.push((
                *object,
                Placed::Import {
                    store: store.map(|dir| Place::in_store(&dir, object)),
                    own: Place {
                        staging: attempt.join("staging").join(object.digest.to_string()),
                        target,
                    },
                },
            ));
        }
        Ok(to_fetch)
    }
}

/// Where an object is fetched to.
#[derive(Clone, Debug)]
enum Placed {
    /// Into a store, for whoever reads it there.
    Store(Place),
    /// Into an import's attempt. It goes through the store first, where the node has one beside
    /// the attempts: an import that fails then leaves what it fetched to the next one. Where
    /// another writer has the store's file, which may be a fill that nobody waits for, the import
    /// fetches a file of its own.
    Import { store: Option<Place>, own: Place },
}

impl Placed {
    /// Brings `object` here; answers the bytes the peer sent.
    async fn fetch(self, reads: &Reads, object: SizedDigest) -> Result<u64> {
        let (store, own) = match self {
            Placed::Store(place) => {
                return match fetch_object(reads, object, &place, true).await? {
                    Fetched::Whole(bytes) => Ok(bytes),
                    Fetched::Elsewhere => Ok(0),
                };
            }
            Placed::Import { store, own } => (store, own),
        };
        let mut fetched = 0;
        if let Some(store) = store
            && let Fetched::Whole(bytes) = fetch_object(reads, object, &store, false).await?
        {
            fetched = bytes;
            let (from, to) = (store.target, own.target.clone());
            let linked = objects::blocking(move || Ok(link_file(&from, &object, &to))).await?;
            if linked {
                return Ok(fetched);
            }
            // The store let it go already.
        }
        match fetch_object(reads, object, &own, true).await? {
            Fetched::Whole(bytes) => Ok(fetched + bytes),
            Fetched::Elsewhere => Ok(fetched),
        }
    }
}

/// Who waits for the objects that are gathered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Gather {
    /// An import: a guest that stands still, or a start, waits for the whole closure. What the
    /// node holds already is linked.
    Import,
    /// The objects of a round, fetched ahead while their guest runs.
    Ahead,
}

impl Gather {
    /// The class its requests wait in. A fill's floor is what the guests of this node leave it, so
    /// a stopped guest's last objects would come one at a time behind other sandboxes' fills.
    fn class(self) -> RequestClass {
        match self {
            Gather::Import => RequestClass::Startup,
            Gather::Ahead => RequestClass::MemoryFill,
        }
    }
}

/// Links the complete local copy of `object` at `target` under a private name, copying across
/// filesystems; `false` where the node holds none.
fn link_held(dirs: &[PathBuf], object: &SizedDigest, target: &Path) -> bool {
    let name = ObjectName::Content(object.digest).to_string();
    dirs.iter()
        .any(|dir| link_file(&dir.join(&name), object, target))
}

/// Refuses a chain's `document` that names an object, or a size of one, that the root's entry of
/// the chain does not: the closure would lack it, and its guest find that out.
fn agrees(chain: &ChainRef, document: &[u8]) -> Result<()> {
    let refused = |what: String| Err(RemoteError::refused(what, false));
    let named = match objects_of(document) {
        Ok(named) => named,
        Err(error) => return refused(format!("a chain's document is refused: {error}")),
    };
    let listed: BTreeMap<ObjectName, u64> = (chain.objects.iter())
        .map(|object| (object.name, object.size))
        .collect();
    match (named.iter()).find(|(name, size)| listed.get(name) != Some(size)) {
        Some((name, size)) => refused(format!(
            "the root's list of a chain does not name {name} of {size} bytes, which the chain needs"
        )),
        None => Ok(()),
    }
}

/// What a memory or a disk chain's `document` names.
fn objects_of(document: &[u8]) -> std::result::Result<Vec<(ObjectName, u64)>, FormatError> {
    let sized = |object: &ChainObject| (object.name, object.size);
    let memory = match MemoryChainDocument::decode(document) {
        Ok(memory) => memory,
        Err(_) => {
            let disk = DiskChainDocument::decode(document)?;
            return Ok((disk.document().lowers.iter())
                .map(|layer| (layer.name, layer.encoded_size))
                .collect());
        }
    };
    let memory = memory.document();
    let mut named = vec![sized(&memory.state)];
    for generation in &memory.generations {
        named.extend([sized(&generation.owned), sized(&generation.zero)]);
        match &generation.data {
            GenerationData::Empty => {}
            GenerationData::Raw { object } => named.push(sized(object)),
            GenerationData::Zfile { object, index, .. } => {
                named.extend([sized(object), sized(index)]);
            }
        }
    }
    Ok(named)
}

/// Links the file at `source` at `target` where it is `object` whole. Across filesystems it is
/// copied, and the copy checked: a full disk or a bad sector would leave one of the right size.
fn link_file(source: &Path, object: &SizedDigest, target: &Path) -> bool {
    let whole = std::fs::metadata(source).is_ok_and(|m| m.is_file() && m.len() == object.size);
    if !whole {
        return false;
    }
    let _ = std::fs::remove_file(target);
    std::fs::hard_link(source, target).is_ok()
        || copy_whole(source, object, target).unwrap_or(false)
}

/// Copies `source` to `target` and answers whether its bytes were `object`'s; a copy that is not is
/// removed.
fn copy_whole(source: &Path, object: &SizedDigest, target: &Path) -> std::io::Result<bool> {
    let mut from = std::fs::File::open(source)?;
    let mut into = std::fs::File::create(target)?;
    let mut hash = Sha256::new();
    let mut buffer = vec![0u8; 1 << 20];
    loop {
        let read = match from.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => {
                let _ = std::fs::remove_file(target);
                return Err(error);
            }
        };
        let bytes = buffer.get(..read).unwrap_or_default();
        hash.update(bytes);
        if let Err(error) = into.write_all(bytes) {
            let _ = std::fs::remove_file(target);
            return Err(error);
        }
    }
    let is_whole = hash.finalize().as_slice() == object.digest.as_bytes();
    if !is_whole {
        let _ = std::fs::remove_file(target);
    }
    Ok(is_whole)
}

async fn write_file(path: PathBuf, bytes: Bytes) -> Result<()> {
    tokio::task::spawn_blocking(move || {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| RemoteError::refused(e.to_string(), true))?;
        }
        crate::records::store_bytes(&path, &bytes)
    })
    .await
    .map_err(blocking_error)?
}

#[cfg(test)]
#[path = "import.test.rs"]
mod tests;
