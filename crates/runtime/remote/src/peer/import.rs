//! Reads from one named peer, with no origin and no discovery: an explicit import of a
//! handoff's recovery closure, and a running handoff's documents and objects.
//!
//! A peer answers busy while its view of the members trails the cell (a node that has just
//! started again asks it) or its share for this node is spent. Where the read has that one peer to
//! ask, it asks again until its deadline; an import with another holder to try answers busy at
//! once. Any other answer ends the read.
//!
//! An import is refused before a worker is admitted where its deadline is not ahead or more
//! than 30 min ahead, its limits are out of range, or its source names no address or more
//! than 32. Two imports run at once; one past them waits for a worker in arrival order until its
//! deadline. The worker binds the attempt (`attempts/<attempt>/order.json`; a different request
//! for the same attempt is refused as invalid), fetches the root, then the chain documents,
//! links each complete local object and fetches the others 4 at a time from the named peer
//! alone; after one object fails it starts no other and drives every started one to its end.
//! A cancel writes a permanent marker; a busy writer makes the cancel retryable and leaves its
//! files intact.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use agentrun_artifact_format::{ObjectName, PublicationRoot};
use agentrun_identity::{ObjectDigest, OperationId};
use agentrun_remote_reads::{PeerEndpoint, RequestClass, RequestScheduler};
use bytes::Bytes;
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;
use tokio::time::Instant;

use super::client::{PeerClient, PeerFailure};
use super::wire::{DocumentRead, RangePriority, RangeRead, RootRead, version};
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

fn blocking_error(error: tokio::task::JoinError) -> RemoteError {
    RemoteError::refused(error.to_string(), true)
}

