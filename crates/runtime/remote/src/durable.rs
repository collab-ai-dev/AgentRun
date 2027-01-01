//! The durable origin client: the control process makes no origin request that moves bytes; it
//! forwards every store and fetch here. Uploads run in the Publish class. A fetch that a start
//! waits for runs in the startup class, its small files in the urgent lane; one that only later
//! starts need waits with the fills of disks, and moves to the startup class once a start comes
//! to wait for it ([`FetchPurpose`]). A fetch with a deadline gives up at it, stops the objects in flight,
//! removes every file it began, and refuses as retryable; a deadline already past is refused
//! without asking the origin.
//!
//! A publication root and a chain document are asked of the origin and, where the process reads
//! peers, of a hinted holder at once. The first whole answer that hashes to the digest the read
//! names is the read's, and the other request is dropped, so a holder that is gone or busy costs
//! no wait. A holder that fails gives its place to the next, [`DOCUMENT_HOLDERS`] at most, and
//! what each answered goes into the record that every read of blocks chooses its providers by, so
//! neither asks one that just failed the other. The origin is asked in one request, which its
//! kind's bound cuts, and is given up when silent for [`DOCUMENT_ATTEMPT`]. After a failure that
//! may pass it is asked again, [`AGAIN_FIRST`] later and then twice as long up to [`AGAIN_MOST`],
//! until the latest deadline of the document's readers; one that is down is tried by one reader
//! each second, as for blocks. Meanwhile the holders are looked up again each [`HOLDERS_AGAIN`]. A
//! read no holder is hinted for notes an interest of its kind (a root's names its artifact and
//! tenant; a document's neither), so discovery finds its holders for the next.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_artifact_format::{ObjectName, PublicationRoot, root_name};
use agentrun_error::ErrorExt;
use agentrun_identity::{ArtifactId, ContentDigest, CopyId, ObjectDigest, TenantId};
use agentrun_origin::{
    CopyKey, DurableLocation, Origin, PartPermits, PutOutcome, ReadBounds, RootCopy, UploadOutcome,
};
use agentrun_remote_reads::{
    MissingReport, ObjectRef, Permit, ProviderChoice, ProviderOutcome, ProviderRecord, RangeBroker,
    ReadKind, RequestClass, RequestScheduler, SplitMix64,
};
use bytes::Bytes;
use sha2::{Digest, Sha256};
use snafu::ResultExt;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, watch};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

use crate::checked::check_copy;
use crate::documents::{DocumentFetches, DocumentKind, HeldDocument, Until};
use crate::error::{OriginSnafu, RemoteError, Result};
use crate::fill::{Fills, assemble};
use crate::metrics::METRICS;
use crate::open_uploads::OpenUploads;
use crate::peer::PeerFailure;

/// Objects fetched at once by one `FetchFiles`.
pub const FILES_AT_ONCE: usize = 4;
/// The most hinted holders a root or document read asks, one after another.
pub const DOCUMENT_HOLDERS: usize = 2;
/// The longest the origin may be silent in one request for a root or a document, and the longest
/// one holder is given for it.
pub const DOCUMENT_ATTEMPT: Duration = Duration::from_secs(5);
/// What a holder is given for a root or a document as it is asked first; each time the holders are
/// asked again it is twice that, up to [`DOCUMENT_ATTEMPT`].
pub const HOLDER_ATTEMPT: Duration = Duration::from_secs(1);
/// How long after they had nothing the holders of a root or a document are looked up again, while
/// the origin has not answered either.
pub const HOLDERS_AGAIN: Duration = Duration::from_secs(1);
/// How long after its first failure the origin is asked again for a root or a document.
pub const AGAIN_FIRST: Duration = Duration::from_millis(10);
/// The longest wait between two requests of the origin for one root or document.
pub const AGAIN_MOST: Duration = Duration::from_millis(250);
/// What a read of a root or a document counts for among a holder's bytes in flight: its size is
/// not known before.
const DOCUMENT_EXPECTED: u64 = 64 << 10;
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

