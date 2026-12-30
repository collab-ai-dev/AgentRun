//! The durable origin client: the control process makes no origin request that moves bytes; it
//! forwards every store and fetch here. Uploads run in the Publish class; fetches for a restore
//! in the Startup class. A fetch with a deadline gives up at it, stops the objects in flight,
//! removes every file it began, and refuses as retryable; a deadline already past is refused
//! without asking the origin.
//!
//! A publication root and a chain document are read from a hinted holder first, where the
//! process reads peers: at most [`DOCUMENT_HOLDERS`] holders, each for at most
//! [`DOCUMENT_ATTEMPT`], checked against the digest the read names, then the origin. A read no
//! holder is hinted for notes an interest of its kind (a root's names its artifact and tenant; a
//! document's neither), so discovery finds its holders for the next.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_artifact_format::{ObjectName, PublicationRoot, root_name};
use agentrun_identity::{ArtifactId, ContentDigest, ObjectDigest, TenantId};
use agentrun_origin::{
    CopyKey, DurableLocation, Origin, PartPermits, PutOutcome, ReadBounds, RootCopy, UploadOutcome,
};
use agentrun_remote_reads::{
    MissingReport, ObjectRef, Permit, ReadKind, RequestClass, RequestScheduler,
};
use bytes::Bytes;
use sha2::{Digest, Sha256};
use snafu::ResultExt;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::checked::check_copy;
use crate::documents::{DocumentFetches, DocumentKind, HeldDocument};
use crate::error::{OriginSnafu, RemoteError, Result};
use crate::fill::{Fills, assemble};
use crate::open_uploads::OpenUploads;

/// Objects fetched at once by one `FetchFiles`.
pub const FILES_AT_ONCE: usize = 4;
/// The most hinted holders a root or document read asks before the origin.
pub const DOCUMENT_HOLDERS: usize = 2;
/// The longest one holder is given for a root or a document.
pub const DOCUMENT_ATTEMPT: std::time::Duration = std::time::Duration::from_secs(5);
/// The largest object stored from a file that names no physical copy, read whole.
pub const MAX_PLAIN_STORE_BYTES: u64 = 64 << 20;

/// The scheduler's Publish class as an upload's part permits.
#[derive(Clone, Debug)]
pub struct PublishPermits {
    scheduler: RequestScheduler,
}

impl PublishPermits {
    /// Permits of `scheduler`'s Publish class.
    pub fn new(scheduler: RequestScheduler) -> Self {
        PublishPermits { scheduler }
    }
}

impl PartPermits for PublishPermits {
    type Permit = Permit;

    fn acquire(&self) -> impl std::future::Future<Output = Permit> + Send {
        self.scheduler
            .acquire(RequestClass::Publish, 0, false, false)
    }
}

/// One object to store.
#[derive(Debug)]
pub enum StoreSource {
    /// A file both processes read.
    File {
        path: PathBuf,
        size: u64,
        digest: String,
    },
    /// Bytes the control process holds.
    Bytes { data: Bytes, digest: String },
}

/// What a store came to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StoreReport {
    pub objects: u64,
    pub sent_bytes: u64,
    pub present_bytes: u64,
}

/// One object to fetch into a file.
#[derive(Clone, Debug)]
pub struct FetchInto {
    /// The object's name, or the key of its physical copy (`objects/<name>.<copy>`).
    pub object: String,
    pub size: u64,
    pub path: PathBuf,
}

/// The node's durable origin, as the remote process moves bytes to and from it.
#[derive(Debug)]
pub struct DurableOrigin {
    origin: Origin,
    scheduler: RequestScheduler,
    documents: DocumentFetches,
    fills: Arc<Fills>,
    fetches: AtomicU64,
    uploads: OpenUploads,
    peers: std::sync::OnceLock<DocumentPeers>,
    report: Option<Arc<dyn MissingReport>>,
}

/// The holders a root or document read asks before the origin: discovery's hints, read through
/// the peer client.
#[derive(Clone, Debug)]
pub struct DocumentPeers {
    engine: Arc<agentrun_remote_reads::Engine>,
    client: Arc<crate::peer::PeerClient>,
}

