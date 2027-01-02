//! What the remote channel's requests do: the process's shared state and the handler of each
//! request kind. The server ([`crate::channel::server`]) owns the connections; this module owns
//! what each request means.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use agentrun_identity::{ArtifactId, ContentDigest, ObjectDigest, SandboxId, TenantId};
use agentrun_node_channel::remote::v1::{self as wire, answer, request};
use agentrun_publication::PublicationStep;
use agentrun_remote_reads::{Engine, PeerEndpoint, Seed};
use bytes::Bytes;
use parking_lot::Mutex;
use serde::Serialize;
use tokio::sync::watch;

use crate::backing::{BackingKey, BackingKind, Backings};
use crate::clock::{deadline, unix_millis, unix_secs};
use crate::durable::{DurableOrigin, FetchInto, FetchPurpose, StoreSource};
use crate::error::{RemoteError, Result};
use crate::fill::{FillTarget, Fills};
use crate::flatten::{self, Flattens};
use crate::held::HeldIndex;
use crate::metrics::METRICS;
use crate::peer::PeerImports;
use crate::publication::PublicationSteps;
use crate::records::jobs::{FlattenJob, ForgetRanges, HydrationJob};
use crate::records::peer::{
    CancelPeerImport, PeerDocumentFetch, PeerImport, PeerObjectsFetch, PeerSeed,
};

/// How long a publication's cancel waits for the running step.
pub const CANCEL_WAIT: Duration = Duration::from_secs(20);

/// Whether the process serves yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Reopening what an earlier process served.
    Recovering,
    /// Every backing it holds is served or recorded as ended.
    Serving,
    /// It ends: its devices are the next process's.
    Stopping,
}

/// Whether a process that recovers or stops does what `request` asks. It tells what it is, takes
/// what it is told and ends work; it begins none, whose reads and device commands the devices of
/// waiting guests need, and changes no backing. Every kind is named, so that a new one is judged.
fn answers_always(request: &request::Request) -> bool {
    use request::Request as R;
    match request {
        R::Hello(_)
        | R::Watch(_)
        | R::List(_)
        | R::HeldManifests(_)
        | R::SeedPeers(_)
        | R::CancelFill(_)
        | R::CancelFlatten(_)
        | R::CancelPublication(_)
        | R::AcknowledgePublication(_)
        | R::CancelPeerImport(_)
        | R::FetchWaited(_) => true,
        R::OpenMemory(_)
        | R::OpenRootfs(_)
        | R::Close(_)
        | R::FlushMemory(_)
        | R::Fill(_)
        | R::Forget(_)
        | R::Flatten(_)
        | R::Publish(_)
        | R::AbortUploads(_)
        | R::Store(_)
        | R::FetchFiles(_)
        | R::FetchDocument(_)
        | R::ReadRoot(_)
        | R::ImportPeer(_)
        | R::FetchPeerDocument(_)
        | R::FetchPeerObjects(_)
        | R::VerifyObjects(_)
        | R::ReleaseStock(_) => false,
    }
}

/// Releases the device stock: deletes every stocked device with its record, stocks none until
/// the process restarts, stops every lower no execution is a member of.
pub trait StockRelease: Send + Sync + std::fmt::Debug {
    /// Releases the stock; answers the stocked devices deleted. Blocking.
    fn release(&self) -> Result<u64>;

    /// Ends the stock's refills and leaves what it holds for the next process. Blocking.
    fn close(&self);
}

/// What a request's handler answers.
pub enum Reply {
    /// One answer.
    Answer(answer::Answer),
    /// `Accepted` at once, then the outcome on the same connection.
    Background(agentrun_remote_reads::BoxFuture<'static, answer::Answer>),
    /// The same for a wait for work that runs by itself: the wait is dropped with its connection,
    /// and what the work does without it is its own rule.
    Joined(agentrun_remote_reads::BoxFuture<'static, answer::Answer>),
    /// The same for a fetch of files, which ends with its connection; what they are fetched for
    /// may change while it runs.
    Fetch {
        outcome: agentrun_remote_reads::BoxFuture<'static, answer::Answer>,
        purpose: tokio::sync::watch::Sender<FetchPurpose>,
    },
}

impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Reply::Answer(answer) => f.debug_tuple("Answer").field(answer).finish(),
            Reply::Background(_) => f.write_str("Background"),
            Reply::Joined(_) => f.write_str("Joined"),
            Reply::Fetch { .. } => f.write_str("Fetch"),
        }
    }
}

