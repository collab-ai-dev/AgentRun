//! Fills: a job's objects read one at a time, in the Fill class, with 8 extents of 4 MiB in
//! flight, into one directory of the hydration store (or the publication store).
//!
//! - **Placement**: the directory that holds the object already; in a store of one directory,
//!   that directory; otherwise the first by name whose filesystem, as the last measurement says,
//!   stays at or below `capacity.disk.refuse_above` with it, and where none has room the first
//!   anyway (whether to fill is the control process's call). Only a store of no directory
//!   refuses.
//! - **A pass**: the staging name is held under an exclusive lock, which is the cross-process
//!   "busy" answer, and a busy pass fetches nothing. An interrupted assembly resumes from its
//!   whole chunks (in digest mode its prefix is hashed again). A digest mismatch discards the
//!   file and withdraws its chunks. A publish is tried 4 times.
//! - **Settling**: a pass that holds its staging name, and a warm, first wait for the restores
//!   still settling the object (a memory device's prefault, an image device's playback), at
//!   most 60 s or until the job is cancelled, so the fill finds their bytes in the sparse cache.
//! - **The whole entry**: a pass first gathers into the object's sparse-cache entry the chunks
//!   it lacks (8 extents in flight, in the Fill class), then copies the entry whole in the kernel
//!   on a blocking thread, each chunk of the copy checked against its record unless the object's
//!   format checks itself. A chunk that fails is cleared and the object read extent by extent
//!   from its start, fetching it again; an entry that cannot be made whole (a cache with no
//!   room) is read extent by extent too. What the node holds of an extent is copied on a
//!   blocking thread into a buffer the pass takes again for a later extent.
//! - Each 16 KiB chunk read back from the sparse cache is checked against its CRC32C by the
//!   broker; the whole object against its digest only where `hydration.verify_digest` is set
//!   (off by default), computed on the write's blocking thread.
//! - Each object is reported filled, held, warmed, busy or failed; a hot job's plan is warmed
//!   after them (`hot`).
//! - A fill into the publication store refuses memory jobs, hot ranges and partial objects, and
//!   cancels when its last caller leaves.

use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::ObjectDigest;
use agentrun_remote_reads::{
    BrokerConfig, BrokerKind, BrokerSettings, CHUNK, ChunkStore, Engine, ObjectRef, PeerSources,
    RangeBroker, ReadKind, ReadTerms, RemoteSource, RequestClass, SETTLE_WAIT_LIMIT, WholeCopy,
};
use parking_lot::Mutex;
use sha2::{Digest, Sha256};
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

use crate::checked::check_copy;
use crate::error::{RemoteError, Result};
use crate::metrics::METRICS;
use crate::records::RecordVersion;
use crate::records::jobs::{
    Fate, HotOutcome, HotRange, HydrationJob, HydratorOutcome, JobKind, ObjectFate, valid_key,
};

/// Extents in flight for one object.
pub const EXTENTS_IN_FLIGHT: usize = 8;
/// The bytes of one extent.
pub const EXTENT_BYTES: u64 = 4 << 20;
/// Times a publish is tried.
pub const PUBLISH_ATTEMPTS: u32 = 4;
/// Waits, before a fill fetches anything, for the restores still settling `object` (a memory
/// device's prefault, an image device's playback) to let it go, at most
/// [`SETTLE_WAIT_LIMIT`]: what they fetched the fill then finds in the sparse cache. Answers
/// false where the fill was cancelled meanwhile.
async fn settle(broker: &RangeBroker, object: &ObjectName, stop: &CancellationToken) -> bool {
    let settling = broker.engine().settling();
    if !settling.is_held(object) {
        return true;
    }
    let began = std::time::Instant::now();
    tokio::select! {
        settled = settling.settled(object, SETTLE_WAIT_LIMIT) => {
            tracing::debug!(
                %object,
                settled,
                waited_ms = u64::try_from(began.elapsed().as_millis()).unwrap_or(u64::MAX),
                "a fill waited for the restores settling its object"
            );
            true
        }
        () = stop.cancelled() => false,
    }
}

/// The staging directory inside a store directory.
pub const STAGING_DIR: &str = ".staging";

/// Which store a fill fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FillTarget {
    Hydration,
    Publication,
}

/// The directories of one store, ranked by name, and the last measurement of each one's
/// filesystem.
#[derive(Debug)]
pub struct StoreDirs {
    dirs: Vec<PathBuf>,
    refuse_above_percent: u64,
    measured: Mutex<HashMap<PathBuf, (u64, u64)>>,
}

