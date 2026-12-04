//! The durable origin client: the control process makes no origin request that moves bytes; it
//! forwards every store and fetch here. Uploads run in the Publish class; fetches for a restore
//! in the Startup class. A fetch with a deadline gives up at it, stops the objects in flight,
//! removes every file it began, and refuses as retryable; a deadline already past is refused
//! without asking the origin.

use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_artifact_format::{ObjectName, PublicationRoot, root_name};
use agentrun_identity::{ArtifactId, ContentDigest, ObjectDigest};
use agentrun_origin::{
    CopyKey, DurableLocation, Origin, PartPermits, PutOutcome, ReadBounds, RootCopy, Upload,
    UploadOutcome,
};
use agentrun_remote_reads::{ObjectRef, Permit, ReadKind, RequestClass, RequestScheduler};
use bytes::Bytes;
use sha2::{Digest, Sha256};
use snafu::ResultExt;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::documents::{DocumentFetches, DocumentKind, HeldDocument};
use crate::error::{OriginSnafu, RemoteError, Result};
use crate::fill::{Fills, assemble};

/// Objects fetched at once by one `FetchFiles`.
pub const FILES_AT_ONCE: usize = 4;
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
        }
    }

    /// The origin.
    pub fn origin(&self) -> &Origin {
        &self.origin
    }

    /// The documents in flight.
    pub fn documents(&self) -> &DocumentFetches {
        &self.documents
    }

    /// Stores `objects` in order; refused at the first that fails.
    pub async fn store(&self, objects: Vec<(String, StoreSource)>) -> Result<StoreReport> {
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
                            let upload = Upload {
                                origin: &self.origin,
                                copy,
                                size,
                                resume: None,
                            };
                            let sent = upload
                                .send(Arc::new(file), Arc::clone(&permits))
                                .await
                                .context(OriginSnafu)?;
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
    /// bytes fetched. At the deadline every file it began is removed.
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
                        let path = file.path.clone();
                        tokio::task::spawn_blocking(move || std::fs::rename(&staging, &path))
                            .await
                            .map_err(|e| RemoteError::refused(e.to_string(), true))?
                            .map_err(|e| RemoteError::refused(e.to_string(), true))?;
                        Ok::<(u64, PathBuf), RemoteError>((file.size, file.path))
                    });
                }
                let Some(joined) = tasks.join_next().await else {
                    return Ok::<(), RemoteError>(());
                };
                match joined {
                    Ok(Ok((size, path))) => {
                        // A file this fetch put in place goes too if the fetch fails.
                        bytes += size;
                        begun.push(path);
                    }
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

    /// Fetches the document at `key` whole, shared with every other reader of it.
    pub async fn fetch_document(&self, key: &str, deadline: Instant) -> Result<HeldDocument> {
        let kind = if key.starts_with(agentrun_origin::ROOTS_DIR) {
            DocumentKind::Root
        } else {
            DocumentKind::Other
        };
        let origin = self.origin.clone();
        let owned = key.to_string();
        self.documents
            .read(key, kind, Some(deadline), move || async move {
                read_document(&origin, &owned, kind, deadline).await
            })
            .await
    }

    /// Fetches the root `root` names and checks it binds `artifact` and `manifest`.
    pub async fn read_root(
        &self,
        root: &str,
        artifact: &ArtifactId,
        manifest: &ContentDigest,
        deadline: Instant,
    ) -> Result<HeldDocument> {
        let copy = parse_root(root, self.origin.id())?;
        let document = self.fetch_document(&copy.key(), deadline).await?;
        check_root(document.bytes(), &copy.root, artifact, manifest)?;
        Ok(document)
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
) -> Result<Bytes> {
    let meta = origin
        .head(key)
        .await
        .context(OriginSnafu)?
        .ok_or_else(|| RemoteError::refused(format!("the origin holds no {key}"), false))?;
    if meta.size > kind.max_bytes() {
        return Err(RemoteError::refused(
            format!("{key} is {} bytes, over its kind's bound", meta.size),
            false,
        ));
    }
    let bounds = ReadBounds {
        timeout: deadline.saturating_duration_since(Instant::now()),
        deadline: Some(deadline),
    };
    let mut stream = origin
        .read_range(key, 0, meta.size, bounds)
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
