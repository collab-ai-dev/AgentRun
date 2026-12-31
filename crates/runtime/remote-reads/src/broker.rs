//! The range broker: how a node reads bytes it does not hold.
//!
//! A read answers from the first class that holds its bytes:
//!
//! 1. A complete local object: one read of the extent; no chunk, flight or cache write.
//! 2. The sparse cache: one read of the records and one per run of present chunks, each chunk
//!    checked against its CRC32C; a chunk that fails is cleared and fetched again alone.
//! 3. A flight already fetching the chunks, of this broker or of another one of the engine: the
//!    read joins it.
//! 4. A new flight it claims, which a fetch task fills from the plan's remote sources.
//!
//! A read takes the object's count of released flights before it looks in the cache; when one that
//! met its run left before it claims the run, it looks again before it fetches, so a chunk in
//! flight or in the cache is never fetched twice unless a reader withdrew it.
//!
//! A read depends on its own broker's sources alone: where a flight of another broker fails, the
//! read looks again and claims what it still lacks, and a guest takes over from one that is
//! silent.
//!
//! No async worker waits on the disk. A read answers what is held where it runs, without waiting;
//! the local read that may wait runs on a blocking thread of the broker's runtime under one of the
//! process's waiting-read permits, and past them it queues as a task holding no thread. A warm
//! answers from what the process knows without waiting, and otherwise waits for the one look for
//! its object, which runs under a look permit of its own.

use std::fmt;
use std::io;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use agentrun_artifact_format::{ChunkRecord, ObjectName};
use agentrun_layer_codec::Encoded;
use ahash::AHashMap;
use tokio::runtime::{Handle, RuntimeFlavor};
use tokio::sync::Notify;
use tokio::sync::futures::Notified;
use tokio::time::Instant;

use crate::cache::ChunkStore;
use crate::contents::{ObjectEntry, Trigger};
use crate::delivered::{self, Delivered};
use crate::discovery::Holder;
use crate::engine::Engine;
use crate::error::{
    ConfigSnafu, DeadlineExceededSnafu, OnRuntimeThreadSnafu, Result, RuntimeGoneSnafu,
    UnavailableSnafu,
};
use crate::fetch::{self, FetchJob};
use crate::flight::{Flight, FlightEnd, Reading};
use crate::local::CompleteObjects;
use crate::metrics::{EngineMetrics, METRICS, Read, ReadsKind};
use crate::object::{BrokerKind, CHUNK, ObjectRef, ReadKind};
use crate::provider::{ProviderChoice, ProviderRecord};
use crate::scheduler::RequestClass;
use crate::source::RemoteSource;
use crate::stream::WindowRules;

/// Reads a withdrawn span is looked at again before the read gives up.
const MAX_LOOKS: usize = 64;
/// Looks again a fill's warm makes where a run it waited for was not written to the cache.
const UNSTORED_LOOKS: usize = 2;

/// What the node file says of every broker of a process (`remote_read`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadTerms {
    /// Whether a silent guest read with one origin hedges (`remote_read.hedge.enabled`).
    pub hedge: bool,
    /// Whether background reads of an object a peer holds lead with the peer
    /// (`remote_read.background_peer_first`).
    pub background_peer_first: bool,
    /// The longest stream window (`remote_read.stream.max_window_bytes`).
    pub max_window_bytes: u64,
    /// Whether a doubled window asks the window after it (`remote_read.stream.readahead`).
    pub readahead: bool,
    /// The share of a doubled window that arrives before the window after it is asked; 0 at once
    /// (`remote_read.stream.readahead_percent`).
    pub readahead_percent: u8,
    /// A guest's read deadline (`remote_read.guest_read_deadline_secs`).
    pub guest_deadline: Duration,
}

impl Default for ReadTerms {
    fn default() -> Self {
        ReadTerms {
            hedge: true,
            background_peer_first: false,
            max_window_bytes: 4 << 20,
            readahead: true,
            readahead_percent: 0,
            guest_deadline: Duration::from_secs(30),
        }
    }
}

/// A broker's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BrokerSettings {
    /// What the broker serves: only a disk's broker widens.
    pub kind: BrokerKind,
    /// The first window a foreground miss widens to.
    pub first_window_bytes: u64,
    /// The longest stream window (`remote_read.stream.max_window_bytes`).
    pub max_window_bytes: u64,
    /// Sequential streams kept per object.
    pub streams: usize,
    /// Chunks past a stream's end a miss may land and still continue it.
    pub stream_slack_chunks: u64,
    /// Whether a doubled window asks the window after it.
    pub readahead: bool,
    /// The share of a doubled window that arrives before the window after it is asked; 0 at once.
    pub readahead_percent: u8,
    /// A guest's read deadline.
    pub guest_deadline: Duration,
    /// A background read's deadline.
    pub background_deadline: Duration,
    /// The longest attempt.
    pub attempt_timeout: Duration,
    /// The longest request.
    pub max_request_bytes: u64,
    /// Whether a silent guest read with one origin hedges.
    pub hedge: bool,
    /// Requests an origin must have answered before it hedges.
    pub hedge_min_requests: u64,
    /// Whether background reads of an object a peer holds lead with the peer.
    pub background_peer_first: bool,
    /// The backoff between passes: the first and the longest.
    pub first_backoff: Duration,
    pub max_backoff: Duration,
    /// The class of this broker's background requests.
    pub background_class: RequestClass,
    /// How long past its deadline a read waits for a fetch's reason.
    pub late_grace: Duration,
    /// The digest every object of the broker's chain is found by among holders (the manifest
    /// or chain document a restore's seed names); none finds each object by its own digest.
    pub holder_source: Option<agentrun_identity::ObjectDigest>,
    /// The tenant the broker's reads are for, where known: an interest it notes names it.
    pub tenant: Option<agentrun_identity::TenantId>,
    /// The artifact the broker's reads are for, where known: an interest it notes names it.
    pub artifact: Option<agentrun_identity::ArtifactId>,
}

impl Default for BrokerSettings {
    fn default() -> Self {
        BrokerSettings::under(&ReadTerms::default())
    }
}

impl BrokerSettings {
    /// The settings of a disk's broker under the node file's `terms`.
    pub fn under(terms: &ReadTerms) -> Self {
        BrokerSettings {
            holder_source: None,
            tenant: None,
            artifact: None,
            kind: BrokerKind::Disk,
            first_window_bytes: 256 << 10,
            max_window_bytes: terms.max_window_bytes,
            streams: 8,
            stream_slack_chunks: 4,
            readahead: terms.readahead,
            readahead_percent: terms.readahead_percent,
            guest_deadline: terms.guest_deadline,
            background_deadline: Duration::from_secs(120),
            attempt_timeout: Duration::from_secs(5),
            max_request_bytes: 4 << 20,
            hedge: terms.hedge,
            hedge_min_requests: 64,
            background_peer_first: terms.background_peer_first,
            first_backoff: Duration::from_millis(10),
            max_backoff: Duration::from_secs(1),
            background_class: RequestClass::Startup,
            late_grace: Duration::from_millis(250),
        }
    }

    /// Checks the settings' rules.
    pub fn validate(&self) -> Result<()> {
        let chunk_multiple = |v: u64| v > 0 && v.is_multiple_of(CHUNK);
        if self.kind.widens()
            && !(chunk_multiple(self.max_window_bytes)
                && (256 << 10..=4 << 20).contains(&self.max_window_bytes))
        {
            return ConfigSnafu {
                reason: "the longest stream window is a chunk multiple from 256 KiB to 4 MiB",
            }
            .fail();
        }
        if self.kind.widens() && !chunk_multiple(self.first_window_bytes) {
            return ConfigSnafu {
                reason: "the first window is a chunk multiple",
            }
            .fail();
        }
        if !chunk_multiple(self.max_request_bytes) {
            return ConfigSnafu {
                reason: "the longest request is a chunk multiple",
            }
            .fail();
        }
        if self.guest_deadline.is_zero() {
            return ConfigSnafu {
                reason: "a guest's read deadline of 0 is refused",
            }
            .fail();
        }
        if self.readahead_percent > 100 {
            return ConfigSnafu {
                reason: "readahead_percent is above 100",
            }
            .fail();
        }
        if self.background_class == RequestClass::Demand {
            return ConfigSnafu {
                reason: "background requests are not demand",
            }
            .fail();
        }
        Ok(())
    }

    /// How long a read of `kind` waits: its fetch's deadline, and the time its reason may take.
    pub(crate) fn waits(&self, kind: ReadKind) -> Duration {
        let deadline = if kind.is_guest() {
            self.guest_deadline
        } else {
            self.background_deadline
        };
        deadline + self.late_grace
    }

    fn rules(&self) -> WindowRules {
        WindowRules {
            first: self.first_window_bytes / CHUNK,
            max: self.max_window_bytes / CHUNK,
            streams: self.streams,
            slack: self.stream_slack_chunks,
        }
    }
}

/// Turns a holder the discovery data names into a source the broker can ask.
pub trait PeerSources: Send + Sync + fmt::Debug {
    /// The source that reads from `holder`, if the node can reach it.
    fn source(&self, holder: &Holder) -> Option<Arc<dyn RemoteSource>>;
}

/// What a broker reads from.
#[derive(Debug)]
pub struct BrokerConfig {
    pub settings: BrokerSettings,
    /// Directories of complete objects, asked first, in order.
    pub complete: Vec<Arc<dyn CompleteObjects>>,
    /// The sparse cache, if the node keeps one.
    pub cache: Option<Arc<dyn ChunkStore>>,
    /// The admitted remote sources, in their order (an origin first).
    pub sources: Vec<Arc<dyn RemoteSource>>,
    /// The peers, if dynamic peers are on.
    pub peers: Option<Arc<dyn PeerSources>>,
}

/// A broker's counts. Each count also goes to the read engine's family of the broker's kind.
#[derive(Debug, Default)]
pub struct ReadStats {
    /// The kind of broker counting, and the families its counts go to.
    family: Option<(ReadsKind, &'static EngineMetrics)>,
    pub faulted_bytes: AtomicU64,
    pub fetched_bytes: AtomicU64,
    pub discarded_bytes: AtomicU64,
    pub local_reads: AtomicU64,
    pub local_read_errors: AtomicU64,
    pub local_damaged: AtomicU64,
    pub cache_hit_chunks: AtomicU64,
    pub cache_miss_chunks: AtomicU64,
    pub cache_corrupt_chunks: AtomicU64,
    pub cache_read_errors: AtomicU64,
    pub cache_write_failures: AtomicU64,
    pub cache_writes_skipped: AtomicU64,
    pub flights: AtomicU64,
    pub single_flight_waits: AtomicU64,
    pub source_attempts: AtomicU64,
    pub source_retries: AtomicU64,
    pub source_failures: AtomicU64,
    pub hedges: AtomicU64,
    pub hedges_won: AtomicU64,
    pub losers_drained: AtomicU64,
    pub losers_cut: AtomicU64,
    pub readaheads: AtomicU64,
    pub readaheads_reached: AtomicU64,
    pub windows_doubled: AtomicU64,
    pub windows_cut: AtomicU64,
    pub fetches_left: AtomicU64,
    pub races_held_back: AtomicU64,
    pub withdrawals: AtomicU64,
    pub format_failures: AtomicU64,
    pub format_unrecovered: AtomicU64,
}

/// A copy of a broker's counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReadStatsSnapshot {
    pub faulted_bytes: u64,
    pub fetched_bytes: u64,
    pub discarded_bytes: u64,
    pub local_reads: u64,
    pub local_read_errors: u64,
    pub local_damaged: u64,
    pub cache_hit_chunks: u64,
    pub cache_miss_chunks: u64,
    pub cache_corrupt_chunks: u64,
    pub cache_read_errors: u64,
    pub cache_write_failures: u64,
    pub cache_writes_skipped: u64,
    pub flights: u64,
    pub single_flight_waits: u64,
    pub source_attempts: u64,
    pub source_retries: u64,
    pub source_failures: u64,
    pub hedges: u64,
    pub hedges_won: u64,
    pub losers_drained: u64,
    pub losers_cut: u64,
    pub readaheads: u64,
    pub readaheads_reached: u64,
    pub windows_doubled: u64,
    pub windows_cut: u64,
    pub fetches_left: u64,
    pub races_held_back: u64,
    pub withdrawals: u64,
    /// Spans whose bytes failed their format's check and were read again from the sources, one at a
    /// time.
    pub format_failures: u64,
    /// Those that no source had bytes for which pass, or none in time.
    pub format_unrecovered: u64,
}