impl StoreDirs {
    /// A store over `dirs`, refusing room past `refuse_above_percent` used.
    pub fn new(mut dirs: Vec<PathBuf>, refuse_above_percent: u64) -> Self {
        dirs.sort();
        dirs.dedup();
        StoreDirs {
            dirs,
            refuse_above_percent,
            measured: Mutex::new(HashMap::new()),
        }
    }

    /// The directories, ranked.
    pub fn dirs(&self) -> &[PathBuf] {
        &self.dirs
    }

    /// Records a measurement: `used` of `total` bytes of `dir`'s filesystem.
    pub fn note(&self, dir: &Path, used: u64, total: u64) {
        self.measured
            .lock()
            .insert(dir.to_path_buf(), (used, total));
    }

    /// Measures every directory's filesystem now. Blocking.
    pub fn measure(&self) {
        for dir in &self.dirs {
            if let Ok(stat) = rustix::fs::statvfs(dir) {
                let total = stat.f_blocks.saturating_mul(stat.f_frsize);
                let free = stat.f_bavail.saturating_mul(stat.f_frsize);
                self.note(dir, total.saturating_sub(free), total);
            }
        }
    }

    /// The directory that holds `name` whole at `size`, if one does.
    pub fn holder(&self, name: &ObjectName, size: u64) -> Option<PathBuf> {
        self.dirs.iter().find_map(|dir| {
            let path = dir.join(name.to_string());
            std::fs::metadata(&path)
                .ok()
                .filter(|m| m.is_file() && m.len() == size)
                .map(|_| dir.clone())
        })
    }

    /// The directory a new object of `size` bytes goes to: in a store of one directory, that
    /// one, measuring nothing; otherwise the first whose filesystem stays at or below the bound
    /// with it (one not measured has no room), and the first anyway where none has room.
    pub fn place(&self, size: u64) -> Option<PathBuf> {
        match self.dirs.as_slice() {
            [] => None,
            [only] => Some(only.clone()),
            [first, ..] => {
                let measured = self.measured.lock();
                let fits = self.dirs.iter().find(|dir| {
                    measured.get(*dir).is_some_and(|(used, total)| {
                        *total > 0
                            && used.saturating_add(size).saturating_mul(100)
                                <= total.saturating_mul(self.refuse_above_percent)
                    })
                });
                Some(fits.unwrap_or(first).clone())
            }
        }
    }
}

/// What fills read with.
#[derive(Debug, Clone)]
pub struct FillSources {
    /// The engine every broker draws from.
    pub engine: Arc<Engine>,
    /// The sparse cache.
    pub cache: Option<Arc<dyn ChunkStore>>,
    /// The admitted remote sources, an origin first.
    pub sources: Vec<Arc<dyn RemoteSource>>,
    /// The peers, if dynamic peers are on.
    pub peers: Option<Arc<dyn PeerSources>>,
}

/// The waits before each try to remove the sparse copy of a filled object. The first is longer
/// than a backing remembers that the store lacks an object ([`agentrun_remote_reads::ABSENT_MEMORY`]):
/// a guest's read in between would find neither copy and ask the origin.
const SUPERSEDED_AFTER: [std::time::Duration; 3] = [
    std::time::Duration::from_secs(2),
    std::time::Duration::from_secs(10),
    std::time::Duration::from_secs(60),
];

/// How fills behave.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FillSettings {
    /// Check each whole object against its digest.
    pub verify_digest: bool,
    /// How every fill's broker reads (`remote_read`).
    pub reads: ReadTerms,
}

struct Running {
    cancel: CancellationToken,
    done: watch::Receiver<Option<HydratorOutcome>>,
    callers: Arc<std::sync::atomic::AtomicUsize>,
}

/// The fills of one process.
pub struct Fills {
    hydration: Arc<StoreDirs>,
    publication: Option<Arc<StoreDirs>>,
    sources: FillSources,
    settings: FillSettings,
    runtime: Handle,
    running: Mutex<HashMap<(FillTarget, String), Running>>,
    /// The client a fill reads the holders discovery names through, once the process has one.
    peers: std::sync::OnceLock<Arc<crate::peer::PeerClient>>,
}

impl std::fmt::Debug for Fills {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fills")
            .field("hydration", &self.hydration.dirs())
            .field("running", &self.running.lock().len())
            .finish_non_exhaustive()
    }
}

/// A caller of a fill: its leaving cancels a publication-store fill no caller waits for.
struct Caller {
    callers: Arc<std::sync::atomic::AtomicUsize>,
    cancel: CancellationToken,
    target: FillTarget,
}