/// The largest file that takes the urgent lane of the startup class where a start waits for it:
/// a document, or the bootstrap of a chain. A larger one takes its turns with the other starts'
/// reads, whose playback it would hold up.
pub const URGENT_FILE_BYTES: u64 = 1 << 20;

/// Why files are fetched, which decides their place among the process's requests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchPurpose {
    /// A start, or another caller, waits for them.
    StartWaits,
    /// Only later starts need them.
    LaterStarts,
}

impl FetchPurpose {
    /// What a read of a file of `size` bytes is.
    fn kind(self, size: u64) -> ReadKind {
        match self {
            FetchPurpose::StartWaits => ReadKind::Startup {
                urgent: size <= URGENT_FILE_BYTES,
            },
            FetchPurpose::LaterStarts => ReadKind::Fill,
        }
    }
}

/// How often a fetch that a start came to wait for lifts its requests out of the fills' queue:
/// one that was being made as the start came is in it only afterwards.
const LIFTED_EVERY: Duration = Duration::from_millis(100);

/// One object to fetch into a file.
#[derive(Clone, Debug)]
pub struct FetchInto {
    /// The object's name, or the key of its physical copy (`objects/<name>.<copy>`).
    pub object: String,
    pub size: u64,
    pub path: PathBuf,
    /// The digest that a holder of it is found by, where its fetch names a reader.
    pub source: Option<ObjectDigest>,
}

/// One object of a fetch, and the files that are to hold it.
struct WholeFile {
    object: ObjectRef,
    source: Option<ObjectDigest>,
    staging: PathBuf,
    first: PathBuf,
    others: Vec<PathBuf>,
}

/// Whether a fetch is over: none of its files is put in place after that, and whoever ends it waits
/// for one that is being put there.
#[derive(Clone, Debug, Default)]
struct Over(Arc<parking_lot::Mutex<bool>>);

impl Over {
    /// Puts the whole file at `staging` in place of `first`, and a copy of it in place of each of
    /// `others`. Blocks.
    fn put(&self, staging: &Path, first: &Path, others: &[PathBuf]) -> io::Result<()> {
        let is_over = self.0.lock();
        if *is_over {
            return Err(io::Error::other("the fetch is over"));
        }
        for other in others {
            // A file of its own: whoever writes to one file of a fetch writes to no other.
            let copy = beside(other, staging);
            let copied = std::fs::copy(staging, &copy).and_then(|_| std::fs::rename(&copy, other));
            if let Err(error) = copied {
                let _ = std::fs::remove_file(&copy);
                return Err(error);
            }
        }
        std::fs::rename(staging, first)
    }