impl ReadStatsSnapshot {
    /// The counts of `self` and `other` together.
    pub fn plus(&self, other: &ReadStatsSnapshot) -> ReadStatsSnapshot {
        ReadStatsSnapshot {
            faulted_bytes: self.faulted_bytes + other.faulted_bytes,
            fetched_bytes: self.fetched_bytes + other.fetched_bytes,
            discarded_bytes: self.discarded_bytes + other.discarded_bytes,
            local_reads: self.local_reads + other.local_reads,
            local_read_errors: self.local_read_errors + other.local_read_errors,
            local_damaged: self.local_damaged + other.local_damaged,
            cache_hit_chunks: self.cache_hit_chunks + other.cache_hit_chunks,
            cache_miss_chunks: self.cache_miss_chunks + other.cache_miss_chunks,
            cache_corrupt_chunks: self.cache_corrupt_chunks + other.cache_corrupt_chunks,
            cache_read_errors: self.cache_read_errors + other.cache_read_errors,
            cache_write_failures: self.cache_write_failures + other.cache_write_failures,
            cache_writes_skipped: self.cache_writes_skipped + other.cache_writes_skipped,
            flights: self.flights + other.flights,
            single_flight_waits: self.single_flight_waits + other.single_flight_waits,
            source_attempts: self.source_attempts + other.source_attempts,
            source_retries: self.source_retries + other.source_retries,
            source_failures: self.source_failures + other.source_failures,
            hedges: self.hedges + other.hedges,
            hedges_won: self.hedges_won + other.hedges_won,
            losers_drained: self.losers_drained + other.losers_drained,
            losers_cut: self.losers_cut + other.losers_cut,
            readaheads: self.readaheads + other.readaheads,
            readaheads_reached: self.readaheads_reached + other.readaheads_reached,
            windows_doubled: self.windows_doubled + other.windows_doubled,
            windows_cut: self.windows_cut + other.windows_cut,
            fetches_left: self.fetches_left + other.fetches_left,
            races_held_back: self.races_held_back + other.races_held_back,
            withdrawals: self.withdrawals + other.withdrawals,
            format_failures: self.format_failures + other.format_failures,
            format_unrecovered: self.format_unrecovered + other.format_unrecovered,
        }
    }
}

impl ReadStats {
    /// The counts of a broker of `kind`.
    fn of(kind: BrokerKind, metrics: &'static EngineMetrics) -> Self {
        ReadStats {
            family: Some((ReadsKind::from(kind), metrics)),
            ..ReadStats::default()
        }
    }

    fn counter(&self, read: Read) -> &AtomicU64 {
        match read {
            Read::FaultedBytes => &self.faulted_bytes,
            Read::FetchedBytes => &self.fetched_bytes,
            Read::DiscardedBytes => &self.discarded_bytes,
            Read::LocalReads => &self.local_reads,
            Read::LocalReadErrors => &self.local_read_errors,
            Read::LocalDamaged => &self.local_damaged,
            Read::CacheHitChunks => &self.cache_hit_chunks,
            Read::CacheMissChunks => &self.cache_miss_chunks,
            Read::CacheCorruptChunks => &self.cache_corrupt_chunks,
            Read::CacheReadErrors => &self.cache_read_errors,
            Read::CacheWriteFailures => &self.cache_write_failures,
            Read::CacheWritesSkipped => &self.cache_writes_skipped,
            Read::Flights => &self.flights,
            Read::SingleFlightWaits => &self.single_flight_waits,
            Read::SourceAttempts => &self.source_attempts,
            Read::SourceRetries => &self.source_retries,
            Read::SourceFailures => &self.source_failures,
            Read::Hedges => &self.hedges,
            Read::HedgesWon => &self.hedges_won,
            Read::LosersDrained => &self.losers_drained,
            Read::LosersCut => &self.losers_cut,
            Read::Readaheads => &self.readaheads,
            Read::ReadaheadsReached => &self.readaheads_reached,
            Read::WindowsDoubled => &self.windows_doubled,
            Read::WindowsCut => &self.windows_cut,
            Read::FetchesLeft => &self.fetches_left,
            Read::RacesHeldBack => &self.races_held_back,
            Read::Withdrawals => &self.withdrawals,
            Read::FormatFailures => &self.format_failures,
            Read::FormatUnrecovered => &self.format_unrecovered,
        }
    }

    /// Adds `n` to the broker's `read` and to its kind's family.
    pub(crate) fn count(&self, read: Read, n: u64) {
        if n == 0 {
            return;
        }
        self.counter(read).fetch_add(n, Ordering::Relaxed);
        if let Some((kind, metrics)) = self.family {
            metrics.add(read, kind, n);
        }
    }

    fn snapshot(&self) -> ReadStatsSnapshot {
        let get = |c: &AtomicU64| c.load(Ordering::Relaxed);
        ReadStatsSnapshot {
            faulted_bytes: get(&self.faulted_bytes),
            fetched_bytes: get(&self.fetched_bytes),
            discarded_bytes: get(&self.discarded_bytes),
            local_reads: get(&self.local_reads),
            local_read_errors: get(&self.local_read_errors),
            local_damaged: get(&self.local_damaged),
            cache_hit_chunks: get(&self.cache_hit_chunks),
            cache_miss_chunks: get(&self.cache_miss_chunks),
            cache_corrupt_chunks: get(&self.cache_corrupt_chunks),
            cache_read_errors: get(&self.cache_read_errors),
            cache_write_failures: get(&self.cache_write_failures),
            cache_writes_skipped: get(&self.cache_writes_skipped),
            flights: get(&self.flights),
            single_flight_waits: get(&self.single_flight_waits),
            source_attempts: get(&self.source_attempts),
            source_retries: get(&self.source_retries),
            source_failures: get(&self.source_failures),
            hedges: get(&self.hedges),
            hedges_won: get(&self.hedges_won),
            losers_drained: get(&self.losers_drained),
            losers_cut: get(&self.losers_cut),
            readaheads: get(&self.readaheads),
            readaheads_reached: get(&self.readaheads_reached),
            windows_doubled: get(&self.windows_doubled),
            windows_cut: get(&self.windows_cut),
            fetches_left: get(&self.fetches_left),
            races_held_back: get(&self.races_held_back),
            withdrawals: get(&self.withdrawals),
            format_failures: get(&self.format_failures),
            format_unrecovered: get(&self.format_unrecovered),
        }
    }
}

/// A remote source as one fetch sees it, with its provider record for a peer.
#[derive(Clone, Debug)]
pub(crate) struct SourceSlot {
    pub source: Arc<dyn RemoteSource>,
    pub provider: Option<Arc<ProviderRecord>>,
    /// A peer only a seed names as a holder.
    pub seeded: bool,
}

pub(crate) struct BrokerInner {
    /// Tells its flights from those of the other brokers of the engine, and its requests from
    /// theirs in the scheduler: inside a class the brokers take turns.
    pub(crate) id: u64,
    pub(crate) engine: Arc<Engine>,
    pub(crate) settings: BrokerSettings,
    complete: Vec<Arc<dyn CompleteObjects>>,
    pub(crate) cache: Option<Arc<dyn ChunkStore>>,
    sources: Vec<Arc<dyn RemoteSource>>,
    peers: Option<Arc<dyn PeerSources>>,
    /// The entries of the objects it reads, each shared with every broker that reads the object.
    /// Every read takes the map shared; only the first read of an object writes.
    objects: RwLock<AHashMap<ObjectName, Arc<ObjectEntry>>>,
    pub(crate) stats: ReadStats,
    pub(crate) runtime: Handle,
    pub(crate) retired: Arc<Retired>,
}

/// Whether anyone holds a broker still. Its fetches do not count: they end where nobody waits for
/// them any more.
#[derive(Debug, Default)]
pub(crate) struct Retired {
    is_retired: AtomicBool,
    told: Notify,
}

impl Retired {
    pub(crate) fn is_retired(&self) -> bool {
        self.is_retired.load(Ordering::Acquire)
    }

    pub(crate) fn told(&self) -> Notified<'_> {
        self.told.notified()
    }
}

/// Retires the broker as its last holder drops it.
struct Held(Arc<Retired>);

/// A broker over one backing's sources. Cheap to clone.
#[derive(Clone)]
pub struct RangeBroker {
    pub(crate) inner: Arc<BrokerInner>,
    _held: Arc<Held>,
}

impl Drop for Held {
    fn drop(&mut self) {
        self.0.is_retired.store(true, Ordering::Release);
        self.0.told.notify_waiters();
    }
}

impl fmt::Debug for RangeBroker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RangeBroker")
            .field("settings", &self.inner.settings)
            .field("sources", &self.inner.sources)
            .field("stats", &self.stats())
            .finish_non_exhaustive()
    }
}

/// What a warm must fetch.
#[derive(Debug, PartialEq, Eq)]
enum Missing {
    /// A complete store holds the object: nothing.
    Held,
    /// These chunks, in order.
    Chunks(Vec<u64>),
}

/// Where a read's looks into the sparse cache after its first run: each may wait on the disk.
enum Looks {
    /// On a blocking thread of the broker's runtime under a waiting-read permit; the read waits
    /// for its permit as a task, holding no thread.
    Lane,
    /// Where the read runs: on the thread that asked it, which may block.
    Here,
    /// On the thread that asked the read and waits for it, which may block: the read, a task of
    /// the broker's runtime, hands it each look. A thread that holds a waiting-read permit reads
    /// so, and never waits for a second permit.
    Asker(std::sync::mpsc::Sender<Asked>),
}

/// What a read run as a task hands the thread that waits for it.
enum Asked {
    /// A look into the sparse cache: the read's bytes so far, what it lacks, and where the look
    /// answers.
    Look {
        buf: Vec<u8>,
        lacks: Lacks,
        answer: tokio::sync::oneshot::Sender<(Vec<u8>, Lacks)>,
    },
    /// The read's answer.
    Done(Result<Vec<u8>>),
}