impl Drop for Caller {
    fn drop(&mut self) {
        let left = self
            .callers
            .fetch_sub(1, std::sync::atomic::Ordering::AcqRel)
            == 1;
        if left && self.target == FillTarget::Publication {
            self.cancel.cancel();
        }
    }
}

impl Fills {
    /// Fills into `hydration` (and `publication` where the node keeps one) from `sources`.
    pub fn new(
        hydration: Arc<StoreDirs>,
        publication: Option<Arc<StoreDirs>>,
        sources: FillSources,
        settings: FillSettings,
        runtime: Handle,
    ) -> Arc<Self> {
        Arc::new(Fills {
            hydration,
            publication,
            sources,
            settings,
            runtime,
            running: Mutex::new(HashMap::new()),
            peers: std::sync::OnceLock::new(),
        })
    }

    /// Reads the holders discovery names through `client`, after the stores and before the
    /// origins: a fill's first read of a manifest no peer is known to hold becomes an interest.
    /// Set once; a second client is ignored.
    pub fn set_peers(&self, client: Arc<crate::peer::PeerClient>) {
        let _ = self.peers.set(client);
    }

    /// A broker of `class` reading for `tenant` and `artifact` the objects of the
    /// manifest `source`, through the holders discovery names for it where the process reads
    /// peers.
    pub fn broker_for(
        &self,
        class: RequestClass,
        source: &str,
        tenant: Option<agentrun_identity::TenantId>,
        artifact: Option<agentrun_identity::ArtifactId>,
    ) -> Result<RangeBroker> {
        let holder_source = agentrun_identity::ContentDigest::parse(source)
            .ok()
            .map(|digest| ObjectDigest::from_bytes(*digest.as_bytes()));
        let peers: Option<Arc<dyn agentrun_remote_reads::PeerSources>> =
            match (self.peers.get(), holder_source) {
                (Some(client), Some(digest)) => Some(Arc::new(crate::peer::client::PeerSet::new(
                    Arc::clone(client),
                    crate::peer::client::ReadContext {
                        artifact_id: artifact.map(|a| a.to_string()).unwrap_or_default(),
                        manifest_digest: *digest.as_bytes(),
                        blob: String::new(),
                        tenant: tenant.map(|tenant| tenant.to_string()).unwrap_or_default(),
                    },
                ))),
                _ => self.sources.peers.clone(),
            };
        let settings = BrokerSettings {
            kind: BrokerKind::Fill,
            background_class: class,
            readahead: false,
            holder_source,
            tenant,
            artifact,
            ..BrokerSettings::under(&self.settings.reads)
        };
        RangeBroker::new(
            Arc::clone(&self.sources.engine),
            BrokerConfig {
                settings,
                complete: Vec::new(),
                cache: self.sources.cache.clone(),
                sources: self.sources.sources.clone(),
                peers,
            },
            self.runtime.clone(),
        )
        .map_err(|source| RemoteError::Read {
            source,
            location: snafu::location!(),
        })
    }

    /// The hydration store.
    pub fn hydration(&self) -> &Arc<StoreDirs> {
        &self.hydration
    }

    /// A broker of `class` over the process's sources.
    pub fn broker(&self, class: RequestClass) -> Result<RangeBroker> {
        let settings = BrokerSettings {
            kind: BrokerKind::Fill,
            background_class: class,
            readahead: false,
            ..BrokerSettings::under(&self.settings.reads)
        };
        RangeBroker::new(
            Arc::clone(&self.sources.engine),
            BrokerConfig {
                settings,
                complete: Vec::new(),
                cache: self.sources.cache.clone(),
                sources: self.sources.sources.clone(),
                peers: self.sources.peers.clone(),
            },
            self.runtime.clone(),
        )
        .map_err(|source| RemoteError::Read {
            source,
            location: snafu::location!(),
        })
    }