impl PeerImports {
    /// Imports into `root/attempts/`, linking complete objects of `object_dirs`.
    pub fn new(
        client: Arc<PeerClient>,
        root: PathBuf,
        object_dirs: Vec<PathBuf>,
        scheduler: RequestScheduler,
    ) -> Arc<Self> {
        Arc::new(PeerImports {
            client,
            root,
            object_dirs,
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
    pub async fn import(&self, request: PeerImport) -> Result<PeerImported> {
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
        &self,
        request: &PeerImport,
        peer: &PeerEndpoint,
        dir: &Path,
        until: Instant,
    ) -> Result<PeerImported> {
        self.bind(request, dir).await?;
        let mut fetched_bytes = 0u64;
        let busy_until = if request.sole_source {
            until
        } else {
            Instant::now()
        };
        let root = while_busy(busy_until, "a closure's root", || {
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
            let document = self
                .document(peer, &digest, left, until, busy_until)
                .await?;
            fetched_bytes += document.len() as u64;
            document_bytes += document.len() as u64;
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
        if let Some(base) = &decoded.rootfs_base
            && let ObjectName::Content(digest) = base.image.name
        {
            objects.insert(digest, base.image.size);
        }
        if let Some(tools) = &decoded.tools
            && let ObjectName::Content(digest) = tools.name
        {
            objects.insert(digest, tools.size);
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
        let (held, fetched) = self
            .gather(
                peer,
                &wanted,
                &objects_dir,
                until,
                Some(dir),
                Gather::Import,
            )
            .await?;
        fetched_bytes += fetched;
        if held.len() != wanted.len() {
            return Err(RemoteError::refused(
                "an object of the closure was not imported",
                true,
            ));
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

    /// Reads one document from `peer`, asking again while it answers busy until `busy_until`
    /// (an instant already past asks once).
    async fn document(
        &self,
        peer: &PeerEndpoint,
        digest: &ObjectDigest,
        maximum: u64,
        until: Instant,
        busy_until: Instant,
    ) -> Result<Bytes> {
        let document = while_busy(busy_until, "a document", || {
            self.client.document(
                peer,
                DocumentRead {
                    version: version(),
                    request_id: PeerClient::request_id(),
                    digest: digest.as_bytes().to_vec(),
                    ends: Some(self.client.ends(peer)),
                    maximum_bytes: maximum.clamp(1, 16 << 20),
                },
                until,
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
        // A round's fetch has no other holder to try.
        self.document(&peer, &request.digest, request.maximum_bytes, until, until)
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
            } else {
                missing.push(*object);
            }
        }
        let Some(dir) = store.place(missing.iter().map(|o| o.size).sum()) else {
            return Err(RemoteError::refused("the store has no directory", false));
        };
        let (fetched, fetched_bytes) = self
            .gather(&peer, &missing, &dir, until, None, Gather::Ahead)
            .await
            .unwrap_or_else(|_| (Vec::new(), 0));
        held.extend(fetched);
        Ok(PeerFetched {
            objects: held.iter().map(|o| o.digest).collect(),
            bytes: held.iter().map(|o| o.size).sum(),
            fetched_bytes,
        })
    }

    /// Brings `objects` into `into`: complete local objects linked where `gather` allows, the
    /// others fetched 4 at a time from `peer`. After one fails no other starts; the started
    /// ones run to their end. Answers the objects now in `into` and the bytes fetched.
    async fn gather(
        &self,
        peer: &PeerEndpoint,
        objects: &[SizedDigest],
        into: &Path,
        until: Instant,
        attempt: Option<&Path>,
        gather: Gather,
    ) -> Result<(Vec<SizedDigest>, u64)> {
        let into = into.to_path_buf();
        let make = into.clone();
        tokio::task::spawn_blocking(move || std::fs::create_dir_all(&make))
            .await
            .map_err(blocking_error)?
            .map_err(|e| RemoteError::refused(e.to_string(), true))?;
        let mut done = Vec::new();
        let mut to_fetch = Vec::new();
        for object in objects {
            let target = into.join(ObjectName::Content(object.digest).to_string());
            let linked = match gather {
                Gather::Import => {
                    let dirs = self.object_dirs.clone();
                    let object = *object;
                    let target = target.clone();
                    tokio::task::spawn_blocking(move || link_held(&dirs, &object, &target))
                        .await
                        .map_err(blocking_error)?
                }
                Gather::Ahead => false,
            };
            if linked {
                done.push(*object);
            } else {
                to_fetch.push((*object, target));
            }
        }
        let mut fetched_bytes = 0u64;
        let mut failure: Option<RemoteError> = None;
        let mut tasks = tokio::task::JoinSet::new();
        let mut queue = to_fetch.into_iter();
        loop {
            while failure.is_none() && tasks.len() < OBJECTS_AT_ONCE {
                if let Some(dir) = attempt
                    && dir.join(CANCELLED).exists()
                {
                    failure = Some(RemoteError::refused("the import was cancelled", false));
                    break;
                }
                let Some((object, target)) = queue.next() else {
                    break;
                };
                let client = Arc::clone(&self.client);
                let peer = peer.clone();
                let scheduler = self.scheduler.clone();
                tasks.spawn(async move {
                    fetch_object(
                        &client,
                        &peer,
                        (&scheduler, gather.class()),
                        object,
                        &target,
                        until,
                    )
                    .await
                    .map(|()| object)
                });
            }
            let Some(joined) = tasks.join_next().await else {
                break;
            };
            match joined {
                Ok(Ok(object)) => {
                    fetched_bytes += object.size;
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
        match failure {
            Some(error) if attempt.is_some() => Err(error),
            _ => Ok((done, fetched_bytes)),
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

/// The first pause of a read answered busy before it asks again.
const BUSY_PAUSE: std::time::Duration = std::time::Duration::from_millis(50);

/// The longest pause between two asks of a read answered busy.
const BUSY_PAUSE_MOST: std::time::Duration = std::time::Duration::from_millis(500);

/// Runs `read` again while the peer answers busy, the pause doubling from [`BUSY_PAUSE`] to
/// [`BUSY_PAUSE_MOST`], as long as the next ask would start before `until`: a busy answer (the
/// peer's view of the members trails the cell, or its share for this consumer is spent) can be
/// answered later. Any other answer is the read's. A read that met one logs once, with how many.
async fn while_busy<T, F, Fut>(
    until: Instant,
    what: &str,
    mut read: F,
) -> std::result::Result<T, PeerFailure>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = std::result::Result<T, PeerFailure>>,
{
    let started = Instant::now();
    let mut pause = BUSY_PAUSE;
    let mut busy = 0u32;
    loop {
        let answer = read().await;
        let is_busy = matches!(answer, Err(PeerFailure::Busy { .. }));
        busy += u32::from(is_busy);
        if is_busy && Instant::now() + pause < until {
            tokio::time::sleep(pause).await;
            pause = (pause * 2).min(BUSY_PAUSE_MOST);
            continue;
        }
        if busy > 0 {
            tracing::info!(
                what,
                busy,
                waited_ms = started.elapsed().as_millis(),
                answered = !is_busy,
                "a peer answered busy"
            );
        }
        return answer;
    }
}

/// Links the complete local copy of `object` at `target` under a private name, copying across
/// filesystems; `false` where the node holds none.
fn link_held(dirs: &[PathBuf], object: &SizedDigest, target: &Path) -> bool {
    let name = ObjectName::Content(object.digest).to_string();
    for dir in dirs {
        let source = dir.join(&name);
        let Ok(meta) = std::fs::metadata(&source) else {
            continue;
        };
        if !meta.is_file() || meta.len() != object.size {
            continue;
        }
        let _ = std::fs::remove_file(target);
        if std::fs::hard_link(&source, target).is_ok()
            || std::fs::copy(&source, target).is_ok_and(|n| n == object.size)
        {
            return true;
        }
    }
    false
}

async fn fetch_object(
    client: &Arc<PeerClient>,
    peer: &PeerEndpoint,
    (scheduler, class): (&RequestScheduler, RequestClass),
    object: SizedDigest,
    target: &Path,
    until: Instant,
) -> Result<()> {
    let staging = target.with_extension("part");
    let create = staging.clone();
    let file = tokio::task::spawn_blocking(move || std::fs::File::create(&create))
        .await
        .map_err(blocking_error)?
        .map_err(|e| RemoteError::refused(e.to_string(), true))?;
    let file = Arc::new(file);
    let mut hasher = Sha256::new();
    let mut offset = 0;
    while offset < object.size {
        let length = (object.size - offset).min(PEER_EXTENT);
        let span_start = offset / agentrun_remote_reads::CHUNK;
        let span_end = (offset + length).div_ceil(agentrun_remote_reads::CHUNK);
        let read = || RangeRead {
            version: version(),
            request_id: PeerClient::request_id(),
            artifact_id: String::new(),
            manifest_digest: vec![0; 32],
            blob: String::new(),
            object_digest: object.digest.as_bytes().to_vec(),
            object_size: object.size,
            first_chunk: span_start,
            chunk_count: span_end - span_start,
            offset,
            length,
            tenant_id: String::new(),
            ends: Some(client.ends(peer)),
            max_returned_bytes: length,
            deadline_ms: u64::try_from(until.saturating_duration_since(Instant::now()).as_millis())
                .unwrap_or(u64::MAX),
            priority: RangePriority::Foreground as i32,
        };
        // A pause holds no place among the node's requests.
        let asked = while_busy(until, "an object", || async {
            let _turn = scheduler.acquire(class, 0, false, false).await;
            client.range(peer, read(), until).await
        });
        let bytes = match asked.await {
            Ok(bytes) => bytes,
            Err(failure) => {
                let _ = std::fs::remove_file(&staging);
                return Err(RemoteError::from(failure));
            }
        };
        hasher.update(&bytes);
        let writer = Arc::clone(&file);
        let at = offset;
        let piece = bytes.clone();
        tokio::task::spawn_blocking(move || {
            std::os::unix::fs::FileExt::write_all_at(writer.as_ref(), &piece, at)
        })
        .await
        .map_err(blocking_error)?
        .map_err(|e| RemoteError::refused(e.to_string(), true))?;
        offset += bytes.len() as u64;
    }
    drop(file);
    let hashed: [u8; 32] = hasher.finalize().into();
    if hashed != *object.digest.as_bytes() {
        let _ = std::fs::remove_file(&staging);
        return Err(RemoteError::refused(
            format!(
                "{} from the peer does not hash to its digest",
                object.digest
            ),
            false,
        ));
    }
    let target = target.to_path_buf();
    tokio::task::spawn_blocking(move || std::fs::rename(&staging, &target))
        .await
        .map_err(blocking_error)?
        .map_err(|e| RemoteError::refused(e.to_string(), true))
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