    /// Ends the fetch and removes what it was still writing. Blocks.
    fn end(&self, begun: &[PathBuf]) {
        *self.0.lock() = true;
        for path in begun {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// The places for whole files that are fetched at once, whoever asks for them. Files that only later
/// starts need hold half of them at most, so a start's never wait behind those alone.
#[derive(Debug)]
struct FilePlaces {
    all: Arc<Semaphore>,
    later: Arc<Semaphore>,
}

impl FilePlaces {
    fn new(count: usize) -> Self {
        FilePlaces {
            all: Arc::new(Semaphore::new(count)),
            later: Arc::new(Semaphore::new((count / 2).max(1))),
        }
    }

    /// Waits for a place for a file of a fetch whose purpose `purpose` tells.
    async fn take(
        &self,
        purpose: &mut watch::Receiver<FetchPurpose>,
    ) -> [Option<OwnedSemaphorePermit>; 2] {
        let later = if *purpose.borrow_and_update() == FetchPurpose::LaterStarts {
            let waited = async {
                let waits = |purpose: &FetchPurpose| *purpose == FetchPurpose::StartWaits;
                if purpose.wait_for(waits).await.is_err() {
                    // Nobody can change it any more.
                    std::future::pending::<()>().await;
                }
            };
            tokio::select! {
                place = Arc::clone(&self.later).acquire_owned() => place.ok(),
                () = waited => None,
            }
        } else {
            None
        };
        [later, Arc::clone(&self.all).acquire_owned().await.ok()]
    }
}

/// The node's durable origin, as the remote process moves bytes to and from it.
#[derive(Debug)]
pub struct DurableOrigin {
    origin: Origin,
    scheduler: RequestScheduler,
    documents: DocumentFetches,
    fills: Arc<Fills>,
    fetches: AtomicU64,
    files: Arc<FilePlaces>,
    uploads: OpenUploads,
    peers: std::sync::OnceLock<DocumentPeers>,
    report: Option<Arc<dyn MissingReport>>,
}

/// The holders a root or document read asks beside the origin: discovery's hints, read through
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

    /// Refuses `bytes` that do not hash to the digest the read names.
    fn check(&self, bytes: &[u8]) -> Result<()> {
        let digest = self.digest();
        if ObjectDigest::of_bytes(bytes) == digest {
            return Ok(());
        }
        let what = match self {
            PeerAsk::Root { .. } => "root",
            PeerAsk::Document { .. } => "document",
        };
        Err(RemoteError::refused(
            format!("the {what} does not hash to {digest}"),
            false,
        ))
    }
}

impl DocumentPeers {
    /// Reads the hinted holders of a root or a document through `client`.
    pub fn new(
        engine: Arc<agentrun_remote_reads::Engine>,
        client: Arc<crate::peer::PeerClient>,
    ) -> Self {
        DocumentPeers { engine, client }
    }

    /// The holders hinted for `ask`; where there is none, an interest is noted for `blob`.
    fn holders(&self, ask: &PeerAsk, blob: &str) -> Vec<agentrun_remote_reads::Holder> {
        use agentrun_remote_reads::{Interest, InterestKind};
        let digest = ask.digest();
        let mut discovery = self.engine.discovery().lock();
        discovery.look(&digest, Instant::now(), || {
            let (kind, tenant, artifact) = match ask {
                PeerAsk::Root {
                    artifact, tenant, ..
                } => (InterestKind::Root, *tenant, Some(*artifact)),
                PeerAsk::Document { .. } => (InterestKind::Document, None, None),
            };
            Interest {
                digest,
                kind,
                blob: blob.to_string(),
                tenant,
                artifact,
            }
        })
    }

    /// The bytes of `ask` from a hinted holder, checked, where one serves them within `attempt`
    /// and before `until`: the next one is asked once the one before it failed. One that failed
    /// lately, or answered that it is busy or lacks the document, is passed over.
    async fn read(
        &self,
        ask: &PeerAsk,
        blob: &str,
        until: &Until,
        attempt: Duration,
    ) -> Option<Bytes> {
        let name = ObjectName::Content(ask.digest());
        let holders = self.holders(ask, blob);
        let providers = self.engine.providers();
        let records: Vec<Arc<ProviderRecord>> = (holders.iter())
            .map(|holder| providers.record(&holder.endpoint.provider(), holder.weight))
            .collect();
        let now = Instant::now();
        let order = ProviderChoice::new(draw()).order(&records, false, now);
        let mut asked = 0;
        for index in order {
            let (peer, record) = (&holders[index].endpoint, &records[index]);
            let now = Instant::now();
            let end = until
                .get()
                .map_or(now + attempt, |end| end.min(now + attempt));
            if asked == DOCUMENT_HOLDERS || end <= now {
                return None;
            }
            if record.lacks(&name, now) {
                continue;
            }
            let Some(place) = record.start(DOCUMENT_EXPECTED, now) else {
                continue;
            };
            asked += 1;
            let read = self.ask(ask, peer, end).await;
            let outcome = match &read {
                Ok(_) => ProviderOutcome::Served { granted: None },
                Err((_, Some(PeerFailure::Busy { granted }))) => ProviderOutcome::Busy {
                    background: false,
                    granted: *granted,
                },
                Err((_, Some(PeerFailure::NotHeld))) => ProviderOutcome::Lacks(name),
                Err(_) => ProviderOutcome::Failed,
            };
            record.finish(place, outcome, Instant::now());
            match read {
                Ok(bytes) => return Some(bytes),
                Err((reason, _)) => {
                    tracing::debug!(peer = peer.endpoint_id(), %name, %reason, "a hinted holder did not serve a document");
                }
            }
        }
        None
    }

    /// The bytes of `ask` from `peer` before `until`, checked: the failure's text, and the
    /// failure itself where it is the exchange's.
    async fn ask(
        &self,
        ask: &PeerAsk,
        peer: &agentrun_remote_reads::PeerEndpoint,
        until: Instant,
    ) -> std::result::Result<Bytes, (String, Option<PeerFailure>)> {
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
                self.client.root(peer, read, until).await
            }
            PeerAsk::Document { digest } => {
                let read = crate::peer::wire::DocumentRead {
                    version: crate::peer::wire::version(),
                    request_id: crate::peer::PeerClient::request_id(),
                    digest: digest.as_bytes().to_vec(),
                    ends: Some(self.client.ends(peer)),
                    maximum_bytes: DocumentKind::Other.max_bytes(),
                };
                self.client.document(peer, read, until).await
            }
        };
        let bytes = read.map_err(|failure| (format!("{failure:?}"), Some(failure)))?;
        match ask.check(&bytes) {
            Ok(()) => Ok(bytes),
            Err(error) => Err((error.to_string(), None)),
        }
    }
}