    /// Fills `job` into `target`, or waits for the fill of its key already running.
    pub async fn fill(
        self: &Arc<Self>,
        job: HydrationJob,
        target: FillTarget,
    ) -> Result<HydratorOutcome> {
        if !valid_key(&job.key) {
            return Err(RemoteError::refused(
                format!("a fill key {:?} is not valid", job.key),
                false,
            ));
        }
        if target == FillTarget::Publication {
            if job.kind != JobKind::Rootfs || job.hot.is_some() {
                return Err(RemoteError::refused(
                    "a fill into the publication store takes complete disk objects only",
                    false,
                ));
            }
            if job.objects.iter().any(|o| !o.extents.is_empty()) {
                return Err(RemoteError::refused(
                    "a fill into the publication store takes no partial object",
                    false,
                ));
            }
            if self.publication.is_none() {
                return Err(RemoteError::refused(
                    "this node keeps no publication store",
                    false,
                ));
            }
        }
        let key = (target, job.key.clone());
        let (mut done, caller) = {
            let mut running = self.running.lock();
            match running.get(&key) {
                Some(run) => {
                    run.callers
                        .fetch_add(1, std::sync::atomic::Ordering::AcqRel);
                    (
                        run.done.clone(),
                        Caller {
                            callers: Arc::clone(&run.callers),
                            cancel: run.cancel.clone(),
                            target,
                        },
                    )
                }
                None => {
                    let cancel = CancellationToken::new();
                    let (sender, receiver) = watch::channel(None);
                    let callers = Arc::new(std::sync::atomic::AtomicUsize::new(1));
                    running.insert(
                        key.clone(),
                        Running {
                            cancel: cancel.clone(),
                            done: receiver.clone(),
                            callers: Arc::clone(&callers),
                        },
                    );
                    let this = Arc::clone(self);
                    let stop = cancel.clone();
                    let run_key = key.clone();
                    tokio::spawn(async move {
                        let outcome = this.run(&job, target, &stop).await;
                        // The run is over before its outcome is out: a request of its key from
                        // here on runs again, and every caller that joined it gets this outcome.
                        this.running.lock().remove(&run_key);
                        sender.send_replace(Some(outcome));
                    });
                    (
                        receiver,
                        Caller {
                            callers,
                            cancel,
                            target,
                        },
                    )
                }
            }
        };
        let outcome = loop {
            if let Some(outcome) = done.borrow_and_update().clone() {
                break Ok(outcome);
            }
            if done.changed().await.is_err() {
                break Err(RemoteError::refused(
                    "the fill ended without an outcome",
                    true,
                ));
            }
        };
        drop(caller);
        outcome
    }

    /// Stops the fill of `key`, if one runs; what it assembled stays.
    pub fn cancel(&self, target: FillTarget, key: &str) -> bool {
        match self.running.lock().get(&(target, key.to_string())) {
            Some(run) => {
                run.cancel.cancel();
                true
            }
            None => false,
        }
    }

    async fn run(
        self: &Arc<Self>,
        job: &HydrationJob,
        target: FillTarget,
        stop: &CancellationToken,
    ) -> HydratorOutcome {
        let store = match target {
            FillTarget::Hydration => Arc::clone(&self.hydration),
            FillTarget::Publication => match &self.publication {
                Some(store) => Arc::clone(store),
                None => Arc::clone(&self.hydration),
            },
        };
        let mut fates = Vec::with_capacity(job.objects.len());
        let class = class_of(job.kind);
        // One broker per manifest the job's objects are read under: its holders are found by it.
        let mut brokers: Vec<(String, Result<RangeBroker>)> = Vec::new();
        let tenant = Some(job.tenant_id);
        for object in &job.objects {
            let fate = if stop.is_cancelled() {
                Fate::Failed {
                    reason: "the fill was cancelled".into(),
                }
            } else {
                let at = match brokers
                    .iter()
                    .position(|(source, _)| *source == object.source)
                {
                    Some(at) => at,
                    None => {
                        let broker = self.broker_for(class, &object.source, tenant, job.artifact);
                        brokers.push((object.source.clone(), broker));
                        brokers.len() - 1
                    }
                };
                match &brokers[at].1 {
                    Ok(broker) => self.fill_object(broker, &store, object, stop).await,
                    Err(error) => Fate::Failed {
                        reason: error.to_string(),
                    },
                }
            };
            match &fate {
                Fate::Filled => METRICS.fill_objects_total.inc(),
                Fate::Failed { .. } => METRICS.fill_failures_total.inc(),
                _ => {}
            }
            fates.push(ObjectFate {
                digest: object.digest,
                fate,
            });
        }
        let broker = job.hot.as_ref().map(|hot| {
            let source = match hot {
                crate::records::jobs::HotJob::Disk { source, .. }
                | crate::records::jobs::HotJob::Memory { source, .. } => source,
            };
            self.broker_for(class, source, tenant, job.artifact)
        });
        let hot = match (&job.hot, &broker) {
            (None, _) | (_, None) => None,
            (Some(hot), Some(Ok(broker))) => {
                let outcome = crate::hot::warm(broker, hot, job.kind, stop).await;
                METRICS.fill_bytes_total.add(outcome.fetched_bytes);
                Some(outcome)
            }
            (Some(_), Some(Err(error))) => Some(HotOutcome {
                failure: Some(error.to_string()),
                ..HotOutcome::default()
            }),
        };
        HydratorOutcome {
            version: RecordVersion::CURRENT,
            objects: fates,
            hot,
        }
    }