/// What a read still lacks.
#[derive(Debug, Default)]
struct Lacks {
    /// Chunks not answered yet, in order.
    missing: Vec<u64>,
    /// Chunks whose cached copy failed its check: fetched again alone.
    repair: Vec<u64>,
    /// The object's count of released flights, taken before the look that found the chunks missing.
    released: u64,
}

/// The joins and claims a read made under its object's flight table.
enum Claimed {
    Retry,
    Flights {
        joins: Vec<Arc<Flight>>,
        claims: Vec<(Arc<Flight>, u64, Option<u64>)>,
        ahead: Option<(u64, u64)>,
    },
}

impl RangeBroker {
    /// A broker on `engine` over `config`'s sources; its fetches run on `runtime`.
    pub fn new(engine: Arc<Engine>, config: BrokerConfig, runtime: Handle) -> Result<Self> {
        config.settings.validate()?;
        let retired = Arc::new(Retired::default());
        Ok(RangeBroker {
            _held: Arc::new(Held(Arc::clone(&retired))),
            inner: Arc::new(BrokerInner {
                id: engine.next_broker.fetch_add(1, Ordering::Relaxed),
                engine,
                settings: config.settings,
                complete: config.complete,
                cache: config.cache,
                sources: config.sources,
                peers: config.peers,
                objects: RwLock::new(AHashMap::new()),
                stats: ReadStats::of(config.settings.kind, &METRICS),
                runtime,
                retired,
            }),
        })
    }

    /// The broker's counts.
    pub fn stats(&self) -> ReadStatsSnapshot {
        self.inner.stats.snapshot()
    }

    /// The same broker, its counts going to `metrics` rather than the process's families.
    #[cfg(test)]
    pub(crate) fn counting_into(mut self, metrics: &'static EngineMetrics) -> Self {
        if let Some(inner) = Arc::get_mut(&mut self.inner) {
            inner.stats.family = inner.stats.family.map(|(kind, _)| (kind, metrics));
        }
        self
    }

    /// The engine the broker draws from.
    pub fn engine(&self) -> &Arc<Engine> {
        &self.inner.engine
    }

    /// The settings it reads under.
    pub fn settings(&self) -> &BrokerSettings {
        &self.inner.settings
    }

    /// A guest's read deadline.
    pub fn guest_deadline(&self) -> Duration {
        self.inner.settings.guest_deadline
    }

    /// The flights of `object` in the table now.
    pub fn flights_of(&self, object: &ObjectRef) -> Vec<Arc<Flight>> {
        self.inner.entry(object).flights()
    }

    /// Fills `buf` with the bytes at `offset` of `object`. What is held answers where the read
    /// runs, without waiting ([`RangeBroker::read_held`]), and what is known to be held nowhere is
    /// fetched at once. Else the local read that may wait runs on a blocking thread of the
    /// broker's runtime under one of the process's waiting-read permits, the read waiting for its
    /// permit as a task; the rest is fetched.
    pub async fn read(
        &self,
        object: &ObjectRef,
        offset: u64,
        buf: &mut [u8],
        kind: ReadKind,
    ) -> Result<()> {
        let object = &self.inner.marked(object);
        if self.inner.read_held(object, offset, buf, kind)? {
            return Ok(());
        }
        let lacks = match self.inner.lacks_now(object, offset, buf.len() as u64) {
            Some(lacks) => Some(lacks),
            None => {
                (self.inner)
                    .read_local_waiting(object, offset, buf, kind)
                    .await?
            }
        };
        let Some(mut lacks) = lacks else {
            return Ok(());
        };
        self.inner
            .read_rest(object, offset, buf, kind, &mut lacks, &Looks::Lane)
            .await
    }

    /// Claims the chunks of `length` bytes at `offset` of `object` the sparse cache lacks, in
    /// flights of at most the largest request, or joins a flight that holds them; answers once
    /// every byte of their runs has landed, copying nothing out. Their runs are written to the
    /// cache behind the answer, and until then a held read takes their bytes from the flights.
    /// Always in the Startup class. A span that reaches the object's last chunk is widened back
    /// to that chunk's start only, never past the object's end. A broker with no sparse cache
    /// warms nothing but a guest's.
    pub async fn warm(&self, object: &ObjectRef, offset: u64, length: u64) -> Result<()> {
        self.inner
            .warm(
                &self.inner.marked(object),
                offset,
                length,
                ReadKind::Startup { urgent: false },
            )
            .await
            .map(drop)
    }

    /// [`RangeBroker::warm`] in `kind`'s class: a fill gathers the chunks an object's entry
    /// lacks before it copies the entry whole, so a fill's warm answers only once every run it
    /// waited for is in the cache; where one was not written (a guest's run that found no
    /// write-behind room, a write that failed) it claims what is still missing, and fails where
    /// that is not written either. A guest's warm is [`RangeBroker::warm_guest`]'s, its flights
    /// let go at once.
    pub async fn warm_as(
        &self,
        object: &ObjectRef,
        offset: u64,
        length: u64,
        kind: ReadKind,
    ) -> Result<()> {
        self.inner
            .warm(&self.inner.marked(object), offset, length, kind)
            .await
            .map(drop)
    }

    /// Warms the chunks of `length` bytes at `offset` of `object` as a guest's read: it joins
    /// the flights that hold them (promoting a background one) or claims runs for the rest, as
    /// [`RangeBroker::warm`] does, waits only for the bytes it lacks rather than the whole run,
    /// and hands back the flights it waited on. A held read made inside [`Delivered::serve`]
    /// then takes their bytes whether or not their runs are written yet, or ever will be. It
    /// copies nothing. With no sparse cache it still fetches what no complete object holds.
    pub async fn warm_guest(
        &self,
        object: &ObjectRef,
        offset: u64,
        length: u64,
    ) -> Result<Delivered> {
        self.inner
            .warm(&self.inner.marked(object), offset, length, ReadKind::Guest)
            .await
    }

    /// The same read from a thread that may block: local classes answer on this thread, and so
    /// does every later look into the sparse cache; a fetch blocks it on the broker's runtime.
    /// Takes no permit: a thread that holds one reads so. Refused on a current-thread runtime's
    /// own thread.
    pub fn read_blocking(
        &self,
        object: &ObjectRef,
        offset: u64,
        buf: &mut [u8],
        kind: ReadKind,
    ) -> Result<()> {
        let object = &self.inner.marked(object);
        let Some(mut lacks) = self.inner.read_local(object, offset, buf, kind)? else {
            return Ok(());
        };
        let inner = Arc::clone(&self.inner);
        match Handle::try_current() {
            // A thread of no runtime: the fetch runs on it, on the broker's runtime.
            Err(_) => self.inner.runtime.block_on(async move {
                inner
                    .read_rest(object, offset, buf, kind, &mut lacks, &Looks::Here)
                    .await
            }),
            // A current-thread runtime's own thread runs no task while it waits.
            Ok(current) if current.runtime_flavor() == RuntimeFlavor::CurrentThread => {
                OnRuntimeThreadSnafu.fail()
            }
            // A thread of a multi-thread runtime: the fetch is a task of the broker's runtime,
            // and this thread waits for its bytes, making the looks the task hands it.
            Ok(_) => {
                let object = *object;
                let mut owned = buf.to_vec();
                let (asks, asked) = std::sync::mpsc::channel();
                let done = asks.clone();
                self.inner.runtime.spawn(async move {
                    let looks = Looks::Asker(asks);
                    let read = inner
                        .read_rest(&object, offset, &mut owned, kind, &mut lacks, &looks)
                        .await;
                    let _ = done.send(Asked::Done(read.map(|()| owned)));
                });
                loop {
                    match asked.recv() {
                        Ok(Asked::Look {
                            mut buf,
                            mut lacks,
                            answer,
                        }) => {
                            self.inner.look(&object, offset, &mut buf, &mut lacks);
                            let _ = answer.send((buf, lacks));
                        }
                        Ok(Asked::Done(read)) => {
                            buf.copy_from_slice(&read?);
                            return Ok(());
                        }
                        Err(_) => return RuntimeGoneSnafu.fail(),
                    }
                }
            }
        }
    }

    /// Reads every `(object, offset, length)` of `reads` as one ask: their fetches run together
    /// on the broker's runtime and this thread waits for the last, so a chain's depth is paid
    /// once rather than once a read. Answers each read's bytes in the order asked. Blocking, as
    /// [`RangeBroker::read_blocking`]; on a current-thread runtime's own thread it refuses.
    pub fn read_all_blocking(
        &self,
        reads: &[(ObjectRef, u64, usize)],
        kind: ReadKind,
    ) -> Result<Vec<Vec<u8>>> {
        if reads.is_empty() {
            return Ok(Vec::new());
        }
        let broker = self.clone();
        let reads = reads.to_vec();
        let all = async move {
            let mut set = tokio::task::JoinSet::new();
            for (index, (object, offset, length)) in reads.iter().copied().enumerate() {
                let broker = broker.clone();
                set.spawn(async move {
                    let mut buf = vec![0u8; length];
                    broker
                        .read(&object, offset, &mut buf, kind)
                        .await
                        .map(|()| (index, buf))
                });
            }
            let mut answered = vec![Vec::new(); reads.len()];
            while let Some(joined) = set.join_next().await {
                let (index, buf) = joined.map_err(|_| RuntimeGoneSnafu.build())??;
                answered[index] = buf;
            }
            Ok(answered)
        };
        self.wait_on(all)?
    }