/// The remote process's shared state, as the channel serves it.
pub struct RemoteService {
    pid: i32,
    start_time: u64,
    phase: watch::Sender<Phase>,
    backings: Arc<Backings>,
    engine: Option<Arc<Engine>>,
    fills: Option<Arc<Fills>>,
    flattens: Arc<Flattens>,
    publications: Option<Arc<dyn PublicationSteps>>,
    origin: Option<Arc<DurableOrigin>>,
    imports: Option<Arc<PeerImports>>,
    stock: Option<Arc<dyn StockRelease>>,
    held: Mutex<HeldIndex>,
    answered_at: AtomicU64,
}

impl std::fmt::Debug for RemoteService {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteService")
            .field("pid", &self.pid)
            .field("phase", &*self.phase.borrow())
            .field("backings", &self.backings)
            .finish_non_exhaustive()
    }
}

/// What a service is built from; every part but the backings is optional, and a request for a
/// part this process lacks is refused.
#[derive(Debug)]
pub struct ServiceParts {
    pub pid: i32,
    pub start_time: u64,
    pub backings: Arc<Backings>,
    pub engine: Option<Arc<Engine>>,
    pub fills: Option<Arc<Fills>>,
    pub publications: Option<Arc<dyn PublicationSteps>>,
    pub origin: Option<Arc<DurableOrigin>>,
    pub imports: Option<Arc<PeerImports>>,
    pub stock: Option<Arc<dyn StockRelease>>,
    /// The sparse cache, which a flatten may read.
    pub chunks: Option<Arc<dyn agentrun_remote_reads::ChunkStore>>,
}

fn record<T: Serialize>(value: &T) -> wire::Record {
    wire::Record {
        json: serde_json::to_vec(value).unwrap_or_default(),
    }
}

fn refused(error: &RemoteError) -> answer::Answer {
    let (reason, retryable) = error.refusal();
    answer::Answer::Refused(wire::Refused { reason, retryable })
}

fn refuse(reason: impl Into<String>, retryable: bool) -> answer::Answer {
    answer::Answer::Refused(wire::Refused {
        reason: reason.into(),
        retryable,
    })
}

fn closed() -> answer::Answer {
    answer::Answer::Closed(wire::Closed {})
}

fn decode<T: serde::de::DeserializeOwned>(what: &str, json: &[u8]) -> Result<T> {
    serde_json::from_slice(json)
        .map_err(|e| RemoteError::refused(format!("an undecodable {what}: {e}"), false))
}

impl RemoteService {
    /// A service over `parts`, recovering until [`RemoteService::set_serving`].
    pub fn new(parts: ServiceParts) -> Arc<Self> {
        let (phase, _) = watch::channel(Phase::Recovering);
        METRICS
            .start_time_seconds
            .set(i64::try_from(unix_secs()).unwrap_or(i64::MAX));
        Arc::new(RemoteService {
            pid: parts.pid,
            start_time: parts.start_time,
            phase,
            backings: parts.backings,
            engine: parts.engine,
            fills: parts.fills,
            flattens: Flattens::over(parts.chunks),
            publications: parts.publications,
            origin: parts.origin,
            imports: parts.imports,
            stock: parts.stock,
            held: Mutex::new(HeldIndex::new()),
            answered_at: AtomicU64::new(0),
        })
    }

    /// The backings.
    pub fn backings(&self) -> &Arc<Backings> {
        &self.backings
    }

    /// The phase now.
    pub fn phase(&self) -> Phase {
        *self.phase.borrow()
    }

    /// The process serves: every backing it holds is served or recorded as ended.
    pub fn set_serving(&self) {
        self.phase.send_replace(Phase::Serving);
    }

    /// A watch of the phase.
    pub fn watch_phase(&self) -> watch::Receiver<Phase> {
        self.phase.subscribe()
    }