/// `fetch`, which reads `object` for `purpose`: where a start comes to wait for it, the requests
/// it already made leave the fills' queue too.
async fn lifting<T>(
    broker: &RangeBroker,
    object: &ObjectRef,
    purpose: &mut watch::Receiver<FetchPurpose>,
    fetch: impl Future<Output = T>,
) -> T {
    tokio::pin!(fetch);
    if *purpose.borrow_and_update() == FetchPurpose::LaterStarts {
        let waited = async {
            let waits = |purpose: &FetchPurpose| *purpose == FetchPurpose::StartWaits;
            purpose.wait_for(waits).await.is_ok()
        };
        tokio::select! {
            whole = &mut fetch => return whole,
            // Where nobody can change the purpose any more, it stays.
            waited = waited => if !waited {
                return fetch.await;
            },
        }
        loop {
            broker.start_waits(object, 0..object.size, object.size <= URGENT_FILE_BYTES);
            tokio::select! {
                whole = &mut fetch => return whole,
                () = tokio::time::sleep(LIFTED_EVERY) => {}
            }
        }
    }
    fetch.await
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
            files: Arc::new(FilePlaces::new(crate::bound::WHOLE_FILE_FETCHES as usize)),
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

    /// Fetches each of `files` whole, each object once whatever number of them name it, at most
    /// [`FILES_AT_ONCE`] at a time: from the origin, and for a `reader` from the holders that its
    /// file's source finds. Answers the bytes of the objects. A fetch that fails, or that is not over
    /// by `deadline`, leaves the files it finished and nothing else.
    pub async fn fetch_files(
        &self,
        files: Vec<FetchInto>,
        reader: Option<TenantId>,
        deadline: Instant,
        purpose: watch::Receiver<FetchPurpose>,
    ) -> Result<u64> {
        let fetch = self.fetches.fetch_add(1, Ordering::Relaxed);
        let mut queue = whole_files(files, fetch)?.into_iter();
        let mut brokers: Vec<(Option<ObjectDigest>, RangeBroker)> = Vec::new();
        let stop = CancellationToken::new();
        let over = Over::default();
        let mut begun: Vec<PathBuf> = Vec::new();
        let mut tasks = tokio::task::JoinSet::new();
        let mut bytes = 0u64;
        let outcome = tokio::time::timeout_at(deadline, async {
            loop {
                while tasks.len() < FILES_AT_ONCE {
                    let Some(file) = queue.next() else { break };
                    let source = file.source.filter(|_| reader.is_some());
                    let broker = match brokers.iter().find(|(of, _)| *of == source) {
                        Some((_, broker)) => broker.clone(),
                        None => {
                            let broker = self.file_broker(source, reader)?;
                            brokers.push((source, broker.clone()));
                            broker
                        }
                    };
                    begun.push(file.staging.clone());
                    let (stop, over) = (stop.clone(), over.clone());
                    let (places, purpose) = (Arc::clone(&self.files), purpose.clone());
                    tasks.spawn(fetch_whole(broker, file, places, purpose, stop, over));
                }
                match tasks.join_next().await {
                    None => return Ok::<(), RemoteError>(()),
                    Some(Ok(size)) => bytes += size?,
                    Some(Err(error)) => return Err(RemoteError::refused(error.to_string(), true)),
                }
            }
        })
        .await;
        let failure = match outcome {
            Ok(Ok(())) => return Ok(bytes),
            Ok(Err(error)) => error,
            Err(_) => RemoteError::refused("the fetch's deadline passed", true),
        };
        stop.cancel();
        tasks.shutdown().await;
        let _ = tokio::task::spawn_blocking(move || over.end(&begun)).await;
        Err(failure)
    }

    /// A broker for files whose holders `source` finds, read for `reader`.
    fn file_broker(
        &self,
        source: Option<ObjectDigest>,
        reader: Option<TenantId>,
    ) -> Result<RangeBroker> {
        match source {
            Some(source) => {
                let source = source.to_string();
                (self.fills).broker_for(RequestClass::Startup, &source, reader, None)
            }
            None => self.fills.broker(RequestClass::Startup),
        }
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

    /// Fetches the root `root` names, for `tenant`, and checks it binds `artifact` and
    /// `manifest`.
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
        // Its bytes are the ones its name says, wherever they came from.
        check_bound(document.bytes(), artifact, manifest)?;
        Ok(document)
    }

    /// Reads `key`, shared with every other reader of it: from the origin and, where `ask` names
    /// a peer read, from its holders beside it. Bytes that `ask` names are checked against their
    /// digest.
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
        let peers = self.peers.get().cloned();
        let store = Arc::clone(self.fills.hydration());
        self.documents
            .read(key, kind, Some(deadline), move |until| async move {
                let whole = async {
                    let read = read_document(&origin, &owned, kind, &until, report.as_deref());
                    let Some((ask, blob)) = ask else {
                        return read.await;
                    };
                    let origin = async {
                        let bytes = read.await?;
                        ask.check(&bytes).map(|()| bytes)
                    };
                    let Some(peers) = &peers else {
                        return origin.await;
                    };
                    let holders = |attempt| peers.read(&ask, &blob, &until, attempt);
                    first_whole(holders, origin).await
                };
                let bytes = whole.await?;
                if kind == DocumentKind::Root {
                    // Before the answer: what is opened next looks for them in the store.
                    let root = bytes.clone();
                    let kept =
                        tokio::task::spawn_blocking(move || crate::carried::keep(&store, &root));
                    let _ = kept.await;
                }
                Ok(bytes)
            })
            .await
    }
}