/// What a read from a holder asks for.
#[derive(Clone, Debug)]
enum PeerAsk {
    Root {
        digest: ObjectDigest,
        artifact: ArtifactId,
        manifest: ContentDigest,
        tenant: Option<TenantId>,
    },
    Document {
        digest: ObjectDigest,
    },
}

impl PeerAsk {
    fn digest(&self) -> ObjectDigest {
        match self {
            PeerAsk::Root { digest, .. } | PeerAsk::Document { digest } => *digest,
        }
    }
}

impl DocumentPeers {
    /// Reads the hinted holders of `ask` before the origin, through `client`.
    pub fn new(
        engine: Arc<agentrun_remote_reads::Engine>,
        client: Arc<crate::peer::PeerClient>,
    ) -> Self {
        DocumentPeers { engine, client }
    }

    /// The bytes of `ask` from a hinted holder, checked, where one serves them before
    /// `deadline`; none where no holder is hinted (an interest is then noted for `blob`) or none
    /// served.
    async fn read(&self, ask: &PeerAsk, blob: &str, deadline: Instant) -> Option<Bytes> {
        use agentrun_remote_reads::{Interest, InterestKind};
        let digest = ask.digest();
        let holders = {
            let mut discovery = self.engine.discovery().lock();
            let holders = discovery.holders(&digest, Instant::now());
            if holders.is_empty() {
                let (kind, tenant, artifact) = match ask {
                    PeerAsk::Root {
                        artifact, tenant, ..
                    } => (InterestKind::Root, *tenant, Some(*artifact)),
                    PeerAsk::Document { .. } => (InterestKind::Document, None, None),
                };
                discovery.note_interest(Interest {
                    digest,
                    kind,
                    blob: blob.to_string(),
                    tenant,
                    artifact,
                });
            }
            holders
        };
        for holder in holders.iter().take(DOCUMENT_HOLDERS) {
            let until = deadline.min(Instant::now() + DOCUMENT_ATTEMPT);
            if until <= Instant::now() {
                return None;
            }
            let peer = &holder.endpoint;
            let read = match ask {
                PeerAsk::Root {
                    digest,
                    artifact,
                    manifest,
                    tenant,
                } => {
                    let read = crate::peer::wire::RootRead {
                        version: crate::peer::wire::version(),
                        request_id: crate::peer::PeerClient::request_id(),
                        artifact_id: artifact.to_string(),
                        manifest_digest: manifest.as_bytes().to_vec(),
                        root_digest: digest.as_bytes().to_vec(),
                        tenant_id: tenant.map(|t| t.to_string()).unwrap_or_default(),
                        ends: Some(self.client.ends(peer)),
                        operation_id: Vec::new(),
                        maximum_bytes: DocumentKind::Root.max_bytes(),
                    };
                    self.client
                        .root(peer, read, until)
                        .await
                        .map_err(|failure| format!("{failure:?}"))
                        .and_then(|bytes| {
                            check_root(&bytes, digest, artifact, manifest)
                                .map(|()| bytes)
                                .map_err(|error| error.to_string())
                        })
                }
                PeerAsk::Document { digest } => {
                    let read = crate::peer::wire::DocumentRead {
                        version: crate::peer::wire::version(),
                        request_id: crate::peer::PeerClient::request_id(),
                        digest: digest.as_bytes().to_vec(),
                        ends: Some(self.client.ends(peer)),
                        maximum_bytes: DocumentKind::Other.max_bytes(),
                    };
                    self.client
                        .document(peer, read, until)
                        .await
                        .map_err(|failure| format!("{failure:?}"))
                        .and_then(|bytes| {
                            let hashed: [u8; 32] = Sha256::digest(&bytes).into();
                            if hashed == *digest.as_bytes() {
                                Ok(bytes)
                            } else {
                                Err(format!("the document does not hash to {digest}"))
                            }
                        })
                }
            };
            match read {
                Ok(bytes) => return Some(bytes),
                Err(reason) => {
                    tracing::debug!(peer = peer.endpoint_id(), %digest, %reason, "a hinted holder did not serve a document: the next, then the origin");
                }
            }
        }
        None
    }
}