    /// Runs `work` on the broker's runtime and blocks this thread until it is done. Refused on a
    /// current-thread runtime's own thread, which runs no task while it waits.
    pub(crate) fn wait_on<T: Send + 'static>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
    ) -> Result<T> {
        match Handle::try_current() {
            Err(_) => Ok(self.inner.runtime.block_on(work)),
            Ok(current) if current.runtime_flavor() == RuntimeFlavor::CurrentThread => {
                OnRuntimeThreadSnafu.fail()
            }
            Ok(_) => {
                let (answered, answer) = std::sync::mpsc::sync_channel(1);
                self.inner.runtime.spawn(async move {
                    let _ = answered.send(work.await);
                });
                answer.recv().map_err(|_| RuntimeGoneSnafu.build())
            }
        }
    }

    /// Whether a read of `length` bytes at `offset` of `object` would wait on nothing: a
    /// complete local object holds it, or every chunk of it is known present or recorded in the
    /// sparse cache. Reads no byte and counts nothing.
    pub fn holds(&self, object: &ObjectRef, offset: u64, length: u64) -> bool {
        self.inner.holds(&self.inner.marked(object), offset, length)
    }

    /// A start has come to wait for bytes `range` of `object`, `urgent` where it can do nothing
    /// before: the requests that fetch them for a fill, and have no place yet, take one of the
    /// startup class.
    pub fn start_waits(&self, object: &ObjectRef, range: std::ops::Range<u64>, urgent: bool) {
        let entry = self.inner.entry(object);
        let span = range.start / CHUNK..range.end.div_ceil(CHUNK);
        let flights = entry.lock().meeting(&span);
        for flight in flights {
            flight.join_start(urgent);
        }
    }

    /// [`RangeBroker::holds`] from a thread that may not wait: a complete object's file open
    /// now, chunks known present, or records read without waiting from an entry open now; it
    /// opens nothing. `false` where it cannot tell without waiting.
    pub fn holds_now(&self, object: &ObjectRef, offset: u64, length: u64) -> bool {
        self.inner
            .holds_now(&self.inner.marked(object), offset, length)
    }

    /// Fills `buf` only from local classes, probing each once, in order: a complete object, a
    /// self-checked object's chunks known present, the cache's records. Answers whether it did;
    /// a chunk that fails its check declines, and the read that may wait clears and fetches it.
    /// Counts only what it answers. Inside [`Delivered::serve`] of flights of `object`, their
    /// delivered bytes answer before the cache, which answers only what they do not hold;
    /// outside it, so do the delivered bytes of the object's flights still in its table (a run
    /// whose cache write is behind), found under locks alone.
    pub fn read_held(
        &self,
        object: &ObjectRef,
        offset: u64,
        buf: &mut [u8],
        kind: ReadKind,
    ) -> Result<bool> {
        self.inner
            .read_held(&self.inner.marked(object), offset, buf, kind)
    }

    /// Marks `object`, for every broker of the engine, as one whose format checks every byte of
    /// it: its opener found checksums over its records, its tables and each of its blocks. From
    /// then on what is fetched of it is recorded without a second checksum, and a local read of
    /// it is one read of the bytes asked for. The mark follows from the object's own bytes; it
    /// is never taken from a request.
    pub fn mark_format_checked(&self, object: &ObjectRef) {
        self.inner.entry(object).mark_format_checked();
    }

    /// Whether a read of `object` may answer bytes that only its format's own check can find
    /// damaged: it is marked ([`RangeBroker::mark_format_checked`]), or the sparse cache holds
    /// chunks of it recorded so. Reads the object's records where the mark does not tell; may
    /// wait on the disk.
    pub fn answers_unchecked(&self, object: &ObjectRef) -> bool {
        object.self_checked
            || self.inner.entry(object).is_format_checked()
            || self.inner.cache.as_ref().is_some_and(|cache| {
                cache
                    .records(object, 0..object.chunks())
                    .is_ok_and(|records| records.contains(&ChunkRecord::FormatChecked))
            })
    }

    /// [`RangeBroker::withdraw`] from a thread that may block: the cache is cleared on this
    /// thread, which takes no permit, and only the wait for a run being written blocks it on the
    /// broker's runtime.
    pub fn withdraw_blocking(&self, object: &ObjectRef, offset: u64, length: u64) -> Result<()> {
        let by = Instant::now() + self.guest_deadline();
        self.let_go_blocking(object, offset, length, by).map(drop)
    }

    /// [`RangeBroker::withdraw_blocking`], which waits for no write past `deadline`; answers whether
    /// a complete store held the object.
    pub(crate) fn let_go_blocking(
        &self,
        object: &ObjectRef,
        offset: u64,
        length: u64,
        deadline: Instant,
    ) -> Result<bool> {
        if Handle::try_current()
            .is_ok_and(|current| current.runtime_flavor() == RuntimeFlavor::CurrentThread)
        {
            return OnRuntimeThreadSnafu.fail();
        }
        let span = object.chunk_span(offset, length);
        self.inner.stats.count(Read::Withdrawals, 1);
        let was_local = self.inner.retire_withdrawn(object);
        let writing = self.inner.withdraw_flights(object, &span);
        self.inner.clear_cache(object, span.clone());
        if !writing.is_empty() {
            let since = Instant::now();
            let is_over = self.wait_on(async move { are_written(&writing, deadline).await })?;
            if !is_over {
                return DeadlineExceededSnafu {
                    object: object.name.to_string(),
                    after: since.elapsed(),
                }
                .fail();
            }
            self.inner.clear_cache(object, span);
        }
        Ok(was_local)
    }

    /// Counts a whole copy of an object's entry made beside the broker (a fill's): `good`
    /// chunks taken from the cache, and `corrupt` ones that failed their record, in the
    /// broker's counts and its kind's family.
    pub fn count_whole_copy(&self, good: u64, corrupt: u64) {
        if good > 0 {
            self.inner.stats.count(Read::CacheHitChunks, good);
        }
        if corrupt > 0 {
            self.inner.stats.count(Read::CacheCorruptChunks, corrupt);
        }
    }

    /// Withdraws chunks whose bytes failed their format's check: a complete store that holds the
    /// object open lets its file go for a while (the bytes came from it); a flight whose write
    /// has not begun leaves the table and its run is never written; one whose write runs stays
    /// there until its write is over, which then clears what it wrote, and is waited for, by the
    /// reads that find it too; the chunks are cleared from the cache before and after that wait,
    /// each clear on a blocking thread under a waiting-read permit.
    pub async fn withdraw(&self, object: &ObjectRef, offset: u64, length: u64) -> Result<()> {
        let by = Instant::now() + self.guest_deadline();
        self.let_go(object, offset, length, by).await.map(drop)
    }

    /// [`RangeBroker::withdraw`], which waits for no write past `deadline`; answers whether a
    /// complete store held the object.
    pub(crate) async fn let_go(
        &self,
        object: &ObjectRef,
        offset: u64,
        length: u64,
        deadline: Instant,
    ) -> Result<bool> {
        let span = object.chunk_span(offset, length);
        self.inner.stats.count(Read::Withdrawals, 1);
        let was_local = self.inner.retire_withdrawn(object);
        // First, so that no run is written that a caller who leaves now has withdrawn.
        let writing = self.inner.withdraw_flights(object, &span);
        self.inner.clear_waiting(object, span.clone()).await?;
        if !writing.is_empty() {
            let since = Instant::now();
            if !are_written(&writing, deadline).await {
                return DeadlineExceededSnafu {
                    object: object.name.to_string(),
                    after: since.elapsed(),
                }
                .fail();
            }
            self.inner.clear_waiting(object, span).await?;
        }
        Ok(was_local)
    }
}

impl BrokerInner {
    /// Counts a failed read of `object`'s copy in `complete`, which lets the copy go, and logs
    /// the first such read and each one that doubles the process's count.
    fn local_failed(&self, complete: &dyn CompleteObjects, object: &ObjectRef, error: &io::Error) {
        static FAILED: AtomicU64 = AtomicU64::new(0);
        self.stats.count(Read::LocalReadErrors, 1);
        complete.retire(object);
        let failed = FAILED.fetch_add(1, Ordering::Relaxed) + 1;
        if failed.is_power_of_two() {
            tracing::warn!(
                object = %object.name,
                %error,
                failed,
                "a read of a complete local object failed; the cache and the sources answer it"
            );
        }
    }

    /// Lets go of the file of each complete store that holds `object` open: a span withdrawn of
    /// it was answered from that file, which every read asks first, and failed its format's
    /// check. The read again goes to the cache and the sources. Answers whether one held it.
    fn retire_withdrawn(&self, object: &ObjectRef) -> bool {
        static DAMAGED: AtomicU64 = AtomicU64::new(0);
        let mut was_held = false;
        for complete in &self.complete {
            if !complete.holds_now(object) {
                continue;
            }
            complete.retire(object);
            was_held = true;
            self.stats.count(Read::LocalDamaged, 1);
            let damaged = DAMAGED.fetch_add(1, Ordering::Relaxed) + 1;
            if damaged.is_power_of_two() {
                tracing::warn!(
                    object = %object.name,
                    damaged,
                    "a span of a complete local object failed its check; the cache and the sources answer it"
                );
            }
        }
        was_held
    }

    /// The object's entry: the first makes the broker a holder of the object's cache entry, which
    /// it lets go when it is dropped.
    pub(crate) fn entry(&self, object: &ObjectRef) -> Arc<ObjectEntry> {
        let name = &object.name;
        if let Some(entry) = self
            .objects
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
        {
            return Arc::clone(entry);
        }
        let mut objects = self.objects.write().unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = objects.get(name) {
            return Arc::clone(entry);
        }
        if let Some(cache) = &self.cache {
            cache.hold(name);
        }
        let entry = self.engine.contents.join(object);
        objects.insert(*name, Arc::clone(&entry));
        entry
    }

    /// `object`, with the mark that an opener of the process gave it. Looks only among the
    /// objects this broker reads already: before that the cache's own records tell.
    pub(crate) fn marked(&self, object: &ObjectRef) -> ObjectRef {
        let marked = || {
            self.objects
                .read()
                .unwrap_or_else(PoisonError::into_inner)
                .get(&object.name)
                .is_some_and(|entry| entry.is_format_checked())
        };
        ObjectRef {
            self_checked: object.self_checked || marked(),
            ..*object
        }
    }

    fn clear_cache(&self, object: &ObjectRef, span: Range<u64>) {
        if let Some(cache) = &self.cache
            && cache.clear(object, span).is_err()
        {
            self.stats.count(Read::CacheReadErrors, 1);
        }
    }

    /// [`BrokerInner::clear_cache`] on a blocking thread under a waiting-read permit.
    async fn clear_waiting(self: &Arc<Self>, object: &ObjectRef, span: Range<u64>) -> Result<()> {
        if self.cache.is_none() {
            return Ok(());
        }
        let (inner, object) = (Arc::clone(self), *object);
        self.engine
            .waiting_reads
            .run(&self.runtime, move || inner.clear_cache(&object, span))
            .await
            .ok_or_else(|| RuntimeGoneSnafu.build())
    }

    /// Withdraws the flights whose runs meet chunks `span` ([`ObjectEntry::withdraw`]); answers
    /// those whose write already runs, to be waited for.
    fn withdraw_flights(&self, object: &ObjectRef, span: &Range<u64>) -> Vec<Arc<Flight>> {
        self.entry(object).withdraw(span)
    }

    /// Answers from local classes; `None` when every byte was answered.
    fn read_local(
        self: &Arc<Self>,
        object: &ObjectRef,
        offset: u64,
        buf: &mut [u8],
        kind: ReadKind,
    ) -> Result<Option<Lacks>> {
        let length = buf.len() as u64;
        object.extent_of(offset, length)?;
        if length == 0 {
            return Ok(None);
        }
        self.stats.count(Read::FaultedBytes, length);
        for complete in &self.complete {
            // An error of a local copy is no answer: the read goes on to the cache and the
            // sources, which hold the same bytes.
            match complete.read(object, offset, buf) {
                Ok(true) => {
                    self.stats.count(Read::LocalReads, 1);
                    return Ok(None);
                }
                Ok(false) => {}
                Err(error) => self.local_failed(complete.as_ref(), object, &error),
            }
        }
        let span = object.chunk_span(offset, length);
        if self.read_known(object, offset, buf, false) {
            self.stats
                .count(Read::CacheHitChunks, span.end - span.start);
            if kind.is_guest() {
                self.check_trigger(object, offset, length);
            }
            return Ok(None);
        }
        let entry = self.entry(object);
        let mut lacks = Lacks {
            missing: span.collect(),
            repair: Vec::new(),
            released: entry.released(),
        };
        self.look(object, offset, buf, &mut lacks);
        if lacks.missing.is_empty() {
            if kind.is_guest() {
                self.check_trigger(object, offset, length);
            }
            return Ok(None);
        }
        Ok(Some(lacks))
    }