/// The answer that is there first of the holders', which `holders` asks giving each the time it is
/// told, and the origin's; the other request is dropped. Holders that had nothing are asked again
/// while the origin has not answered. Once it failed for good, those being asked are waited for,
/// and where they have nothing either, its failure is the read's. The holders are asked first: that
/// notes what this node looks for, also where the origin answers at once.
async fn first_whole<H>(
    mut holders: impl FnMut(Duration) -> H,
    origin: impl Future<Output = Result<Bytes>>,
) -> Result<Bytes>
where
    H: Future<Output = Option<Bytes>>,
{
    tokio::pin!(origin);
    let mut attempt = HOLDER_ATTEMPT;
    loop {
        let held = holders(attempt);
        tokio::pin!(held);
        tokio::select! {
            biased;
            served = &mut held => if let Some(bytes) = served {
                return Ok(bytes);
            },
            read = &mut origin => return match read {
                Ok(bytes) => Ok(bytes),
                Err(failure) => held.await.ok_or(failure),
            },
        }
        tokio::select! {
            read = &mut origin => return read,
            () = tokio::time::sleep(HOLDERS_AGAIN) => {}
        }
        attempt = (attempt * 2).min(DOCUMENT_ATTEMPT);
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
    check_bound(bytes, artifact, manifest)
}

/// Checks root bytes against the artifact and manifest they must bind.
fn check_bound(bytes: &[u8], artifact: &ArtifactId, manifest: &ContentDigest) -> Result<()> {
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

/// A number no other read of the node draws.
fn draw() -> u64 {
    let id = agentrun_identity::Uuid::now_v7();
    let (_, drawn) = id.as_bytes().split_at(8);
    drawn
        .iter()
        .fold(0, |all, byte| all << 8 | u64::from(*byte))
}

/// Reads the document at `key` of `origin`, again after each failure that may pass while `until`
/// leaves time for it.
async fn read_document(
    origin: &Origin,
    key: &str,
    kind: DocumentKind,
    until: &Until,
    report: Option<&dyn MissingReport>,
) -> Result<Bytes> {
    let mut wait = AGAIN_FIRST;
    let read = loop {
        // One that is down is asked by one of its readers at a time; the others learn from it.
        if let Some(outage) = origin.outage() {
            outage.turn().await;
        }
        let bounds = ReadBounds {
            timeout: DOCUMENT_ATTEMPT,
            deadline: until.get(),
        };
        let read = origin.read_whole(key, kind.max_bytes(), bounds).await;
        match &read {
            Err(error) if error.is_retryable() && until.has(wait) => {
                tracing::debug!(key, %error, "a document is asked of the origin again");
                METRICS.documents_retried_total.inc();
            }
            _ => break read,
        }
        // Half the wait, and up to half again: readers that failed together come back apart.
        let more = SplitMix64::new(draw()).below(wait.as_micros() as u64 / 2);
        tokio::time::sleep(wait / 2 + Duration::from_micros(more)).await;
        wait = (wait * 2).min(AGAIN_MOST);
    };
    if let Err(error) = &read
        && error.http_status() == Some(404)
    {
        if let Some(report) = report
            && error.is_no_such_key()
        {
            report.missing(key);
        }
        return Err(RemoteError::refused(
            format!("the origin holds no {key}"),
            false,
        ));
    }
    read.context(OriginSnafu)
}

/// The objects that `files` name, each once with every file that is to hold it.
fn whole_files(files: Vec<FetchInto>, fetch: u64) -> Result<Vec<WholeFile>> {
    let mut at: HashMap<(ObjectName, u64, Option<CopyId>), usize> = HashMap::new();
    let mut whole: Vec<WholeFile> = Vec::with_capacity(files.len());
    for file in files {
        let object = parse_object(&file.object, file.size)?;
        match at.entry((object.name, object.size, object.copy)) {
            Entry::Occupied(held) => {
                if let Some(held) = whole.get_mut(*held.get()) {
                    held.source = held.source.or(file.source);
                    held.others.push(file.path);
                }
            }
            Entry::Vacant(free) => {
                let n = whole.len();
                free.insert(n);
                whole.push(WholeFile {
                    object,
                    source: file.source,
                    staging: staging_path(&file.path, fetch, n),
                    first: file.path,
                    others: Vec::new(),
                });
            }
        }
    }
    Ok(whole)
}

/// Fetches one object into its files; answers its size.
async fn fetch_whole(
    broker: RangeBroker,
    file: WholeFile,
    places: Arc<FilePlaces>,
    mut purpose: watch::Receiver<FetchPurpose>,
    stop: CancellationToken,
    over: Over,
) -> Result<u64> {
    let object = file.object;
    let _place = places.take(&mut purpose).await;
    let target = create_file(&file.staging).await?;
    let asked = purpose.clone();
    let kind = || asked.borrow().kind(object.size);
    let whole = assemble(&broker, &object, kind, &target, 0, None, &stop);
    lifting(&broker, &object, &mut purpose, whole)
        .await
        .map_err(|reason| RemoteError::refused(reason, true))?;
    check_copy(&broker, &object, kind(), &target)
        .await
        .map_err(|reason| RemoteError::refused(reason, true))?;
    tokio::task::spawn_blocking(move || over.put(&file.staging, &file.first, &file.others))
        .await
        .map_err(|e| RemoteError::refused(e.to_string(), true))?
        .map_err(|e| RemoteError::refused(e.to_string(), true))?;
    Ok(object.size)
}

/// A name in `path`'s directory that says which staged file it is a copy of.
fn beside(path: &Path, staging: &Path) -> PathBuf {
    let mut name = staging.file_name().unwrap_or_default().to_os_string();
    name.push("-");
    name.push(path.file_name().unwrap_or_default());
    path.with_file_name(name)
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