    async fn fill_object(
        &self,
        broker: &RangeBroker,
        store: &Arc<StoreDirs>,
        object: &crate::records::jobs::JobObject,
        stop: &CancellationToken,
    ) -> Fate {
        let name = ObjectName::Content(object.digest);
        let reference = ObjectRef::new(name, object.size).with_copy(object.copy);
        if !object.extents.is_empty() {
            return self.warm(broker, &reference, object, stop).await;
        }
        if store.holder(&name, object.size).is_some() {
            return Fate::Held;
        }
        let Some(dir) = store.place(object.size) else {
            return Fate::Failed {
                reason: "the store has no directory".into(),
            };
        };
        let verify = self.settings.verify_digest;
        let staging_dir = dir.join(STAGING_DIR);
        let staging = staging_dir.join(name.to_string());
        let size = object.size;
        let claimed =
            tokio::task::spawn_blocking(move || Staging::claim(&staging, size, verify)).await;
        let mut staging = match claimed {
            Ok(Ok(Some(staging))) => staging,
            Ok(Ok(None)) => return Fate::Busy,
            Ok(Err(error)) => {
                return Fate::Failed {
                    reason: format!("cannot stage {name}: {error}"),
                };
            }
            Err(error) => {
                return Fate::Failed {
                    reason: error.to_string(),
                };
            }
        };
        if !settle(broker, &name, stop).await {
            return Fate::Failed {
                reason: "the fill was cancelled".into(),
            };
        }
        let before = broker.stats().fetched_bytes;
        // A whole copy writes bytes no record has checked yet: its mark tells a later pass that
        // the staged file is not to be resumed, where this one ends before the check.
        let marked = self.sources.cache.is_some();
        if marked && let Err(error) = staging.mark_copying() {
            return Fate::Failed {
                reason: format!("cannot stage {name}: {error}"),
            };
        }
        let whole = copy_whole(
            broker,
            self.sources.cache.as_ref(),
            &reference,
            &staging.file,
            verify,
            stop,
        )
        .await;
        if matches!(whole, Copied::Spoiled)
            && let Err(error) = staging.cut()
        {
            return Fate::Failed {
                reason: format!("cannot cut the staged {name}: {error}"),
            };
        }
        if marked && let Err(error) = staging.unmark_copying() {
            return Fate::Failed {
                reason: format!("cannot stage {name}: {error}"),
            };
        }
        match whole {
            Copied::Whole(hashed) => {
                staging.whole = size;
                staging.hasher = hashed;
            }
            copied @ (Copied::Not | Copied::Spoiled) => {
                if matches!(copied, Copied::Spoiled) {
                    staging.hasher = verify.then(Sha256::new);
                }
                let assembled = assemble(
                    broker,
                    &reference,
                    || ReadKind::Fill,
                    &staging.file,
                    staging.whole,
                    staging.hasher.as_mut(),
                    stop,
                )
                .await;
                match assembled {
                    Ok(whole) => staging.whole = whole,
                    Err(reason) => return Fate::Failed { reason },
                }
            }
        }
        // Bytes that only the object's format can find damaged are checked before the file is one
        // that every later read trusts; the digest, where it is asked for, covers them.
        if !verify
            && let Err(reason) = check_copy(broker, &reference, ReadKind::Fill, &staging.file).await
        {
            let _ = staging.cut();
            return Fate::Failed { reason };
        }
        METRICS
            .fill_bytes_total
            .add(broker.stats().fetched_bytes.saturating_sub(before));
        let target = dir.join(name.to_string());
        let digest = object.digest;
        let published = tokio::task::spawn_blocking(move || staging.publish(&target, digest)).await;
        match published {
            Ok(Ok(())) => {
                if Arc::ptr_eq(store, &self.hydration) {
                    self.supersede(name);
                }
                Fate::Filled
            }
            Ok(Err(PublishError::Digest)) => {
                let _ = broker.withdraw(&reference, 0, size).await;
                Fate::Failed {
                    reason: format!("{name} does not hash to its digest"),
                }
            }
            Ok(Err(PublishError::Io(error))) => Fate::Failed {
                reason: format!("cannot publish {name}: {error}"),
            },
            Err(error) => Fate::Failed {
                reason: error.to_string(),
            },
        }
    }