    /// What a read lacks where no local class holds a byte of it, from what the process knows
    /// without waiting: a cold read queues behind no read of the disk. `None` where it cannot
    /// tell, or where some of its chunks are held.
    fn lacks_now(&self, object: &ObjectRef, offset: u64, length: u64) -> Option<Lacks> {
        let span = object.chunk_span(offset, length);
        // Before the look, as in every look.
        let released = self.entry(object).released();
        let Missing::Chunks(missing) = self.absent_now(object, span.clone())? else {
            return None;
        };
        if missing.is_empty() || missing.len() as u64 != span.end - span.start {
            return None;
        }
        self.stats.count(Read::FaultedBytes, length);
        Some(Lacks {
            missing,
            repair: Vec::new(),
            released,
        })
    }

    /// [`BrokerInner::read_local`] on a blocking thread of the broker's runtime under one of the
    /// process's waiting-read permits; the read waits for its permit as a task, holding no
    /// thread.
    async fn read_local_waiting(
        self: &Arc<Self>,
        object: &ObjectRef,
        offset: u64,
        buf: &mut [u8],
        kind: ReadKind,
    ) -> Result<Option<Lacks>> {
        let (inner, object) = (Arc::clone(self), *object);
        let mut owned = vec![0u8; buf.len()];
        let (owned, read) = self
            .engine
            .waiting_reads
            .run(&self.runtime, move || {
                let read = inner.read_local(&object, offset, &mut owned, kind);
                (owned, read)
            })
            .await
            .ok_or_else(|| RuntimeGoneSnafu.build())?;
        buf.copy_from_slice(&owned);
        read
    }

    /// Reads a self-checked object's bytes whose chunks the cache knows present: one lookup,
    /// one read of the extent, no record read, no checksum; without waiting on the disk where
    /// `now`. Answers whether it did; its caller counts the hits.
    fn read_known(&self, object: &ObjectRef, offset: u64, buf: &mut [u8], now: bool) -> bool {
        let Some(cache) = &self.cache else {
            return false;
        };
        if !object.self_checked {
            return false;
        }
        let read = if now {
            cache.read_known_now(object, offset, buf)
        } else {
            cache.read_known(object, offset, buf)
        };
        match read {
            Ok(read) => read,
            Err(_) => {
                self.stats.count(Read::CacheReadErrors, 1);
                false
            }
        }
    }

    /// Whether every byte of the read is held locally now. Reads no byte, counts nothing.
    fn holds(&self, object: &ObjectRef, offset: u64, length: u64) -> bool {
        if offset
            .checked_add(length)
            .is_none_or(|end| end > object.size)
            || length == 0
        {
            // Refused or empty: answered at once.
            return true;
        }
        if self.complete.iter().any(|complete| complete.holds(object)) {
            return true;
        }
        let Some(cache) = &self.cache else {
            return false;
        };
        let span = object.chunk_span(offset, length);
        if object.self_checked && cache.known_present(object, span.clone()) {
            return true;
        }
        cache
            .records(object, span)
            .is_ok_and(|records| records.iter().all(ChunkRecord::is_present))
    }

    /// [`BrokerInner::holds`] with no call that opens a file or waits: complete files open now,
    /// chunks known present, records read without waiting from an entry open now. `false` where
    /// it cannot tell. Counts nothing.
    fn holds_now(&self, object: &ObjectRef, offset: u64, length: u64) -> bool {
        if offset
            .checked_add(length)
            .is_none_or(|end| end > object.size)
            || length == 0
        {
            // Refused or empty: answered at once.
            return true;
        }
        if self
            .complete
            .iter()
            .any(|complete| complete.holds_now(object))
        {
            return true;
        }
        let Some(cache) = &self.cache else {
            return false;
        };
        let span = object.chunk_span(offset, length);
        if object.self_checked && cache.known_present(object, span.clone()) {
            return true;
        }
        matches!(
            cache.records_now(object, span),
            Ok(Some(records)) if records.iter().all(ChunkRecord::is_present)
        )
    }

    /// One walk over the local classes; see [`RangeBroker::read_held`].
    fn read_held(
        self: &Arc<Self>,
        object: &ObjectRef,
        offset: u64,
        buf: &mut [u8],
        kind: ReadKind,
    ) -> Result<bool> {
        let length = buf.len() as u64;
        object.extent_of(offset, length)?;
        if length == 0 {
            return Ok(true);
        }
        // Only files and entries open now, read without waiting: nothing here opens a file or
        // waits on the disk.
        for complete in &self.complete {
            match complete.read_now(object, offset, buf) {
                Ok(true) => {
                    self.stats.count(Read::FaultedBytes, length);
                    self.stats.count(Read::LocalReads, 1);
                    return Ok(true);
                }
                Ok(false) => {}
                Err(error) => self.local_failed(complete.as_ref(), object, &error),
            }
        }
        let delivered = delivered::served(&object.name, |flights| {
            self.read_delivered(object, offset, buf, flights)
        });
        let answered = match delivered {
            Some(answered) => answered,
            None => self.read_flown_now(object, offset, buf, kind),
        };
        let Some(hits) = answered else {
            return Ok(false);
        };
        self.stats.count(Read::CacheHitChunks, hits);
        self.stats.count(Read::FaultedBytes, length);
        if kind.is_guest() {
            self.check_trigger(object, offset, length);
        }
        Ok(true)
    }

    /// Answers a held read made outside any serve: where flights of the object's table meet it
    /// (a run fetched for another read, its cache write behind it), from their delivered bytes
    /// and the cache for the rest; else from the cache alone. The flights are found under two
    /// locks and nothing else: no file is opened and no read waits. A guest's read that takes bytes
    /// of a window asked ahead has reached it, as one that waits on it has.
    fn read_flown_now(
        self: &Arc<Self>,
        object: &ObjectRef,
        offset: u64,
        buf: &mut [u8],
        kind: ReadKind,
    ) -> Option<u64> {
        let span = object.chunk_span(offset, buf.len() as u64);
        let meeting = self.flights_meeting(object, &span);
        if meeting.is_empty() {
            return self.read_cached_now(object, offset, buf);
        }
        let flights: Vec<&Arc<Flight>> = meeting.iter().collect();
        let hits = self.read_delivered(object, offset, buf, &flights)?;
        if kind.is_guest() {
            let entry = self.entry(object);
            for flight in &meeting {
                self.reached(object, &entry, flight);
            }
        }
        Some(hits)
    }