fn digest_mismatch(key: &str) -> RemoteError {
    RemoteError::refused(format!("{key} does not hash to the digest it names"), false)
}

fn check_digest(key: &str, digest: &str, bytes: &[u8]) -> Result<()> {
    let Ok(expected) = ObjectDigest::parse(digest) else {
        return Ok(());
    };
    let hashed: [u8; 32] = Sha256::digest(bytes).into();
    if hashed != *expected.as_bytes() {
        return Err(digest_mismatch(key));
    }
    Ok(())
}

/// The bytes one request of a whole object's check reads.
const VERIFY_RANGE: u64 = 64 << 20;

/// The most a check waits for one frame of a response.
const VERIFY_FRAME_BOUND: Duration = Duration::from_secs(30);

impl DurableOrigin {
    /// The client of `origin`, drawing its turns from `scheduler`, reading files through
    /// `fills`' sources.
    pub fn new(
        origin: Origin,
        scheduler: RequestScheduler,
        documents: DocumentFetches,
        fills: Arc<Fills>,
    ) -> Self {
        DurableOrigin {
            origin,
            scheduler,
            documents,
            fills,
            fetches: AtomicU64::new(0),
            uploads: OpenUploads::default(),
            peers: std::sync::OnceLock::new(),
            report: None,
        }
    }

    /// The same client, which tells `report` of each document the origin does not hold.
    pub fn reporting(self, report: Option<Arc<dyn MissingReport>>) -> Self {
        DurableOrigin { report, ..self }
    }

    /// Reads roots and documents from the holders `peers` hints before the origin. Set once; a
    /// second is ignored.
    pub fn set_peers(&self, peers: DocumentPeers) {
        let _ = self.peers.set(peers);
    }

    /// The origin.
    pub fn origin(&self) -> &Origin {
        &self.origin
    }

    /// The documents in flight.
    pub fn documents(&self) -> &DocumentFetches {
        &self.documents
    }

    /// Gives up what stands open of the uploads of `keys`: nobody stores them again. Answers
    /// those that could not be ended.
    pub async fn give_up_uploads(&self, keys: &[String]) -> Vec<String> {
        self.uploads.give_up(&self.origin, keys).await
    }

    /// Stores `objects` in order; refused at the first that fails. An object that names its copy
    /// goes on where an earlier store of the copy stopped.
    pub async fn store(&self, objects: Vec<(String, StoreSource)>) -> Result<StoreReport> {
        self.uploads.sweep(&self.origin).await;
        let mut report = StoreReport::default();
        let permits = Arc::new(PublishPermits::new(self.scheduler.clone()));
        for (key, source) in objects {
            match source {
                StoreSource::Bytes { data, digest } => {
                    check_digest(&key, &digest, &data)?;
                    let len = data.len() as u64;
                    let _turn = self
                        .scheduler
                        .acquire(RequestClass::Publish, 0, false, false)
                        .await;
                    match self.origin.put(&key, data).await.context(OriginSnafu)? {
                        PutOutcome::Stored => report.sent_bytes += len,
                        PutOutcome::AlreadyPresent => report.present_bytes += len,
                    }
                }
                StoreSource::File { path, size, digest } => {
                    let file = open_sized(&path, size).await?;
                    match CopyKey::parse(&key) {
                        Some(CopyKey::Object(copy)) => {
                            let (file, permits) = (Arc::new(file), Arc::clone(&permits));
                            let sent = self
                                .uploads
                                .send(&self.origin, copy, size, file, permits)
                                .await?;
                            match sent.outcome {
                                UploadOutcome::Stored => report.sent_bytes += size,
                                UploadOutcome::AlreadyPresent => report.present_bytes += size,
                            }
                        }
                        _ => {
                            if size > MAX_PLAIN_STORE_BYTES {
                                return Err(RemoteError::refused(
                                    format!(
                                        "{key} names no physical copy and is over {MAX_PLAIN_STORE_BYTES} bytes"
                                    ),
                                    false,
                                ));
                            }
                            let data = read_file(path).await?;
                            check_digest(&key, &digest, &data)?;
                            let _turn = self
                                .scheduler
                                .acquire(RequestClass::Publish, 0, false, false)
                                .await;
                            match self.origin.put(&key, data).await.context(OriginSnafu)? {
                                PutOutcome::Stored => report.sent_bytes += size,
                                PutOutcome::AlreadyPresent => report.present_bytes += size,
                            }
                        }
                    }
                }
            }
            report.objects += 1;
        }
        Ok(report)
    }