    /// Lets the sparse cache's copy of `name` go, which the hydration store now keeps whole: a
    /// node that fills every chain it runs would hold each object twice. Every backing asks the
    /// store before the cache, and has seen the object there by [`SUPERSEDED_AFTER`].
    fn supersede(&self, name: ObjectName) {
        let Some(cache) = self.sources.cache.clone() else {
            return;
        };
        self.runtime.spawn(async move {
            for wait in SUPERSEDED_AFTER {
                tokio::time::sleep(wait).await;
                let cache = Arc::clone(&cache);
                let gone = tokio::task::spawn_blocking(move || cache.supersede(&name)).await;
                match gone {
                    Ok(Ok(false)) => {}
                    Ok(Ok(true)) | Err(_) => return,
                    Ok(Err(error)) => {
                        tracing::warn!(object = %name, %error, "the sparse copy of a filled object was not removed");
                        return;
                    }
                }
            }
            // Another process reads it: the disk guard takes it as the oldest.
        });
    }

    async fn warm(
        &self,
        broker: &RangeBroker,
        reference: &ObjectRef,
        object: &crate::records::jobs::JobObject,
        stop: &CancellationToken,
    ) -> Fate {
        if !settle(broker, &reference.name, stop).await {
            return Fate::Failed {
                reason: "the fill was cancelled".into(),
            };
        }
        let before = broker.stats().fetched_bytes;
        let pieces: Vec<crate::hot::Piece> = object
            .extents
            .iter()
            .map(|extent| {
                let end = extent.offset.saturating_add(extent.length);
                (*reference, extent.offset..end)
            })
            .collect();
        let requests = crate::hot::requests(&pieces);
        if let (_, Some(reason)) = crate::hot::warm_all(broker, requests, stop).await {
            return Fate::Failed { reason };
        }
        Fate::Warmed {
            fetched_bytes: broker.stats().fetched_bytes.saturating_sub(before),
        }
    }

    /// Withdraws `ranges` a hot fill brought into the sparse cache: answers the chunks
    /// withdrawn and the bytes handed back.
    pub async fn forget(&self, ranges: &[HotRange]) -> Result<(u64, u64)> {
        let broker = self.broker(RequestClass::DiskFill)?;
        let mut chunks = 0;
        let mut bytes = 0;
        for range in ranges {
            let reference = ObjectRef::new(ObjectName::Content(range.digest), range.size);
            for extent in &range.extents {
                let span = reference.chunk_span(extent.offset, extent.length);
                let (_, length) = reference.byte_span(&span);
                broker
                    .withdraw(&reference, extent.offset, extent.length)
                    .await
                    .map_err(|source| RemoteError::Read {
                        source,
                        location: snafu::location!(),
                    })?;
                chunks += span.end - span.start;
                bytes += length;
            }
        }
        Ok((chunks, bytes))
    }
}

/// The class of a job's requests: a guest on a memory device waits for its memory chain, so its
/// fills go before those of disks and images.
fn class_of(kind: JobKind) -> RequestClass {
    match kind {
        JobKind::Memory => RequestClass::MemoryFill,
        _ => RequestClass::DiskFill,
    }
}

/// A staged object: its file, under an exclusive lock, and how much of it is whole.
struct Staging {
    file: File,
    path: PathBuf,
    size: u64,
    whole: u64,
    hasher: Option<Sha256>,
}

enum PublishError {
    Digest,
    Io(io::Error),
}

/// The mark beside a staged file that a whole copy into it began and was not checked.
fn copying_mark(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".copying");
    PathBuf::from(name)
}