    /// The flights of `object`'s table whose runs meet chunks `span`; none where the broker
    /// keeps no entry of the object. Takes no entry it does not keep.
    fn flights_meeting(&self, object: &ObjectRef, span: &Range<u64>) -> Vec<Arc<Flight>> {
        let entry = self
            .objects
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&object.name)
            .cloned();
        let Some(entry) = entry else {
            return Vec::new();
        };
        entry.lock().meeting(span)
    }

    /// Answers a read from the sparse cache without waiting on the disk: a self-checked
    /// object's chunks known present, else every chunk the cache records present, each checked.
    /// Answers the chunks it read, which its caller counts as hits, or `None` where it declined.
    fn read_cached_now(&self, object: &ObjectRef, offset: u64, buf: &mut [u8]) -> Option<u64> {
        let span = object.chunk_span(offset, buf.len() as u64);
        let read = self.read_known(object, offset, buf, true)
            || self.read_recorded(object, offset, buf, span.clone());
        read.then_some(span.end - span.start)
    }

    /// Answers a read from `flights` (those a guest's warm handed back, or those of the object's
    /// table): each part the flights delivered is copied from them, and each part none holds is
    /// read as a held read reads the cache. Answers the cache's chunks it read, or `None` where a part is in neither; a
    /// withdrawn run serves nothing. Waits on nothing.
    fn read_delivered(
        &self,
        object: &ObjectRef,
        offset: u64,
        buf: &mut [u8],
        flights: &[&Arc<Flight>],
    ) -> Option<u64> {
        let end = offset + buf.len() as u64;
        let mut at = offset;
        let mut hits = 0;
        while at < end {
            let from = (at - offset) as usize;
            let copied = flights
                .iter()
                .map(|flight| flight.copy_kept(at, &mut buf[from..]))
                .find(|copied| *copied > 0);
            if let Some(copied) = copied {
                at += copied as u64;
                continue;
            }
            // No flight holds these bytes: the cache answers them, up to where a flight starts.
            let stop = flights
                .iter()
                .map(|flight| flight.start())
                .filter(|start| *start > at)
                .min()
                .map_or(end, |start| start.min(end));
            hits += self.read_cached_now(object, at, &mut buf[from..(stop - offset) as usize])?;
            at = stop;
        }
        Some(hits)
    }

    /// Answers a read whose every chunk the cache records present, checking each, from an entry
    /// open now and without waiting on the disk; declines, clearing nothing, when the entry is
    /// not open, a read would wait, or a chunk is absent or fails its check. Its caller counts
    /// the hits.
    fn read_recorded(
        &self,
        object: &ObjectRef,
        offset: u64,
        buf: &mut [u8],
        span: Range<u64>,
    ) -> bool {
        let Some(cache) = &self.cache else {
            return false;
        };
        let records = match cache.records_now(object, span.clone()) {
            Ok(Some(records)) => records,
            Ok(None) => return false,
            Err(_) => {
                self.stats.count(Read::CacheReadErrors, 1);
                return false;
            }
        };
        if !records.iter().all(ChunkRecord::is_present) {
            return false;
        }
        let read = |at: u64, into: &mut [u8]| match cache.read_now(object, at, into) {
            Ok(read) => read,
            Err(_) => {
                self.stats.count(Read::CacheReadErrors, 1);
                false
            }
        };
        if records
            .iter()
            .all(|r| matches!(r, ChunkRecord::FormatChecked))
        {
            if !read(offset, buf) {
                return false;
            }
        } else {
            let (run_start, run_len) = object.byte_span(&span);
            let mut scratch = Encoded::with_len(run_len as usize);
            if !read(run_start, &mut scratch) {
                return false;
            }
            for (chunk, record) in span.clone().zip(&records) {
                let (chunk_start, chunk_len) = object.byte_span(&(chunk..chunk + 1));
                let from = (chunk_start - run_start) as usize;
                let bytes = &scratch[from..from + chunk_len as usize];
                if record.check(bytes).is_err() {
                    return false;
                }
            }
            copy_into(buf, offset, run_start, &scratch);
        }
        true
    }

    /// Answers what the sparse cache holds of `lacks.missing`, checking each chunk.
    fn look(&self, object: &ObjectRef, offset: u64, buf: &mut [u8], lacks: &mut Lacks) {
        let Some(cache) = &self.cache else {
            return;
        };
        let (Some(&first), Some(&last)) = (lacks.missing.first(), lacks.missing.last()) else {
            return;
        };
        let records = match cache.records(object, first..last + 1) {
            Ok(records) => records,
            Err(_) => {
                self.stats.count(Read::CacheReadErrors, 1);
                return;
            }
        };
        let present = |chunk: u64| {
            records
                .get((chunk - first) as usize)
                .is_some_and(|r| r.is_present())
        };
        let read_end = offset + buf.len() as u64;
        let missing = std::mem::take(&mut lacks.missing);
        let mut i = 0;
        while i < missing.len() {
            let chunk = missing[i];
            if !present(chunk) {
                self.stats.count(Read::CacheMissChunks, 1);
                lacks.missing.push(chunk);
                i += 1;
                continue;
            }
            let mut j = i;
            while j + 1 < missing.len()
                && missing[j + 1] == missing[j] + 1
                && present(missing[j + 1])
            {
                j += 1;
            }
            let run = missing[i]..missing[j] + 1;
            let (run_start, run_len) = object.byte_span(&run);
            let self_checked = run
                .clone()
                .all(|c| matches!(records[(c - first) as usize], ChunkRecord::FormatChecked));
            if self_checked {
                // The format checks these bytes itself: read straight into the caller's buffer.
                let lo = run_start.max(offset);
                let hi = (run_start + run_len).min(read_end);
                let target = &mut buf[(lo - offset) as usize..(hi - offset) as usize];
                if cache.read(object, lo, target).is_err() {
                    self.stats.count(Read::CacheReadErrors, 1);
                    lacks.missing.extend(run);
                } else {
                    self.stats.count(Read::CacheHitChunks, run.end - run.start);
                }
                i = j + 1;
                continue;
            }
            let mut scratch = Encoded::with_len(run_len as usize);
            if cache.read(object, run_start, &mut scratch).is_err() {
                self.stats.count(Read::CacheReadErrors, 1);
                lacks.missing.extend(run);
                i = j + 1;
                continue;
            }
            for chunk in run {
                let (chunk_start, chunk_len) = object.byte_span(&(chunk..chunk + 1));
                let from = (chunk_start - run_start) as usize;
                let bytes = &scratch[from..from + chunk_len as usize];
                let record = records[(chunk - first) as usize];
                if record.check(bytes).is_err() {
                    // Local disk corruption: the record is cleared and the chunk fetched again.
                    self.stats.count(Read::CacheCorruptChunks, 1);
                    self.clear_cache(object, chunk..chunk + 1);
                    lacks.missing.push(chunk);
                    lacks.repair.push(chunk);
                    continue;
                }
                self.stats.count(Read::CacheHitChunks, 1);
                copy_into(buf, offset, chunk_start, bytes);
            }
            i = j + 1;
        }
    }

    /// [`BrokerInner::look`] where `looks` has it: each may wait on the disk, so none runs on an
    /// async worker.
    async fn look_again(
        self: &Arc<Self>,
        object: &ObjectRef,
        offset: u64,
        buf: &mut [u8],
        lacks: &mut Lacks,
        looks: &Looks,
    ) -> Result<()> {
        let (looked, taken) = match looks {
            Looks::Here => {
                self.look(object, offset, buf, lacks);
                return Ok(());
            }
            Looks::Lane => {
                let (inner, object) = (Arc::clone(self), *object);
                let (mut owned, mut taken) = (buf.to_vec(), std::mem::take(lacks));
                self.engine
                    .waiting_reads
                    .run(&self.runtime, move || {
                        inner.look(&object, offset, &mut owned, &mut taken);
                        (owned, taken)
                    })
                    .await
                    .ok_or_else(|| RuntimeGoneSnafu.build())?
            }
            Looks::Asker(asks) => {
                let (answer, answered) = tokio::sync::oneshot::channel();
                asks.send(Asked::Look {
                    buf: buf.to_vec(),
                    lacks: std::mem::take(lacks),
                    answer,
                })
                .map_err(|_| RuntimeGoneSnafu.build())?;
                answered.await.map_err(|_| RuntimeGoneSnafu.build())?
            }
        };
        buf.copy_from_slice(&looked);
        *lacks = taken;
        Ok(())
    }

    /// A guest's cache hit in the window of an armed trigger asks the window after it.
    fn check_trigger(self: &Arc<Self>, object: &ObjectRef, offset: u64, length: u64) {
        let entry = self.entry(object);
        if let Some(t) = entry.fire(&object.chunk_span(offset, length)) {
            self.stats.count(Read::ReadaheadsReached, 1);
            self.ask_ahead(object, &entry, t.from, t.window);
        }
    }

    /// Tells the flights a read waits for who waits, every one before it waits for the first: a
    /// second one still in the background's queue would else begin only once the first was here.
    fn tell_who_waits(
        self: &Arc<Self>,
        object: &ObjectRef,
        entry: &Arc<ObjectEntry>,
        kind: ReadKind,
        waits: &[(Reading, bool)],
    ) {
        for flight in waits.iter().map(|(reading, _)| reading.flight()) {
            match kind {
                ReadKind::Startup { urgent } => flight.join_start(urgent),
                ReadKind::Guest => {
                    flight.join_guest();
                    self.reached(object, entry, flight);
                }
                ReadKind::Fill => {}
            }
        }
    }

    /// A guest reached `flight`: where it is a window asked ahead that nobody had reached, the
    /// next one is asked.
    fn reached(self: &Arc<Self>, object: &ObjectRef, entry: &Arc<ObjectEntry>, flight: &Flight) {
        let next = match (flight.reach(), flight.ahead()) {
            (Some(window), _) => Some((flight.run().end, window)),
            // It ended before anyone came, and left its trigger.
            (None, Some(_)) => (entry.fire(&flight.run())).map(|left| (left.from, left.window)),
            (None, None) => None,
        };
        if let Some((from, window)) = next {
            self.stats.count(Read::ReadaheadsReached, 1);
            self.ask_ahead(object, entry, from, window);
        }
    }

    /// Answers the rest of a read from flights, joining or claiming them.
    async fn read_rest(
        self: &Arc<Self>,
        object: &ObjectRef,
        offset: u64,
        buf: &mut [u8],
        kind: ReadKind,
        lacks: &mut Lacks,
        looks: &Looks,
    ) -> Result<()> {
        let entry = self.entry(object);
        let since = Instant::now();
        let mut deadline = since + self.settings.waits(kind);
        let _blocked = kind
            .is_guest()
            .then(|| self.engine.scheduler.guest_blocked());
        let read_end = offset + buf.len() as u64;
        let mut first_look = true;
        for _ in 0..MAX_LOOKS {
            // A read whose bytes all came looks no more: a look may wait behind the reads of the disk.
            if !first_look && !lacks.missing.is_empty() {
                lacks.released = entry.released();
                self.look_again(object, offset, buf, lacks, looks).await?;
            }
            first_look = false;
            if lacks.missing.is_empty() {
                return Ok(());
            }
            let claimed = self.claim(object, &entry, kind, lacks, read_end);
            let (joins, claims, ahead) = match claimed {
                Claimed::Retry => {
                    // A flight was released since the look: look again before fetching.
                    continue;
                }
                Claimed::Flights {
                    joins,
                    claims,
                    ahead,
                } => (joins, claims, ahead),
            };
            for (flight, lacks_end, ahead_window) in &claims {
                self.spawn_fetch(object, &entry, flight, kind, *lacks_end, *ahead_window);
            }
            if let Some((from, window)) = ahead {
                self.ask_ahead(object, &entry, from, window);
            }
            let waits = own_and_joined(joins, claims);
            self.tell_who_waits(object, &entry, kind, &waits);
            for (reading, own) in waits {
                let flight = Arc::clone(reading.flight());
                let start = flight.start().max(offset);
                let end = (flight.start() + flight.len()).min(read_end);
                let waited = if reading.is_late() {
                    Some(Some(FlightEnd::Withdrawn))
                } else if kind.is_guest() {
                    self.guest_bytes(&entry, &flight, end, deadline).await
                } else {
                    run_end(&flight, &mut deadline, self.settings.waits(kind)).await
                };
                let Some(end_state) = waited else {
                    return DeadlineExceededSnafu {
                        object: object.name.to_string(),
                        after: since.elapsed(),
                    }
                    .fail();
                };
                let target = &mut buf[(start - offset) as usize..(end - offset) as usize];
                let copied = flight.copy_out(start, target) as u64;
                match end_state {
                    Some(FlightEnd::Withdrawn) => {
                        // It is in the table until a write that ran is over, and cleared then.
                        let _ = tokio::time::timeout_at(deadline, flight.wait_write()).await;
                        continue;
                    }
                    Some(FlightEnd::Failed(reason) | FlightEnd::Refused(reason))
                        if copied < end - start && self.fails_with(&flight, own) =>
                    {
                        return UnavailableSnafu {
                            object: object.name.to_string(),
                            reason: reason.to_string(),
                        }
                        .fail();
                    }
                    // The bytes that came stand; what is missing is this read's to fetch.
                    _ => {}
                }
                if copied == end - start {
                    reading.served();
                    let done = object.chunk_span(start, end - start);
                    lacks.missing.retain(|c| !done.contains(c));
                    lacks.repair.retain(|c| !done.contains(c));
                }
            }
        }
        if lacks.missing.is_empty() {
            return Ok(());
        }
        UnavailableSnafu {
            object: object.name.to_string(),
            reason: "its chunks were withdrawn on every look",
        }
        .fail()
    }

    /// See [`RangeBroker::warm`] and [`RangeBroker::warm_guest`]: a guest's warm answers the
    /// flights whose bytes it waited for; any other answers none.
    async fn warm(
        self: &Arc<Self>,
        object: &ObjectRef,
        offset: u64,
        length: u64,
        kind: ReadKind,
    ) -> Result<Delivered> {
        let end = object.extent_of(offset, length)?.end;
        let guest = kind.is_guest();
        let mut delivered = Delivered::default();
        if length == 0 || (self.cache.is_none() && !guest) {
            return Ok(delivered);
        }
        let span = object.chunk_span(offset, length);
        let (span_start, span_len) = object.byte_span(&span);
        let span_end = (span_start + span_len).max(end);
        let entry = self.entry(object);
        let since = Instant::now();
        let mut deadline = since + self.settings.waits(kind);
        // A guest's warm is a guest blocked on its read.
        let _blocked = guest.then(|| self.engine.scheduler.guest_blocked());
        // Only a fill's warm waits for its runs' cache writes: its whole copy of the entry reads
        // their records. Other background work waits for the whole run and no more; a held read
        // takes a run's bytes from its flight until the run is written.
        let stores = matches!(kind, ReadKind::Fill);
        let mut unstored_looks = 0;
        for _ in 0..MAX_LOOKS {
            let released = entry.released();
            let mut missing = match self.absent_for_warm(object, span.clone()).await {
                Missing::Held => return Ok(delivered),
                Missing::Chunks(missing) => missing,
            };
            // Chunks a flight already handed back holds are not asked again.
            missing.retain(|chunk| !delivered.fetches(&object.name, *chunk));
            if missing.is_empty() {
                return Ok(delivered);
            }
            let lacks = Lacks {
                missing,
                repair: Vec::new(),
                released,
            };
            let (joins, claims) = match self.claim(object, &entry, kind, &lacks, span_end) {
                Claimed::Retry => continue,
                Claimed::Flights { joins, claims, .. } => (joins, claims),
            };
            for (flight, lacks_end, window) in &claims {
                self.spawn_fetch(object, &entry, flight, kind, *lacks_end, *window);
            }
            let mut withdrawn = false;
            let mut unstored = false;
            let past_deadline = || {
                DeadlineExceededSnafu {
                    object: object.name.to_string(),
                    after: since.elapsed(),
                }
                .build()
            };
            let waits = own_and_joined(joins, claims);
            self.tell_who_waits(object, &entry, kind, &waits);
            for (reading, own) in waits {
                let flight = Arc::clone(reading.flight());
                // A guest waits only for the bytes it lacks; background work for the whole run.
                let waited = if reading.is_late() {
                    Some(Some(FlightEnd::Withdrawn))
                } else if guest {
                    let until = end.min(flight.start() + flight.len());
                    self.guest_bytes(&entry, &flight, until, deadline).await
                } else {
                    run_end(&flight, &mut deadline, self.settings.waits(kind)).await
                };
                match waited {
                    None => return Err(past_deadline()),
                    Some(None | Some(FlightEnd::Complete)) => reading.served(),
                    Some(Some(FlightEnd::Withdrawn | FlightEnd::Lost)) => {
                        let _ = tokio::time::timeout_at(deadline, flight.wait_write()).await;
                        withdrawn = true;
                        continue;
                    }
                    Some(Some(FlightEnd::Failed(_) | FlightEnd::Refused(_)))
                        if !self.fails_with(&flight, own) =>
                    {
                        withdrawn = true;
                        continue;
                    }
                    Some(Some(FlightEnd::Failed(reason) | FlightEnd::Refused(reason))) => {
                        return UnavailableSnafu {
                            object: object.name.to_string(),
                            reason: reason.to_string(),
                        }
                        .fail();
                    }
                }
                if guest {
                    // Its read takes the bytes from the flight, written to the cache yet or not.
                    delivered.push(object.name, flight);
                    continue;
                }
                if !stores {
                    continue;
                }
                // A fill's warm answers once the run is in the cache: its whole copy finds it.
                if tokio::time::timeout_at(deadline, flight.written())
                    .await
                    .is_err()
                {
                    return Err(past_deadline());
                }
                if flight.end() == Some(FlightEnd::Withdrawn) {
                    let _ = tokio::time::timeout_at(deadline, flight.wait_write()).await;
                    withdrawn = true;
                } else if !flight.stored() {
                    unstored = true;
                }
            }
            if withdrawn {
                continue;
            }
            if !unstored {
                return Ok(delivered);
            }
            // A run it waited for is not in the cache (a guest's run that found no write-behind
            // room, or a write that failed): it looks again and claims what is still missing.
            unstored_looks += 1;
            if unstored_looks > UNSTORED_LOOKS {
                return UnavailableSnafu {
                    object: object.name.to_string(),
                    reason: "its runs were not written to the cache",
                }
                .fail();
            }
        }
        UnavailableSnafu {
            object: object.name.to_string(),
            reason: "its chunks were withdrawn on every look",
        }
        .fail()
    }

    /// What a warm of chunks `span` must fetch: answered where the warm runs from what the
    /// process knows without waiting; otherwise it waits for the one look for the object and
    /// answers again, and where the look's records left memory again it looks at its own span
    /// under a look permit. A look that fails counts the chunks absent. Reads no byte.
    async fn absent_for_warm(self: &Arc<Self>, object: &ObjectRef, span: Range<u64>) -> Missing {
        if let Some(missing) = self.absent_now(object, span.clone()) {
            return missing;
        }
        self.look_for(object).await;
        if let Some(missing) = self.absent_now(object, span.clone()) {
            return missing;
        }
        let (inner, owned, all) = (Arc::clone(self), *object, span.clone());
        self.engine
            .looks
            .run(&self.runtime, move || inner.look_span(&owned, span))
            .await
            .unwrap_or_else(|| Missing::Chunks(all.collect()))
    }

    /// What a warm of chunks `span` must fetch, from what the process knows without opening a
    /// file or waiting: chunks known present, records read without waiting from an entry open now
    /// or found absent a moment ago, complete files open now or found absent. `None` where it
    /// cannot tell.
    fn absent_now(&self, object: &ObjectRef, span: Range<u64>) -> Option<Missing> {
        let cached = match &self.cache {
            None => Some(span.clone().collect::<Vec<u64>>()),
            Some(cache) if object.self_checked && cache.known_present(object, span.clone()) => {
                Some(Vec::new())
            }
            Some(cache) => match cache.records_now(object, span.clone()) {
                Ok(Some(records)) => Some(
                    span.zip(records)
                        .filter(|(_, record)| !record.is_present())
                        .map(|(chunk, _)| chunk)
                        .collect(),
                ),
                Ok(None) => None,
                Err(_) => {
                    // A cache that cannot be read is a miss: the warm fetches the chunks.
                    self.stats.count(Read::CacheReadErrors, 1);
                    Some(span.collect())
                }
            },
        };
        if cached.as_ref().is_some_and(Vec::is_empty) {
            return cached.map(Missing::Chunks);
        }
        let mut known = true;
        for complete in &self.complete {
            match complete.known_now(object) {
                Some(true) => return Some(Missing::Held),
                Some(false) => {}
                None => known = false,
            }
        }
        cached.filter(|_| known).map(Missing::Chunks)
    }

    /// The one look for `object`, which every warm of it waits for: on a blocking thread of the
    /// broker's runtime under one of the process's look permits, it opens what holds the object
    /// (a complete store's file, the sparse cache's entry) and reads the whole entry's records,
    /// which then answer without waiting. A look queues behind no cache write and no read that
    /// may wait, and none of those behind a look.
    async fn look_for(self: &Arc<Self>, object: &ObjectRef) {
        let (inner, owned) = (Arc::clone(self), *object);
        self.engine
            .looking
            .run(object.name, || async move {
                let _ = self
                    .engine
                    .looks
                    .run(&self.runtime, move || inner.look_whole(&owned))
                    .await;
            })
            .await;
    }

    /// See [`BrokerInner::look_for`]; may wait on the disk.
    fn look_whole(&self, object: &ObjectRef) {
        if self.complete.iter().any(|complete| complete.holds(object)) {
            return;
        }
        if let Some(cache) = &self.cache
            && cache.records(object, 0..object.chunks()).is_err()
        {
            self.stats.count(Read::CacheReadErrors, 1);
        }
    }

    /// What a warm of chunks `span` must fetch, looking where it must: a complete store's file
    /// and the sparse cache's records of the span; every chunk where the records cannot be read.
    /// May wait on the disk.
    fn look_span(&self, object: &ObjectRef, span: Range<u64>) -> Missing {
        if self.complete.iter().any(|complete| complete.holds(object)) {
            return Missing::Held;
        }
        let Some(cache) = &self.cache else {
            return Missing::Chunks(span.collect());
        };
        if object.self_checked && cache.known_present(object, span.clone()) {
            return Missing::Chunks(Vec::new());
        }
        Missing::Chunks(match cache.records(object, span.clone()) {
            Ok(records) => span
                .zip(records)
                .filter(|(_, record)| !record.is_present())
                .map(|(chunk, _)| chunk)
                .collect(),
            Err(_) => {
                self.stats.count(Read::CacheReadErrors, 1);
                span.collect()
            }
        })
    }

    /// Joins the flights that hold `lacks`, and claims runs for the chunks no flight holds.
    fn claim(
        &self,
        object: &ObjectRef,
        entry: &Arc<ObjectEntry>,
        kind: ReadKind,
        lacks: &Lacks,
        read_end: u64,
    ) -> Claimed {
        let rules = self.settings.rules();
        let widen = kind.is_guest() && self.settings.kind.widens();
        let (Some(&miss), Some(&last)) = (lacks.missing.first(), lacks.missing.last()) else {
            return Claimed::Flights {
                joins: Vec::new(),
                claims: Vec::new(),
                ahead: None,
            };
        };
        let chunks = object.chunks();
        // The widening's plan and the records of the chunks it would add, read before the lock.
        let mut widening = None;
        let mut tail_present = Vec::new();
        let mut budget = None;
        if widen && !lacks.repair.contains(&last) {
            let mut plan = entry.streams.lock().plan(miss, last + 1, rules);
            plan.end = plan.end.min(chunks);
            plan.base_end = plan.base_end.min(plan.end);
            if plan.doubled && plan.end > plan.base_end {
                budget = self
                    .engine
                    .window_budget
                    .try_take((plan.end - plan.base_end) * CHUNK);
                if budget.is_none() {
                    // The stream goes on in first windows, which take no room.
                    self.stats.count(Read::WindowsCut, 1);
                    plan.end = plan.base_end;
                } else {
                    self.stats.count(Read::WindowsDoubled, 1);
                }
            }
            if plan.end > last + 1 {
                // The look that never waits: the read's own look opened the entry. What it cannot
                // tell stops the widening at the read's own chunks.
                tail_present = match &self.cache {
                    Some(cache) => match cache.records_now(object, last + 1..plan.end) {
                        Ok(Some(records)) => records.iter().map(|r| r.is_present()).collect(),
                        Ok(None) | Err(_) => vec![true; (plan.end - last - 1) as usize],
                    },
                    None => vec![false; (plan.end - last - 1) as usize],
                };
            }
            widening = Some(plan);
        }
        let max_chunks = (self.settings.max_request_bytes / CHUNK).max(1);
        let mut flights = entry.lock();
        let mut joins: Vec<Arc<Flight>> = Vec::new();
        let mut uncovered: Vec<Range<u64>> = Vec::new();
        for &chunk in &lacks.missing {
            match flights.covering(chunk) {
                Some(flight) => {
                    if !joins.iter().any(|f| f.id() == flight.id()) {
                        joins.push(Arc::clone(flight));
                    }
                }
                None => match uncovered.last_mut() {
                    Some(run) if run.end == chunk => run.end += 1,
                    _ => uncovered.push(chunk..chunk + 1),
                },
            }
        }
        if (uncovered.iter()).any(|run| flights.left_since(lacks.released, run)) {
            return Claimed::Retry;
        }
        let mut claims = Vec::new();
        let mut ahead = None;
        let count = uncovered.len();
        for (index, run) in uncovered.into_iter().enumerate() {
            let mut end = run.end;
            let mut widened = None;
            if index + 1 == count
                && run.end == last + 1
                && let Some(plan) = &widening
            {
                while end < plan.end
                    && !tail_present
                        .get((end - last - 1) as usize)
                        .copied()
                        .unwrap_or(true)
                    && flights.covering(end).is_none()
                    && !flights.left_since(lacks.released, &(end..end + 1))
                {
                    end += 1;
                }
                widened = Some(*plan);
                // What the run was cut by is not brought into memory.
                if let Some(room) = &mut budget {
                    room.shrink_to(end.saturating_sub(plan.base_end) * CHUNK);
                }
            }
            let mut piece_start = run.start;
            while piece_start < end {
                let piece_end = (piece_start + max_chunks).min(end);
                let piece = piece_start..piece_end;
                let (start, len) = object.byte_span(&piece);
                let id = self.engine.next_flight.fetch_add(1, Ordering::Relaxed);
                let flight = Flight::new(id, piece, start, len, kind.is_guest(), None);
                let flight = Arc::new(flight.owned_by(self.id));
                flights.insert(&flight);
                self.stats.count(Read::Flights, 1);
                claims.push((flight, read_end.min(start + len), None));
                piece_start = piece_end;
            }
            if let Some(plan) = widened {
                (entry.streams.lock()).record(&plan, miss, end, entry.rules(rules));
                if plan.doubled && self.settings.readahead {
                    if self.settings.readahead_percent == 0 {
                        ahead = Some((end, end - miss));
                    } else if let Some(last) = claims.last_mut() {
                        last.2 = Some(end - miss);
                    }
                }
            }
        }
        if let Some((flight, _, _)) = claims.last() {
            flight.hold_budget(budget);
        }
        self.stats
            .count(Read::SingleFlightWaits, joins.len() as u64);
        Claimed::Flights {
            joins,
            claims,
            ahead,
        }
    }

    /// Asks the window from `from`, which follows one of `last_window` chunks, as a background
    /// flight: twice as long as the stream's last window. It ends at the object's end and at the
    /// first chunk the cache holds or another flight fetches. It takes its share of the window
    /// budget once it has its place ([`BrokerInner::pay_ahead`]). Asks nothing where no stream ends
    /// at `from`, or nobody holds the broker any more.
    pub(crate) fn ask_ahead(
        self: &Arc<Self>,
        object: &ObjectRef,
        entry: &Arc<ObjectEntry>,
        from: u64,
        last_window: u64,
    ) {
        let chunks = object.chunks();
        if from >= chunks || last_window == 0 || self.retired.is_retired() {
            return;
        }
        let rules = self.settings.rules();
        // A window is one request, and no longer than what is looked up here.
        let most = (self.settings.max_request_bytes / CHUNK).max(1);
        let reach = (last_window * 2).min(rules.max.max(rules.first)).min(most);
        let released = entry.released();
        let mut end = (from + reach).min(chunks);
        if let Some(cache) = &self.cache {
            // The look that never waits: a window it cannot tell of is not asked.
            let Ok(Some(records)) = cache.records_now(object, from..end) else {
                return;
            };
            if let Some(present) = records.iter().position(|r| r.is_present()) {
                end = from + present as u64;
            }
        }
        if end <= from {
            return;
        }
        let flight = {
            let mut flights = entry.lock();
            if flights.left_since(released, &(from..end)) {
                // One of its chunks may have come since the records were read: not asked.
                return;
            }
            // Locked after the flights, as a claim does.
            let mut streams = entry.streams.lock();
            let Some((stream, next)) = streams.next_window(from, rules) else {
                return;
            };
            let window = next.min(reach);
            end = end.min(from + window);
            let mut stop = from;
            while stop < end && flights.covering(stop).is_none() {
                stop += 1;
            }
            if stop == from {
                return;
            }
            let (start, len) = object.byte_span(&(from..stop));
            let id = self.engine.next_flight.fetch_add(1, Ordering::Relaxed);
            let flight = Flight::new(id, from..stop, start, len, false, Some(window));
            let flight = Arc::new(flight.owned_by(self.id));
            flights.insert(&flight);
            // Before anyone can join it: who joins it asks the window after the stream's end.
            streams.record_ahead(stream, stop, window);
            flight
        };
        self.stats.count(Read::Flights, 1);
        self.stats.count(Read::Readaheads, 1);
        self.fetch_ahead(object, entry, &flight);
    }

    fn fetch_ahead(
        self: &Arc<Self>,
        object: &ObjectRef,
        entry: &Arc<ObjectEntry>,
        flight: &Arc<Flight>,
    ) {
        let kind = ReadKind::Startup { urgent: false };
        let lacks_end = flight.start() + flight.len();
        self.spawn_fetch(object, entry, flight, kind, lacks_end, None);
    }

    /// Takes the share of the window budget of `job`'s window, one asked ahead that has its place
    /// now: while it waited it held no byte. With no room the first window goes in its place, which
    /// takes none, and this answers false: `job` is over, and who joined it looks again.
    pub(crate) fn pay_ahead(self: &Arc<Self>, job: &FetchJob) -> bool {
        let flight = &job.flight;
        let first = self.settings.rules().first.max(1);
        let run = flight.run();
        if flight.ahead().is_none() || run.end - run.start <= first {
            return true;
        }
        if let Some(room) = self.engine.window_budget.try_take(flight.len()) {
            flight.hold_budget(Some(room));
            return true;
        }
        let cut = run.start..run.start + first;
        let (start, len) = job.object.byte_span(&cut);
        let id = self.engine.next_flight.fetch_add(1, Ordering::Relaxed);
        let next = Flight::new(id, cut, start, len, false, Some(first));
        let next = Arc::new(next.owned_by(self.id));
        if job.entry.narrow(flight, &next, first) {
            self.stats.count(Read::WindowsCut, 1);
            self.fetch_ahead(&job.object, &job.entry, &next);
        }
        false
    }

    pub(crate) fn spawn_fetch(
        self: &Arc<Self>,
        object: &ObjectRef,
        entry: &Arc<ObjectEntry>,
        flight: &Arc<Flight>,
        kind: ReadKind,
        lacks_end: u64,
        ahead_window: Option<u64>,
    ) {
        let job = FetchJob {
            broker: Arc::clone(self),
            entry: Arc::clone(entry),
            object: ObjectRef {
                self_checked: object.self_checked || entry.is_format_checked(),
                ..*object
            },
            flight: Arc::clone(flight),
            kind,
            lacks_end,
            ahead_window,
        };
        self.runtime.spawn(fetch::run(job));
    }

    /// The sources one fetch of `object` may ask: the admitted ones, then the peers that hold it,
    /// in the order the provider choice asks them.
    pub(crate) fn sources_for(
        &self,
        object: &ObjectRef,
        background: bool,
        seed: u64,
    ) -> Vec<SourceSlot> {
        let mut slots: Vec<SourceSlot> = self
            .sources
            .iter()
            .map(|source| SourceSlot {
                source: Arc::clone(source),
                provider: None,
                seeded: false,
            })
            .collect();
        let Some(peers) = &self.peers else {
            return slots;
        };
        // Holders are known by a digest: that of the chain the broker reads, else the object's own.
        // One named by assignment has none.
        let Some(digest) = self.settings.holder_source.or(object.name.content()) else {
            return slots;
        };
        let now = Instant::now();
        let holders = {
            let mut discovery = self.engine.discovery.lock();
            discovery.look_seeded(&digest, now, || crate::discovery::Interest {
                digest,
                kind: crate::discovery::InterestKind::Manifest,
                blob: object.name.to_string(),
                tenant: self.settings.tenant,
                artifact: self.settings.artifact,
            })
        };
        let records: Vec<Arc<ProviderRecord>> = holders
            .iter()
            .map(|(h, _)| {
                self.engine
                    .providers
                    .record(&h.endpoint.provider(), h.weight)
            })
            .collect();
        let order = ProviderChoice::new(seed).order(&records, background, now);
        for index in order {
            if records[index].lacks(&object.name, now) {
                continue;
            }
            let (holder, seeded) = &holders[index];
            if let Some(source) = peers.source(holder) {
                slots.push(SourceSlot {
                    source,
                    provider: Some(Arc::clone(&records[index])),
                    seeded: *seeded,
                });
            }
        }
        slots
    }

    /// Arms the trigger of a window ahead that closed with no guest joined.
    pub(crate) fn arm_trigger(&self, entry: &ObjectEntry, flight: &Flight) {
        let Some(window) = flight.ahead() else {
            return;
        };
        let run = flight.run();
        let trigger = Trigger {
            at: run.start,
            from: run.end,
            window,
        };
        entry.arm(trigger, entry.rules(self.settings.rules()).streams);
    }

    /// Waits until the bytes of `flight` up to object offset `until` arrived, or it ended without
    /// them; the outer `None` where `deadline` came first. A guest does not depend on the sources
    /// of another backing: where a flight of another broker brings no byte for the time of one
    /// attempt, the guest withdraws it, and whoever lacks its run looks again.
    async fn guest_bytes(
        &self,
        entry: &ObjectEntry,
        flight: &Arc<Flight>,
        until: u64,
        deadline: Instant,
    ) -> Option<Option<FlightEnd>> {
        if flight.owner() == self.id {
            return (tokio::time::timeout_at(deadline, flight.wait_for(until)).await).ok();
        }
        loop {
            let delivered = flight.delivered();
            let silent = Instant::now() + self.settings.attempt_timeout;
            let waited =
                tokio::time::timeout_at(deadline.min(silent), flight.wait_for(until)).await;
            if let Ok(end) = waited {
                return Some(end);
            }
            if Instant::now() >= deadline {
                return None;
            }
            if flight.delivered() == delivered && entry.release(flight) {
                flight.withdraw();
            }
        }
    }

    /// Whether a read fails with `flight`, which ended without its bytes: with one it claimed
    /// itself (`own`), and with one of this broker's that every source refused, since the read has
    /// the same sources. Any other failure is the failure of whoever fetched: that fetch may have
    /// spent its attempts before the read came, or asked with another broker's sources and
    /// credentials. The read then looks again and claims what it lacks, within its own deadline.
    fn fails_with(&self, flight: &Flight, own: bool) -> bool {
        match flight.end() {
            Some(FlightEnd::Refused(_)) => own || flight.owner() == self.id,
            Some(FlightEnd::Lost) => false,
            _ => own,
        }
    }
}