    /// The shared state answered its probe at `unix_millis`.
    pub fn probe_answered(&self, at_unix_millis: u64) {
        self.answered_at.store(at_unix_millis, Ordering::Release);
    }

    /// The process ends: from now on it begins no work.
    pub fn set_stopping(&self) {
        self.phase.send_replace(Phase::Stopping);
    }

    /// Why the process does not do what `request` asks now, where it does not: it will once it
    /// serves, or the next process will.
    pub fn refuses_now(&self, request: &request::Request) -> Option<&'static str> {
        let reason = match self.phase() {
            Phase::Serving => return None,
            Phase::Recovering => "the remote process is recovering",
            Phase::Stopping => "the remote process stops",
        };
        (!answers_always(request)).then_some(reason)
    }

    /// Whether the process can do what it is for no longer, whatever it still answers: it starts
    /// and stops no device any more. A new process can, and takes the devices back.
    pub fn is_lost(&self) -> bool {
        self.backings.driver().is_lost()
    }

    /// The process's status, as `Hello` and each beat answer it.
    pub fn status(&self) -> wire::Status {
        let answered = self.answered_at.load(Ordering::Acquire);
        let unanswered_ms = if answered == 0 {
            0
        } else {
            unix_millis().saturating_sub(answered)
        };
        METRICS
            .unanswered_seconds
            .set(i64::try_from(unanswered_ms / 1000).unwrap_or(i64::MAX));
        let serving = self.backings.serving();
        METRICS
            .backings
            .set(i64::try_from(serving).unwrap_or(i64::MAX));
        crate::metrics::refresh_proportional_set(unix_millis());
        wire::Status {
            pid: self.pid,
            start_time: self.start_time,
            phase: match self.phase() {
                // The next process recovers: until then nothing is served either.
                Phase::Recovering | Phase::Stopping => wire::Phase::Recovering,
                Phase::Serving => wire::Phase::Serving,
            } as i32,
            backings: serving as u64,
            // One that is lost presents no further device.
            devices: (!self.is_lost())
                .then(|| self.backings.driver().device_recovery())
                .flatten()
                .map(|recovery| recovery as i32),
            unanswered_ms,
            device_room_low: self.backings.driver().device_room_low(),
            pages_memory: self.backings.driver().pages_memory(),
        }
    }

    /// Handles every request but `Watch` and the opens, which own their connection.
    pub async fn handle(self: &Arc<Self>, request: request::Request) -> Reply {
        use request::Request as R;
        if let Some(reason) = self.refuses_now(&request) {
            return Reply::Answer(refuse(reason, true));
        }
        match request {
            R::Hello(_) => Reply::Answer(answer::Answer::Hello(self.status())),
            R::List(_) => Reply::Answer(answer::Answer::Listed(wire::Listed {
                backings: self.backings.list(),
            })),
            R::Close(close) => Reply::Answer(self.close(close).await),
            R::FlushMemory(flush) => Reply::Answer(self.flush(flush).await),
            R::Fill(fill) => self.fill(fill),
            R::CancelFill(cancel) => Reply::Answer(self.cancel_fill(&cancel)),
            R::Forget(forget) => Reply::Answer(self.forget(&forget).await),
            R::Flatten(flatten) => self.flatten(&flatten),
            R::CancelFlatten(cancel) => Reply::Answer(
                match self
                    .flattens
                    .cancel(cancel.key.as_deref(), flatten::CANCEL_WAIT)
                    .await
                {
                    Ok(()) => closed(),
                    Err(error) => refused(&error),
                },
            ),
            R::Publish(publish) => self.publish(&publish),
            R::CancelPublication(job) => Reply::Answer(self.cancel_publication(&job).await),
            R::AcknowledgePublication(job) => Reply::Answer(self.acknowledge(&job)),
            R::AbortUploads(abort) => Reply::Answer(self.abort_uploads(abort).await),
            R::Store(store) => self.store(store),
            R::FetchFiles(fetch) => self.fetch_files(fetch),
            R::FetchWaited(_) => Reply::Answer(refuse("no fetch runs on this connection", false)),
            R::FetchDocument(fetch) => Reply::Answer(self.fetch_document(&fetch).await),
            R::ReadRoot(read) => Reply::Answer(self.read_root(&read).await),
            R::HeldManifests(update) => {
                let applied = self.held.lock().apply(&update);
                Reply::Answer(answer::Answer::HeldAt(wire::HeldPosition {
                    epoch: applied.position.0,
                    seq: applied.position.1,
                }))
            }
            R::ImportPeer(record) => self.import_peer(&record),
            R::CancelPeerImport(record) => Reply::Answer(self.cancel_import(&record).await),
            R::SeedPeers(record) => Reply::Answer(self.seed(&record)),
            R::FetchPeerDocument(record) => Reply::Answer(self.fetch_peer_document(&record).await),
            R::FetchPeerObjects(record) => self.fetch_peer_objects(&record),
            R::VerifyObjects(verify) => self.verify_objects(verify),
            R::ReleaseStock(_) => Reply::Answer(self.release_stock().await),
            R::Watch(_) | R::OpenMemory(_) | R::OpenRootfs(_) => {
                Reply::Answer(refuse("a request that owns its connection", false))
            }
        }
    }

    async fn close(&self, close: wire::Close) -> answer::Answer {
        let kind = match wire::BackingKind::try_from(close.kind) {
            Ok(wire::BackingKind::Memory) => BackingKind::Memory,
            Ok(wire::BackingKind::Rootfs) => BackingKind::Rootfs,
            _ => return refuse("a close of no backing kind", false),
        };
        let Ok(sandbox) = SandboxId::parse(&close.sandbox) else {
            return refuse(format!("{:?} is not a sandbox", close.sandbox), false);
        };
        let key = BackingKey {
            kind,
            sandbox,
            execution: close.execution,
        };
        match self.backings.close(&key, close.backing).await {
            Ok(()) => closed(),
            Err(error) => refused(&error),
        }
    }

    async fn flush(&self, flush: wire::FlushMemory) -> answer::Answer {
        let Ok(sandbox) = SandboxId::parse(&flush.sandbox) else {
            return refuse(format!("{:?} is not a sandbox", flush.sandbox), false);
        };
        // An unspecified kind is the memory backing, as callers before the kind meant.
        let (kind, what) = match wire::BackingKind::try_from(flush.kind) {
            Ok(wire::BackingKind::Unspecified | wire::BackingKind::Memory) => {
                (BackingKind::Memory, "memory")
            }
            Ok(wire::BackingKind::Rootfs) => (BackingKind::Rootfs, "root"),
            Err(_) => return refuse("a flush of no backing kind", false),
        };
        match self
            .backings
            .flush_reads(kind, sandbox, flush.execution)
            .await
        {
            Ok(true) => answer::Answer::Flushed(wire::Flushed {}),
            Ok(false) => refuse(format!("no {what} backing of that execution serves"), false),
            Err(error) => refused(&error),
        }
    }

    fn fill_target(store: i32) -> Option<FillTarget> {
        match wire::FillStore::try_from(store) {
            Ok(wire::FillStore::Hydration) | Ok(wire::FillStore::Unspecified) => {
                Some(FillTarget::Hydration)
            }
            Ok(wire::FillStore::Publication) => Some(FillTarget::Publication),
            Err(_) => None,
        }
    }

    fn fill(self: &Arc<Self>, fill: wire::Fill) -> Reply {
        let Some(fills) = self.fills.clone() else {
            return Reply::Answer(refuse("this remote process fills nothing", false));
        };
        let Some(target) = RemoteService::fill_target(fill.store) else {
            return Reply::Answer(refuse("a fill of an unknown store", false));
        };
        let job: HydrationJob = match decode("fill job", &fill.job) {
            Ok(job) => job,
            Err(error) => return Reply::Answer(refused(&error)),
        };
        Reply::Joined(Box::pin(async move {
            match fills.fill(job, target).await {
                Ok(outcome) => answer::Answer::Filled(record(&outcome)),
                Err(error) => refused(&error),
            }
        }))
    }

    fn cancel_fill(&self, cancel: &wire::CancelFill) -> answer::Answer {
        let Some(fills) = &self.fills else {
            return refuse("this remote process fills nothing", false);
        };
        let Some(target) = RemoteService::fill_target(cancel.store) else {
            return refuse("a cancel of an unknown store", false);
        };
        fills.cancel(target, &cancel.key);
        closed()
    }

    async fn forget(&self, forget: &wire::Forget) -> answer::Answer {
        let Some(fills) = &self.fills else {
            return refuse("this remote process fills nothing", false);
        };
        let ranges: ForgetRanges = match decode("set of ranges", &forget.ranges) {
            Ok(ranges) => ranges,
            Err(error) => return refused(&error),
        };
        match fills.forget(ranges.ranges).await {
            Ok((chunks, bytes)) => answer::Answer::Forgotten(wire::Forgotten {
                withdrawn_chunks: chunks,
                reclaimed_bytes: bytes,
            }),
            Err(error) => refused(&error),
        }
    }

    fn flatten(self: &Arc<Self>, flatten: &wire::Flatten) -> Reply {
        let job: FlattenJob = match decode("flatten job", &flatten.job) {
            Ok(job) => job,
            Err(error) => return Reply::Answer(refused(&error)),
        };
        let flattens = Arc::clone(&self.flattens);
        Reply::Background(Box::pin(async move {
            match flattens.flatten(job).await {
                Ok(outcome) => answer::Answer::Flattened(record(&outcome)),
                Err(error) => refused(&error),
            }
        }))
    }

    fn publish(self: &Arc<Self>, publish: &wire::Publish) -> Reply {
        let Some(publications) = self.publications.clone() else {
            return Reply::Answer(refuse("this remote process publishes nothing", false));
        };
        let (fence, step) = match PublicationStep::from_request(publish) {
            Ok(order) => order,
            Err(error) => return Reply::Answer(refuse(error.to_string(), false)),
        };
        Reply::Background(Box::pin(async move {
            // The channel carries the step's outcome alone; the record is the remote
            // process's own.
            match publications.publish(fence, step).await {
                Ok(step) => answer::Answer::Published(record(&step.outcome)),
                Err(error) => {
                    // The answer carries the failure's outermost message, which is all the
                    // job's record keeps; the cause beneath it (the origin's status, the file
                    // that would not open) is told here or nowhere.
                    tracing::warn!(error = ?error, fence, "a publication step failed");
                    refused(&error)
                }
            }
        }))
    }

    async fn cancel_publication(&self, job: &wire::PublicationJob) -> answer::Answer {
        let Some(publications) = &self.publications else {
            return refuse("this remote process publishes nothing", false);
        };
        let Ok(artifact) = ArtifactId::parse(&job.artifact_id) else {
            return refuse(format!("{:?} is not an artifact", job.artifact_id), false);
        };
        match tokio::time::timeout(CANCEL_WAIT, publications.cancel(artifact, job.fence)).await {
            Ok(Ok(())) => closed(),
            Ok(Err(error)) => refused(&error),
            Err(_) => refuse("the step is still stopping", true),
        }
    }

    fn acknowledge(&self, job: &wire::PublicationJob) -> answer::Answer {
        let Some(publications) = &self.publications else {
            return refuse("this remote process publishes nothing", false);
        };
        let Ok(artifact) = ArtifactId::parse(&job.artifact_id) else {
            return refuse(format!("{:?} is not an artifact", job.artifact_id), false);
        };
        match publications.acknowledge(artifact, job.fence) {
            Ok(()) => closed(),
            Err(error) => refused(&error),
        }
    }

    async fn abort_uploads(&self, abort: wire::AbortUploads) -> answer::Answer {
        // An upload with no ID is one that this process began for a store and knows itself.
        let (known, uploads): (Vec<_>, Vec<_>) =
            (abort.uploads.into_iter()).partition(|(_, upload)| upload.is_empty());
        let mut left = Vec::new();
        if !known.is_empty()
            && let Some(origin) = &self.origin
        {
            let keys: Vec<String> = known.into_iter().map(|(key, _)| key).collect();
            left = origin.give_up_uploads(&keys).await;
        }
        if !uploads.is_empty() {
            let Some(publications) = &self.publications else {
                return refuse("this remote process publishes nothing", false);
            };
            let uploads: BTreeMap<String, String> = uploads.into_iter().collect();
            left.extend(publications.abort_uploads(uploads).await.into_keys());
        }
        if left.is_empty() {
            closed()
        } else {
            refuse(format!("uploads left open: {}", left.join(", ")), true)
        }
    }

    fn store(self: &Arc<Self>, store: wire::Store) -> Reply {
        let Some(origin) = self.origin.clone() else {
            return Reply::Answer(refuse("this node has no durable origin", false));
        };
        let mut objects = Vec::with_capacity(store.objects.len());
        for object in store.objects {
            let source = match object.source {
                Some(wire::store_object::Source::File(file)) => StoreSource::File {
                    path: path_of(file.path),
                    size: file.size,
                    digest: file.digest,
                },
                Some(wire::store_object::Source::Bytes(bytes)) => StoreSource::Bytes {
                    data: Bytes::from(bytes.data),
                    digest: bytes.digest,
                },
                None => {
                    return Reply::Answer(refuse(format!("{} names no source", object.key), false));
                }
            };
            objects.push((object.key, source));
        }
        Reply::Background(Box::pin(async move {
            match origin.store(objects).await {
                Ok(report) => answer::Answer::Stored(wire::Stored {
                    objects: report.objects,
                    sent_bytes: report.sent_bytes,
                    present_bytes: report.present_bytes,
                }),
                Err(error) => refused(&error),
            }
        }))
    }

    fn fetch_files(self: &Arc<Self>, fetch: wire::FetchFiles) -> Reply {
        let Some(origin) = self.origin.clone() else {
            return Reply::Answer(refuse("this node has no durable origin", true));
        };
        let Some(until) = deadline(fetch.deadline_unix_millis) else {
            return Reply::Answer(refuse("the fetch's deadline passed", true));
        };
        let purpose = match fetch.purpose() {
            wire::FetchPurpose::StartWaits => FetchPurpose::StartWaits,
            wire::FetchPurpose::LaterStarts => FetchPurpose::LaterStarts,
            wire::FetchPurpose::Unspecified => {
                return Reply::Answer(refuse("the fetch names no purpose", false));
            }
        };
        let files = fetch
            .files
            .into_iter()
            .map(|file| FetchInto {
                object: file.digest,
                size: file.size,
                path: path_of(file.path),
                source: (file.source.as_deref())
                    .and_then(|digest| <[u8; 32]>::try_from(digest).ok())
                    .map(ObjectDigest::from_bytes),
            })
            .collect();
        let reader = (fetch.reader.as_deref()).and_then(|reader| TenantId::parse(reader).ok());
        let (purpose, read_for) = tokio::sync::watch::channel(purpose);
        let outcome = Box::pin(async move {
            match origin.fetch_files(files, reader, until, read_for).await {
                Ok(bytes) => answer::Answer::Fetched(wire::Fetched { bytes }),
                Err(error) => refused(&error),
            }
        });
        Reply::Fetch { outcome, purpose }
    }

    fn verify_objects(self: &Arc<Self>, verify: wire::VerifyObjects) -> Reply {
        let Some(origin) = self.origin.clone() else {
            return Reply::Answer(refuse("this node has no durable origin", true));
        };
        let Some(until) = deadline(verify.deadline_unix_millis) else {
            return Reply::Answer(refuse("the read's deadline passed", true));
        };
        Reply::Joined(Box::pin(async move {
            let mut holds = Vec::with_capacity(verify.objects.len());
            for object in &verify.objects {
                let Ok(digest) = ObjectDigest::parse(&object.digest) else {
                    return refuse(format!("{:?} is not a digest", object.digest), false);
                };
                match origin.holds(&object.key, &digest, object.size, until).await {
                    Ok(held) => holds.push(held),
                    Err(error) => return refused(&error),
                }
            }
            answer::Answer::Verified(wire::Verified { holds })
        }))
    }

    async fn fetch_document(&self, fetch: &wire::FetchDocument) -> answer::Answer {
        let Some(origin) = &self.origin else {
            return refuse("this node has no durable origin", true);
        };
        let Some(until) = deadline(fetch.deadline_unix_millis) else {
            return refuse("the fetch's deadline passed", true);
        };
        match origin.fetch_document(&fetch.key, until).await {
            Ok(document) => answer::Answer::Document(wire::Document {
                data: document.bytes().to_vec(),
            }),
            Err(error) => refused(&error),
        }
    }

    async fn read_root(&self, read: &wire::ReadRoot) -> answer::Answer {
        let Some(origin) = &self.origin else {
            return refuse("this node has no durable origin", true);
        };
        let Some(until) = deadline(read.deadline_unix_millis) else {
            return refuse("the read's deadline passed", true);
        };
        let Ok(artifact) = ArtifactId::parse(&read.artifact) else {
            return refuse(format!("{:?} is not an artifact", read.artifact), false);
        };
        let Ok(manifest) = ContentDigest::parse(&read.manifest) else {
            return refuse(
                format!("{:?} is not a manifest digest", read.manifest),
                false,
            );
        };
        let tenant = agentrun_identity::TenantId::parse(&read.tenant).ok();
        match origin
            .read_root(&read.root, &artifact, &manifest, tenant, until)
            .await
        {
            Ok(document) => answer::Answer::Document(wire::Document {
                data: document.bytes().to_vec(),
            }),
            Err(error) => refused(&error),
        }
    }

    fn import_peer(self: &Arc<Self>, json: &wire::Record) -> Reply {
        let Some(imports) = self.imports.clone() else {
            return Reply::Answer(refuse("this remote process dials no peer", false));
        };
        let request: PeerImport = match decode("peer import", &json.json) {
            Ok(request) => request,
            Err(error) => {
                tracing::warn!(%error, "a peer import is refused: its order does not decode");
                return Reply::Answer(refused(&error));
            }
        };
        if let Some(reason) = request.refusal(unix_millis()) {
            tracing::warn!(
                attempt = %request.attempt,
                artifact = %request.artifact,
                reason = %reason,
                "a peer import is refused before a worker takes it"
            );
            return Reply::Answer(refuse(reason, false));
        }
        Reply::Background(Box::pin(async move {
            let (attempt, artifact) = (request.attempt, request.artifact);
            let peer = request.source.instance.clone();
            match imports.import(request).await {
                Ok(imported) => {
                    tracing::info!(
                        %attempt,
                        %artifact,
                        %peer,
                        objects = imported.objects,
                        bytes = imported.bytes,
                        fetched_bytes = imported.fetched_bytes,
                        "a closure was imported from a peer"
                    );
                    answer::Answer::PeerImported(record(&imported))
                }
                Err(error) => {
                    tracing::warn!(
                        %attempt,
                        %artifact,
                        %peer,
                        %error,
                        "a closure import from a peer failed"
                    );
                    refused(&error)
                }
            }
        }))
    }

    /// The client that dials the node's peers, where the process has one.
    pub fn peer_client(&self) -> Option<&Arc<crate::peer::PeerClient>> {
        self.imports.as_ref().map(|imports| imports.client())
    }

    async fn cancel_import(&self, json: &wire::Record) -> answer::Answer {
        let Some(imports) = &self.imports else {
            return refuse("this remote process dials no peer", false);
        };
        let request: CancelPeerImport = match decode("cancel of a peer import", &json.json) {
            Ok(request) => request,
            Err(error) => return refused(&error),
        };
        match imports.cancel(request).await {
            Ok(()) => closed(),
            Err(error) => refused(&error),
        }
    }

    fn seed(&self, json: &wire::Record) -> answer::Answer {
        let Some(engine) = &self.engine else {
            return refuse("this remote process dials no peer", false);
        };
        if self.imports.is_none() {
            return refuse("this remote process dials no peer", false);
        }
        let seed: PeerSeed = match decode("seed", &json.json) {
            Ok(seed) => seed,
            Err(error) => return refused(&error),
        };
        if let Some(reason) = seed.refusal(unix_secs()) {
            return refuse(reason, false);
        }
        let mut holders = Vec::with_capacity(seed.peers.len());
        for peer in &seed.peers {
            match PeerEndpoint::parse(
                &peer.endpoint,
                &peer.node_instance,
                peer.direct_addresses.clone(),
            ) {
                Ok(endpoint) => holders.push(endpoint),
                Err(error) => return refuse(format!("a seed's peer is refused: {error}"), false),
            }
        }
        let digests: Vec<ObjectDigest> = seed.digests.clone();
        let taken = engine
            .discovery()
            .lock()
            .seed(Seed { digests, holders }, tokio::time::Instant::now());
        match taken {
            Ok(()) => {
                METRICS.peer_seeds_total.inc();
                closed()
            }
            Err(error) => refuse(format!("the seed fails its check: {error}"), false),
        }
    }

    async fn fetch_peer_document(&self, json: &wire::Record) -> answer::Answer {
        let Some(imports) = &self.imports else {
            return refuse("this remote process dials no peer", false);
        };
        let request: PeerDocumentFetch = match decode("peer document fetch", &json.json) {
            Ok(request) => request,
            Err(error) => return refused(&error),
        };
        match imports.fetch_document(request).await {
            Ok(document) => answer::Answer::Document(wire::Document {
                data: document.to_vec(),
            }),
            Err(error) => refused(&error),
        }
    }

    fn fetch_peer_objects(self: &Arc<Self>, json: &wire::Record) -> Reply {
        let (Some(imports), Some(fills)) = (self.imports.clone(), self.fills.clone()) else {
            return Reply::Answer(refuse("this remote process dials no peer", false));
        };
        let request: PeerObjectsFetch = match decode("peer objects fetch", &json.json) {
            Ok(request) => request,
            Err(error) => return Reply::Answer(refused(&error)),
        };
        if let Some(reason) = request.refusal() {
            return Reply::Answer(refuse(reason, false));
        }
        Reply::Background(Box::pin(async move {
            match imports.fetch_objects(request, fills.hydration()).await {
                Ok(fetched) => answer::Answer::PeerFetched(record(&fetched)),
                Err(error) => refused(&error),
            }
        }))
    }

    async fn release_stock(&self) -> answer::Answer {
        let (driver, stock) = (Arc::clone(self.backings.driver()), self.stock.clone());
        let released = tokio::task::spawn_blocking(move || {
            let idle = driver.release_idle();
            stock
                .map_or(Ok(0), |stock| stock.release())
                .map(|devices| idle + devices)
        });
        match released.await {
            Ok(Ok(devices)) => answer::Answer::StockReleased(wire::StockReleased { devices }),
            Ok(Err(error)) => refused(&error),
            Err(error) => refuse(error.to_string(), true),
        }
    }

    /// Closes the device stock, where the process keeps one: its refills end within a second
    /// and its devices stay in the kernel for the next process of the node.
    pub async fn close_stock(&self) {
        if let Some(stock) = self.stock.clone() {
            let _ = tokio::task::spawn_blocking(move || stock.close()).await;
        }
    }

    /// The held manifests' index, for the range provider's inventory.
    pub fn held_manifests(&self) -> Vec<ObjectDigest> {
        self.held.lock().manifests().copied().collect()
    }

    /// Where the held manifests' index stands: while it stands there it holds the same.
    pub fn held_position(&self) -> (u64, u64) {
        self.held.lock().position()
    }

    /// Each held manifest with the objects held for it, for the range provider's inventory.
    pub fn held_entries(&self) -> Vec<(ObjectDigest, Vec<ObjectDigest>)> {
        let held = self.held.lock();
        held.manifests()
            .filter_map(|manifest| {
                let entry = held.entry(manifest)?;
                Some((*manifest, entry.objects.iter().copied().collect()))
            })
            .collect()
    }
}

fn path_of(bytes: Vec<u8>) -> std::path::PathBuf {
    use std::os::unix::ffi::OsStringExt;
    std::path::PathBuf::from(std::ffi::OsString::from_vec(bytes))
}

#[cfg(test)]
#[path = "service.test.rs"]
mod tests;