impl Staging {
    /// Claims `path` for an object of `size` bytes; `None` where another pass holds it. An
    /// interrupted assembly resumes from its whole chunks; a whole copy that was not checked
    /// leaves nothing to resume, its file cut to nothing.
    fn claim(path: &Path, size: u64, verify: bool) -> io::Result<Option<Staging>> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        match rustix::fs::flock(&file, rustix::fs::FlockOperation::NonBlockingLockExclusive) {
            Ok(()) => {}
            Err(rustix::io::Errno::WOULDBLOCK) => return Ok(None),
            Err(error) => return Err(error.into()),
        }
        let copying = copying_mark(path);
        let unchecked = copying.exists();
        let held = file.metadata()?.len();
        let whole = if unchecked {
            0
        } else if held == size {
            size
        } else {
            (held.min(size) / CHUNK) * CHUNK
        };
        if held != whole {
            file.set_len(whole)?;
        }
        if unchecked {
            std::fs::remove_file(&copying)?;
        }
        let mut staging = Staging {
            file,
            path: path.to_path_buf(),
            size,
            whole,
            hasher: verify.then(Sha256::new),
        };
        if verify && whole > 0 {
            staging.rehash()?;
        }
        METRICS.fill_resumed_bytes_total.add(whole);
        Ok(Some(staging))
    }

    /// Marks the staged file as one a whole copy writes into, before the copy.
    fn mark_copying(&self) -> io::Result<()> {
        File::create(copying_mark(&self.path)).map(drop)
    }

    /// Removes the mark once the copy is checked, cut or never made.
    fn unmark_copying(&self) -> io::Result<()> {
        match std::fs::remove_file(copying_mark(&self.path)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Cuts the staged file to nothing: what a copy that failed its check wrote is trusted by no
    /// pass, this one's assembly or a later one's.
    fn cut(&mut self) -> io::Result<()> {
        self.file.set_len(0)?;
        self.whole = 0;
        Ok(())
    }

    fn rehash(&mut self) -> io::Result<()> {
        let Some(hasher) = self.hasher.as_mut() else {
            return Ok(());
        };
        let mut file = &self.file;
        file.seek(SeekFrom::Start(0))?;
        let mut left = self.whole;
        let mut buf = vec![0u8; 1 << 20];
        while left > 0 {
            let want = left.min(buf.len() as u64) as usize;
            file.read_exact(&mut buf[..want])?;
            hasher.update(&buf[..want]);
            left -= want as u64;
        }
        Ok(())
    }

    fn publish(self, target: &Path, digest: ObjectDigest) -> Result<(), PublishError> {
        if self.whole != self.size {
            return Err(PublishError::Io(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the staged object is not whole",
            )));
        }
        if let Some(hasher) = self.hasher {
            let hashed: [u8; 32] = hasher.finalize().into();
            if hashed != *digest.as_bytes() {
                let _ = std::fs::remove_file(&self.path);
                return Err(PublishError::Digest);
            }
        }
        let mut attempt = 0;
        loop {
            attempt += 1;
            match std::fs::rename(&self.path, target) {
                Ok(()) => return Ok(()),
                Err(error) if attempt < PUBLISH_ATTEMPTS => {
                    tracing::debug!(%error, attempt, "a fill's publish is tried again");
                    std::thread::sleep(Duration::from_millis(10 * u64::from(attempt)));
                }
                Err(error) => return Err(PublishError::Io(error)),
            }
        }
    }
}

/// Reads `object` from byte `from` to its end through `broker`, 8 extents in flight, each as
/// `kind` says when it is asked for, writing each into `file` in order (and into `hasher` where
/// given); answers the bytes whole.
pub(crate) async fn assemble(
    broker: &RangeBroker,
    object: &ObjectRef,
    kind: impl Fn() -> ReadKind,
    file: &File,
    from: u64,
    mut hasher: Option<&mut Sha256>,
    stop: &CancellationToken,
) -> std::result::Result<u64, String> {
    let size = object.size;
    let mut next = from;
    let mut whole = from;
    let target = Arc::new(file.try_clone().map_err(|e| e.to_string())?);
    let mut reads = tokio::task::JoinSet::new();
    let mut landed: std::collections::BTreeMap<u64, Vec<u8>> = std::collections::BTreeMap::new();
    // Each extent's buffer is taken again for a later one: none is zeroed afresh.
    let mut spare: Vec<Vec<u8>> = Vec::with_capacity(EXTENTS_IN_FLIGHT);
    loop {
        while reads.len() < EXTENTS_IN_FLIGHT && next < size {
            let offset = next;
            let len = (size - offset).min(EXTENT_BYTES);
            next += len;
            let broker = broker.clone();
            let object = *object;
            let kind = kind();
            let mut buf = spare.pop().unwrap_or_default();
            buf.resize(len as usize, 0);
            reads.spawn(async move {
                // What the node holds is read here without waiting; a local read that may wait
                // runs on a blocking thread under a waiting-read permit; the rest is fetched.
                broker
                    .read(&object, offset, &mut buf, kind)
                    .await
                    .map(|()| (offset, buf))
                    .map_err(|e| e.to_string())
            });
        }
        let Some(joined) = (tokio::select! {
            joined = reads.join_next() => joined,
            () = stop.cancelled() => return Err("the read was cancelled".into()),
        }) else {
            break;
        };
        let (offset, buf) = joined.map_err(|e| e.to_string())??;
        landed.insert(offset, buf);
        while let Some(buf) = landed.remove(&whole) {
            let at = whole;
            let target = Arc::clone(&target);
            // The digest, where one is asked for, is computed on the write's blocking thread.
            let mut owned = hasher.as_deref_mut().map(std::mem::take);
            let (buf, owned) = tokio::task::spawn_blocking(move || {
                target.write_all_at(&buf, at)?;
                if let Some(hasher) = owned.as_mut() {
                    hasher.update(&buf);
                }
                Ok::<_, io::Error>((buf, owned))
            })
            .await
            .map_err(|e| e.to_string())?
            .map_err(|e| e.to_string())?;
            if let (Some(hasher), Some(owned)) = (hasher.as_deref_mut(), owned) {
                *hasher = owned;
            }
            whole += buf.len() as u64;
            spare.push(buf);
        }
    }
    if whole != size {
        return Err(format!(
            "{whole} of {size} bytes of {} were assembled",
            object.name
        ));
    }
    Ok(whole)
}