/// Waits until the running writes of `flights` are over, at most until `deadline`; answers whether
/// they are.
async fn are_written(flights: &[Arc<Flight>], deadline: Instant) -> bool {
    let all = async {
        for flight in flights {
            flight.wait_write().await;
        }
    };
    tokio::time::timeout_at(deadline, all).await.is_ok()
}

/// The flights a read waits for, each with whether the read claimed it. It waits on all of them
/// from here on, though it takes one after the other: none is given up meanwhile.
fn own_and_joined(
    joins: Vec<Arc<Flight>>,
    claims: Vec<(Arc<Flight>, u64, Option<u64>)>,
) -> Vec<(Reading, bool)> {
    let claims = claims.iter().map(|(flight, _, _)| (flight.read_by(), true));
    (joins.iter().map(|flight| (flight.read_by(), false)))
        .chain(claims)
        .collect()
}

impl Drop for BrokerInner {
    /// The broker's reads end: it lets go of every entry it held, so the node's eviction may take
    /// the cache entries no other broker reads.
    fn drop(&mut self) {
        let objects = self
            .objects
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        for (name, entry) in objects.iter() {
            entry.leave();
            if let Some(cache) = &self.cache {
                cache.let_go(name);
            }
        }
    }
}

/// How `flight` ended, `None` for a run that came whole; the outer `None` where `deadline` came
/// first. The wait lasts `within` from the flight's place on the wire: `deadline` moves while
/// the flight has none, and to `within` after it got one.
async fn run_end(
    flight: &Flight,
    deadline: &mut Instant,
    within: Duration,
) -> Option<Option<FlightEnd>> {
    loop {
        if let Ok(end) = tokio::time::timeout_at(*deadline, flight.wait_end()).await {
            return Some(match end {
                FlightEnd::Complete => None,
                other => Some(other),
            });
        }
        let until = flight.granted().unwrap_or_else(Instant::now) + within;
        if until <= Instant::now() {
            return None;
        }
        *deadline = until;
    }
}

fn copy_into(buf: &mut [u8], offset: u64, chunk_start: u64, bytes: &[u8]) {
    let read_end = offset + buf.len() as u64;
    let start = chunk_start.max(offset);
    let end = (chunk_start + bytes.len() as u64).min(read_end);
    if start >= end {
        return;
    }
    buf[(start - offset) as usize..(end - offset) as usize]
        .copy_from_slice(&bytes[(start - chunk_start) as usize..(end - chunk_start) as usize]);
}

#[cfg(test)]
#[path = "broker.test.rs"]
mod tests;