    /// Fetches `files` from the origin, 4 objects at once, before `deadline`; answers the
    /// bytes fetched. A fetch that fails, or that its deadline ends, removes every file it had
    /// not finished: the ones in place are whole, and are its caller's to keep or to remove.
    pub async fn fetch_files(&self, files: Vec<FetchInto>, deadline: Instant) -> Result<u64> {
        let broker = self.fills.broker(RequestClass::Startup)?;
        let fetch = self.fetches.fetch_add(1, Ordering::Relaxed);
        let stop = CancellationToken::new();
        let mut begun: Vec<PathBuf> = Vec::new();
        let mut tasks = tokio::task::JoinSet::new();
        let mut queue = files.into_iter().enumerate();
        let mut bytes = 0u64;
        let mut failure: Option<RemoteError> = None;
        let outcome = tokio::time::timeout_at(deadline, async {
            loop {
                while tasks.len() < FILES_AT_ONCE {
                    let Some((n, file)) = queue.next() else { break };
                    let object = parse_object(&file.object, file.size)?;
                    let staging = staging_path(&file.path, fetch, n);
                    begun.push(staging.clone());
                    let broker = broker.clone();
                    let stop = stop.clone();
                    tasks.spawn(async move {
                        let target = create_file(&staging).await?;
                        assemble(
                            &broker,
                            &object,
                            ReadKind::Startup { urgent: true },
                            &target,
                            0,
                            None,
                            &stop,
                        )
                        .await
                        .map_err(|reason| RemoteError::refused(reason, true))?;
                        let kind = ReadKind::Startup { urgent: true };
                        check_copy(&broker, &object, kind, &target)
                            .await
                            .map_err(|reason| RemoteError::refused(reason, true))?;
                        let path = file.path.clone();
                        tokio::task::spawn_blocking(move || std::fs::rename(&staging, &path))
                            .await
                            .map_err(|e| RemoteError::refused(e.to_string(), true))?
                            .map_err(|e| RemoteError::refused(e.to_string(), true))?;
                        Ok::<u64, RemoteError>(file.size)
                    });
                }
                let Some(joined) = tasks.join_next().await else {
                    return Ok::<(), RemoteError>(());
                };
                match joined {
                    Ok(Ok(size)) => bytes += size,
                    Ok(Err(error)) => return Err(error),
                    Err(error) => return Err(RemoteError::refused(error.to_string(), true)),
                }
            }
        })
        .await;
        match outcome {
            Ok(Ok(())) => {}
            Ok(Err(error)) => failure = Some(error),
            Err(_) => {
                failure = Some(RemoteError::refused("the fetch's deadline passed", true));
            }
        }
        if let Some(error) = failure {
            stop.cancel();
            tasks.shutdown().await;
            tokio::task::spawn_blocking(move || {
                for path in begun {
                    let _ = std::fs::remove_file(&path);
                }
            })
            .await
            .ok();
            return Err(error);
        }
        Ok(bytes)
    }