/// How a fill's copy of a whole cache entry ended.
enum Copied {
    /// The staged file is the whole object, hashed where a digest is asked for.
    Whole(Option<Sha256>),
    /// Nothing was copied: the fill reads the object extent by extent.
    Not,
    /// Bytes were copied that cannot be trusted: the fill reads the object from its start.
    Spoiled,
}

/// Gathers the chunks `object`'s cache entry lacks into it, then copies the entry whole into
/// `file` in the kernel, on a blocking thread, each chunk of the copy checked against its record
/// unless the object's format checks itself. A chunk that fails is cleared, so the reading
/// extent by extent that follows fetches it again; an entry that cannot be made whole (a cache
/// with no room) is read extent by extent too.
async fn copy_whole(
    broker: &RangeBroker,
    cache: Option<&Arc<dyn ChunkStore>>,
    object: &ObjectRef,
    file: &File,
    verify: bool,
    stop: &CancellationToken,
) -> Copied {
    let Some(cache) = cache else {
        return Copied::Not;
    };
    let mut warms = tokio::task::JoinSet::new();
    let mut next = 0u64;
    loop {
        while warms.len() < EXTENTS_IN_FLIGHT && next < object.size {
            let (broker, object, offset) = (broker.clone(), *object, next);
            let len = (object.size - offset).min(EXTENT_BYTES);
            next += len;
            warms.spawn(async move {
                broker
                    .warm_as(&object, offset, len, ReadKind::Fill)
                    .await
                    .is_ok()
            });
        }
        let joined = tokio::select! {
            joined = warms.join_next() => joined,
            () = stop.cancelled() => return Copied::Not,
        };
        match joined {
            None => break,
            Some(Ok(true)) => {}
            Some(_) => return Copied::Not,
        }
    }
    let (cache, reference) = (Arc::clone(cache), *object);
    let Ok(target) = file.try_clone() else {
        return Copied::Not;
    };
    let copied = tokio::task::spawn_blocking(move || {
        let copy = cache.copy_whole(&reference, &target)?;
        let hashed = if verify && copy == WholeCopy::Copied {
            Some(hash_file(&target, reference.size)?)
        } else {
            None
        };
        Ok::<_, io::Error>((copy, hashed))
    })
    .await;
    match copied {
        Ok(Ok((WholeCopy::Copied, hashed))) => {
            broker.count_whole_copy(object.chunks(), 0);
            Copied::Whole(hashed)
        }
        Ok(Ok((WholeCopy::Failed { chunks }, _))) => {
            // Every corrupt chunk is counted and withdrawn at once, run by run, so the reading
            // extent by extent that follows fetches them all again.
            broker.count_whole_copy(0, chunks.len() as u64);
            for run in chunk_runs(&chunks) {
                let _ = broker
                    .withdraw(
                        object,
                        run.start.saturating_mul(CHUNK),
                        (run.end - run.start).saturating_mul(CHUNK),
                    )
                    .await;
            }
            Copied::Spoiled
        }
        Ok(Ok((WholeCopy::NotWhole, _))) => Copied::Not,
        Ok(Err(_)) | Err(_) => Copied::Spoiled,
    }
}

/// Sorted chunk indexes joined into runs of neighbours.
fn chunk_runs(chunks: &[u64]) -> Vec<Range<u64>> {
    let mut runs: Vec<Range<u64>> = Vec::new();
    for &chunk in chunks {
        match runs.last_mut() {
            Some(run) if run.end == chunk => run.end = chunk + 1,
            _ => runs.push(chunk..chunk + 1),
        }
    }
    runs
}

/// The digest of `size` bytes of `file` from its start.
fn hash_file(file: &File, size: u64) -> io::Result<Sha256> {
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut at = 0u64;
    while at < size {
        let want = (size - at).min(buf.len() as u64) as usize;
        let piece = buf.get_mut(..want).unwrap_or_default();
        file.read_exact_at(piece, at)?;
        hasher.update(&*piece);
        at += want as u64;
    }
    Ok(hasher)
}

#[cfg(test)]
#[path = "fill.test.rs"]
mod tests;