    /// Fetches the document at `key` whole, shared with every other reader of it: a chain
    /// document a content name names from a hinted holder first.
    pub async fn fetch_document(&self, key: &str, deadline: Instant) -> Result<HeldDocument> {
        let kind = if key.starts_with(agentrun_origin::ROOTS_DIR) {
            DocumentKind::Root
        } else {
            DocumentKind::Other
        };
        let ask = match CopyKey::parse(key) {
            Some(CopyKey::Object(copy)) => match copy.name {
                ObjectName::Content(digest) => {
                    Some((PeerAsk::Document { digest }, copy.name.to_string()))
                }
                ObjectName::Assigned(_) => None,
            },
            _ => None,
        };
        self.read_through(key, kind, ask, deadline).await
    }

    /// Whether the object at `key` holds `size` bytes of `digest`, read whole from the origin:
    /// no holder's word and no cached copy stands for it.
    pub async fn holds(
        &self,
        key: &str,
        digest: &ObjectDigest,
        size: u64,
        deadline: Instant,
    ) -> Result<bool> {
        let held = self.origin.head(key).await.context(OriginSnafu)?;
        if held.is_none_or(|meta| meta.size != size) {
            return Ok(false);
        }
        let mut hash = Sha256::new();
        let mut offset = 0;
        while offset < size {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(RemoteError::refused("the read's deadline passed", true));
            }
            let length = VERIFY_RANGE.min(size - offset);
            let bounds = ReadBounds {
                timeout: left.min(VERIFY_FRAME_BOUND),
                deadline: Some(deadline),
            };
            let mut range = self
                .origin
                .read_range(key, offset, length, bounds)
                .await
                .context(OriginSnafu)?;
            while let Some(frame) = range.next_frame().await.context(OriginSnafu)? {
                hash.update(&frame);
            }
            offset += length;
        }
        Ok(hash.finalize().as_slice() == digest.as_bytes())
    }

    /// Fetches the root `root` names and checks it binds `artifact` and `manifest`: from a
    /// hinted holder first, read for `tenant`.
    pub async fn read_root(
        &self,
        root: &str,
        artifact: &ArtifactId,
        manifest: &ContentDigest,
        tenant: Option<TenantId>,
        deadline: Instant,
    ) -> Result<HeldDocument> {
        let copy = parse_root(root, self.origin.id())?;
        let key = copy.key();
        let ask = PeerAsk::Root {
            digest: copy.root,
            artifact: *artifact,
            manifest: *manifest,
            tenant,
        };
        let blob = format!("{}{}", agentrun_origin::ROOTS_DIR, copy.root);
        let document = self
            .read_through(&key, DocumentKind::Root, Some((ask, blob)), deadline)
            .await?;
        check_root(document.bytes(), &copy.root, artifact, manifest)?;
        Ok(document)
    }

    /// Reads `key`, shared with every other reader of it: from the holders of `ask` first where
    /// one names a peer read, then the origin.
    async fn read_through(
        &self,
        key: &str,
        kind: DocumentKind,
        ask: Option<(PeerAsk, String)>,
        deadline: Instant,
    ) -> Result<HeldDocument> {
        let origin = self.origin.clone();
        let owned = key.to_string();
        let report = self.report.clone();
        let peers = ask.and_then(|ask| Some((self.peers.get()?.clone(), ask)));
        self.documents
            .read(key, kind, Some(deadline), move || async move {
                if let Some((peers, (ask, blob))) = peers
                    && let Some(bytes) = peers.read(&ask, &blob, deadline).await
                {
                    return Ok(bytes);
                }
                read_document(&origin, &owned, kind, deadline, report.as_deref()).await
            })
            .await
    }
}

/// Checks root bytes against their name and the artifact and manifest they must bind.
pub fn check_root(
    bytes: &[u8],
    name: &ObjectDigest,
    artifact: &ArtifactId,
    manifest: &ContentDigest,
) -> Result<()> {
    if root_name(bytes) != *name {
        return Err(RemoteError::refused(
            format!("the root does not hash to {name}"),
            false,
        ));
    }
    let decoded = PublicationRoot::decode(bytes).context(crate::error::FormatSnafu)?;
    let root = decoded.root();
    if root.artifact_id != *artifact {
        return Err(RemoteError::refused(
            format!("the root names {}, not {artifact}", root.artifact_id),
            false,
        ));
    }
    let bound = ContentDigest::of_bytes(root.manifest.bytes());
    if bound != *manifest {
        return Err(RemoteError::refused(
            format!("the root binds manifest {bound}, not {manifest}"),
            false,
        ));
    }
    Ok(())
}

fn parse_root(text: &str, origin: &str) -> Result<RootCopy> {
    if let Ok(location) = DurableLocation::parse(text) {
        if location.origin() != origin {
            return Err(RemoteError::refused(
                format!("{text} is on origin {}, not {origin}", location.origin()),
                false,
            ));
        }
        return Ok(location.root());
    }
    match CopyKey::parse(text) {
        Some(CopyKey::Root(root)) => Ok(root),
        _ => Err(RemoteError::refused(
            format!("{text:?} names no root copy"),
            false,
        )),
    }
}

/// The object a fetch names: the key of its physical copy, or its name alone.
pub fn parse_object(text: &str, size: u64) -> Result<ObjectRef> {
    if let Some(CopyKey::Object(copy)) = CopyKey::parse(text) {
        return Ok(ObjectRef::new(copy.name, size).with_copy(copy.copy));
    }
    let name = ObjectName::parse(text)
        .map_err(|e| RemoteError::refused(format!("{text:?} names no object: {e}"), false))?;
    Ok(ObjectRef::new(name, size))
}

async fn read_document(
    origin: &Origin,
    key: &str,
    kind: DocumentKind,
    deadline: Instant,
    report: Option<&dyn MissingReport>,
) -> Result<Bytes> {
    let bounds = || ReadBounds {
        timeout: deadline.saturating_duration_since(Instant::now()),
        deadline: Some(deadline),
    };
    let Some(meta) = origin.head(key).await.context(OriginSnafu)? else {
        // The answer to a HEAD has no body, so it does not say what is missing: a read does.
        if let Some(report) = report
            && let Err(error) = origin.read_range(key, 0, 1, bounds()).await
            && error.is_no_such_key()
        {
            report.missing(key);
        }
        return Err(RemoteError::refused(
            format!("the origin holds no {key}"),
            false,
        ));
    };
    if meta.size > kind.max_bytes() {
        return Err(RemoteError::refused(
            format!("{key} is {} bytes, over its kind's bound", meta.size),
            false,
        ));
    }
    let mut stream = origin
        .read_range(key, 0, meta.size, bounds())
        .await
        .context(OriginSnafu)?;
    stream.collect().await.context(OriginSnafu)
}

fn staging_path(path: &Path, fetch: u64, n: usize) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!(
        ".{name}.fetching-{}-{fetch}-{n}",
        std::process::id()
    ))
}

async fn create_file(path: &Path) -> Result<File> {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&path)
    })
    .await
    .map_err(|e| RemoteError::refused(e.to_string(), true))?
    .map_err(|e| RemoteError::refused(e.to_string(), true))
}

async fn open_sized(path: &Path, size: u64) -> Result<File> {
    let owned = path.to_path_buf();
    let file = tokio::task::spawn_blocking(move || File::open(&owned))
        .await
        .map_err(|e| RemoteError::refused(e.to_string(), true))?
        .map_err(|e| RemoteError::refused(format!("cannot open {}: {e}", path.display()), false))?;
    let held = file.metadata().map(|m| m.len()).unwrap_or(0);
    if held != size {
        return Err(RemoteError::refused(
            format!("{} holds {held} bytes, not {size}", path.display()),
            false,
        ));
    }
    Ok(file)
}

async fn read_file(path: PathBuf) -> Result<Bytes> {
    tokio::task::spawn_blocking(move || std::fs::read(&path).map(Bytes::from))
        .await
        .map_err(|e| RemoteError::refused(e.to_string(), true))?
        .map_err(|e| RemoteError::refused(e.to_string(), false))
}

#[cfg(test)]
#[path = "durable.test.rs"]
mod tests;
