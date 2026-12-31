//! The read engine's families: every count a broker keeps of its reads, by the kind of broker
//! that made it — `memory` (a memory device's), `rootfs` (a served disk's and its images') or
//! `fill` (a fill's or a file fetch's).
//!
//! Each family is sharded over 64 copies and keeps its three kinds' series in one shard's padded
//! line: a count is the same one relaxed add as before, and no lock.

use std::time::Duration;

use agentrun_metrics::{Collection, Counter, Gauge, Histogram, LabelSet, ShardedCounter};

use crate::broker::ReadStatsSnapshot;
use crate::object::BrokerKind;
use crate::scheduler::{BACKGROUND_CLASSES, FloorChange, RequestClass};

/// The copies each family keeps.
const SHARDS: usize = 64;

/// The kind of broker a read count belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "kind")]
pub enum ReadsKind {
    /// A memory device's broker.
    Memory,
    /// A served disk's broker, which its lower images' devices read through too.
    Rootfs,
    /// A fill's or a file fetch's broker.
    Fill,
}

impl ReadsKind {
    /// Every kind, in order.
    pub const ALL: [ReadsKind; 3] = [ReadsKind::Memory, ReadsKind::Rootfs, ReadsKind::Fill];
}

impl From<BrokerKind> for ReadsKind {
    fn from(kind: BrokerKind) -> Self {
        match kind {
            BrokerKind::Memory => ReadsKind::Memory,
            BrokerKind::Disk => ReadsKind::Rootfs,
            BrokerKind::Fill => ReadsKind::Fill,
        }
    }
}

/// A background class, as its floor is named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "class")]
pub(crate) enum FloorClass {
    Startup,
    MemoryFill,
    DiskFill,
    Publish,
}

/// Why the startup floor moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "why")]
pub(crate) enum FloorWhy {
    /// The origin showed no queue: it has room for more.
    Raise,
    /// Requests queued at the origin.
    Cut,
}

/// The source that a request asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "source")]
pub(crate) enum AskedSource {
    /// An origin: an object store, a directory or a registry.
    Origin,
    /// Another node.
    Peer,
}

/// A quantile of the busiest origin's recent times to a first byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "quantile")]
pub(crate) enum FirstByteQuantile {
    /// The p10: the startup floor's measure of an origin with no queue.
    #[label(value = "0.1")]
    P10,
    /// The p50: the startup floor's measure of a queue at the origin.
    #[label(value = "0.5")]
    P50,
    /// The p95: the tail.
    #[label(value = "0.95")]
    P95,
}

/// Whether the fetch that made a response buffer has ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "ended")]
pub(crate) enum BufferEnded {
    /// Its fetch still runs.
    #[label(value = "false")]
    No,
    /// Its fetch ended: the buffer outlives it, waiting for the run's cache write or a reader.
    #[label(value = "true")]
    Yes,
}

/// A write-behind room, as its bytes held are named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "class")]
pub(crate) enum WriteBehindClass {
    /// Guests' runs, written behind their reads or not at all.
    Guest,
    /// Background runs, each holding its fetch's place until written.
    Background,
}

/// A count a broker keeps of its reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Read {
    FaultedBytes,
    FetchedBytes,
    DiscardedBytes,
    LocalReads,
    LocalReadErrors,
    LocalDamaged,
    CacheHitChunks,
    CacheMissChunks,
    CacheCorruptChunks,
    CacheReadErrors,
    CacheWriteFailures,
    CacheWritesSkipped,
    Flights,
    SingleFlightWaits,
    SourceAttempts,
    SourceRetries,
    SourceFailures,
    Hedges,
    HedgesWon,
    LosersDrained,
    LosersCut,
    Readaheads,
    ReadaheadsReached,
    WindowsDoubled,
    WindowsCut,
    FetchesLeft,
    RacesHeldBack,
    Withdrawals,
    FormatFailures,
    FormatUnrecovered,
}

/// One read family: a count by kind.
type Family = ShardedCounter<SHARDS, ReadsKind, { ReadsKind::CARDINALITY }>;

/// The read engine's families; the remote process registers [`METRICS`] in its registry.
#[derive(Collection)]
#[metrics(prefix = "agentrun_remote_")]
pub struct EngineMetrics {
    /// Bytes asked of brokers.
    read_faulted_bytes_total: Family,
    /// Bytes fetched from remote sources and kept.
    fetched_bytes_total: Family,
    /// Bytes that a source sent and no flight kept: another source had brought them.
    discarded_bytes_total: Family,
    /// Reads answered from a complete local object.
    local_reads_total: Family,
    /// Reads of a complete local object that failed: each went on to the cache and the
    /// sources, and the object's file is no longer read by the process.
    local_read_errors_total: Family,
    /// Complete local objects let go because a span read from their file failed its format's
    /// check: the read again went to the cache and the sources.
    local_damaged_total: Family,
    /// Chunks answered from the sparse cache.
    cache_hit_chunks_total: Family,
    /// Chunks the sparse cache did not hold.
    cache_miss_chunks_total: Family,
    /// Cached chunks that failed their check and were fetched again.
    cache_corrupt_chunks_total: Family,
    /// Reads of the sparse cache that failed.
    cache_read_errors_total: Family,
    /// Writes to the sparse cache that failed.
    cache_write_failures_total: Family,
    /// Writes to the sparse cache skipped for want of room.
    cache_writes_skipped_total: Family,
    /// Flights started.
    flights_total: Family,
    /// Reads that joined a flight another read started.
    single_flight_waits_total: Family,
    /// Requests of remote sources.
    source_attempts_total: Family,
    /// Requests asked again.
    source_retries_total: Family,
    /// Fetches every source failed.
    source_failures_total: Family,
    /// Hedged requests.
    hedges_total: Family,
    /// Hedges whose bytes came before the silent request's.
    hedges_won_total: Family,
    /// Losing requests read to their end, so that their connections are used again.
    losers_drained_total: Family,
    /// Losing requests cancelled, each with its connection.
    losers_cut_total: Family,
    /// Readahead flights.
    readaheads_total: Family,
    /// Readahead flights whose window a guest reached; the others moved bytes that nobody read
    /// in time.
    readaheads_reached_total: Family,
    /// Windows that a stream widened past the first one, with room in the window budget.
    windows_doubled_total: Family,
    /// Doubled windows and windows ahead cut to the first window: the window budget had no room.
    windows_cut_total: Family,
    /// Fetches ended early because nobody waited for them any more.
    fetches_left_total: Family,
    /// Reads that asked one source and not two at once: the process races no more at a time.
    races_held_back_total: Family,
    /// Chunks a reader withdrew.
    withdrawals_total: Family,
    /// Spans whose bytes failed their format's check, each read again from one source at a time.
    format_failures_total: Family,
    /// Those that no source had bytes for which pass, or none in time.
    format_failures_unrecovered_total: Family,
    /// Source requests in flight, by class; demand counts those outside the ceiling too.
    pub(crate) scheduler_in_flight: Gauge<RequestClass, { RequestClass::CARDINALITY }>,
    /// Source requests waiting for a place, by class.
    pub(crate) scheduler_waiting: Gauge<RequestClass, { RequestClass::CARDINALITY }>,
    /// Source requests given a place, by class.
    pub(crate) scheduler_started_total: Counter<RequestClass, { RequestClass::CARDINALITY }>,
    /// Background requests promoted to demand because a guest came to wait on them.
    pub(crate) scheduler_promoted_total: Counter,
    /// Source requests that waited for a place.
    pub(crate) scheduler_queued_total: Counter,
    /// The background requests the startup, fill and publish classes share in flight.
    pub(crate) scheduler_budget: Gauge,
    /// The guest-blocking requests in flight under the ceiling.
    pub(crate) scheduler_demand_ceiling: Gauge,
    /// The window budget: the bytes doubled windows and windows ahead share on the wire.
    pub(crate) scheduler_window_budget_bytes: Gauge,
    /// The bytes of the window budget held now, in whole KiB.
    pub(crate) scheduler_window_held_bytes: Gauge,
    /// The bytes of each write-behind room held now (runs on their way to the sparse cache), in
    /// whole KiB.
    pub(crate) scheduler_write_behind_held_bytes:
        Gauge<WriteBehindClass, { WriteBehindClass::CARDINALITY }>,
    /// The floor of each background class: the places it may always take, budget permitting.
    pub(crate) scheduler_floor: Gauge<FloorClass, { FloorClass::CARDINALITY }>,
    /// Moves of the startup floor, by why: `raise` (no queue at the origin, so it has room) or
    /// `cut` (requests queued at the origin).
    pub(crate) scheduler_floor_changes_total: Counter<FloorWhy, { FloorWhy::CARDINALITY }>,
    /// Startup requests held at their floor, with budget left, because a guest was reading.
    scheduler_startup_floor_holds_total: Counter,
    /// The busiest origin's recent times to a first byte, by quantile, as the startup floor read
    /// them at its last tick; 0 until the origin has the samples a quantile needs.
    pub(crate) origin_first_byte_seconds:
        Gauge<FirstByteQuantile, { FirstByteQuantile::CARDINALITY }>,
    /// Response buffers fetches keep: the parts of responses a flight holds until its run is
    /// written and its last reader lets it go.
    pub(crate) fetch_response_buffers: Gauge,
    /// The bytes those buffers keep, by whether the fetch that made them has ended (`true`: the
    /// buffers outlive their requests).
    pub(crate) fetch_response_buffer_bytes: Gauge<BufferEnded, { BufferEnded::CARDINALITY }>,
    /// Requests of peers that only a seed names as holders (no hint does).
    peer_seeded_reads_total: Counter,
    /// Bytes fetched from peers and kept: the part of `fetched_bytes_total` that no origin sent.
    peer_fetched_bytes_total: Counter,
    /// Requests of peers that brought nothing or stopped in the middle, busy answers apart.
    peer_failed_reads_total: Counter,
    /// Requests of peers answered busy, by the peer or by the node itself past its grant.
    peer_busy_reads_total: Counter,
    /// Requests of peers that answered that they do not hold the object.
    peer_lacked_reads_total: Counter,
    /// Times a peer was left out of reads for a while because its requests failed.
    pub(crate) peer_cooldowns_total: Counter,
    /// Times a peer was asked only behind another source for a while, because it began to answer none
    /// of several reads in a row before that source had brought them whole.
    pub(crate) peer_outrun_total: Counter,
    /// From a request of a range to the head of its answer, by the source asked.
    #[metric(buckets = FIRST_BYTE_EDGES)]
    pub(crate) source_first_byte_seconds: Histogram<12, AskedSource, { AskedSource::CARDINALITY }>,
    /// From the first read of a digest with no holder for long to the first hint of one.
    #[metric(buckets = PEER_HINT_EDGES)]
    pub(crate) peer_hint_seconds: Histogram<10>,
}

/// 12 edges from 250 µs to 5 s.
const FIRST_BYTE_EDGES: [f64; 12] = [
    0.00025, 0.001, 0.0025, 0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 5.0,
];

/// 10 edges from 50 ms to 120 s.
const PEER_HINT_EDGES: [f64; 10] = [0.05, 0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 15.0, 60.0, 120.0];

impl std::fmt::Debug for EngineMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EngineMetrics")
            .field("reads", &self.reads())
            .finish_non_exhaustive()
    }
}

/// The read engine's families.
pub static METRICS: EngineMetrics = EngineMetrics::new();

impl EngineMetrics {
    fn family(&self, read: Read) -> &Family {
        match read {
            Read::FaultedBytes => &self.read_faulted_bytes_total,
            Read::FetchedBytes => &self.fetched_bytes_total,
            Read::DiscardedBytes => &self.discarded_bytes_total,
            Read::LocalReads => &self.local_reads_total,
            Read::LocalReadErrors => &self.local_read_errors_total,
            Read::LocalDamaged => &self.local_damaged_total,
            Read::CacheHitChunks => &self.cache_hit_chunks_total,
            Read::CacheMissChunks => &self.cache_miss_chunks_total,
            Read::CacheCorruptChunks => &self.cache_corrupt_chunks_total,
            Read::CacheReadErrors => &self.cache_read_errors_total,
            Read::CacheWriteFailures => &self.cache_write_failures_total,
            Read::CacheWritesSkipped => &self.cache_writes_skipped_total,
            Read::Flights => &self.flights_total,
            Read::SingleFlightWaits => &self.single_flight_waits_total,
            Read::SourceAttempts => &self.source_attempts_total,
            Read::SourceRetries => &self.source_retries_total,
            Read::SourceFailures => &self.source_failures_total,
            Read::Hedges => &self.hedges_total,
            Read::HedgesWon => &self.hedges_won_total,
            Read::LosersDrained => &self.losers_drained_total,
            Read::LosersCut => &self.losers_cut_total,
            Read::Readaheads => &self.readaheads_total,
            Read::ReadaheadsReached => &self.readaheads_reached_total,
            Read::WindowsDoubled => &self.windows_doubled_total,
            Read::WindowsCut => &self.windows_cut_total,
            Read::FetchesLeft => &self.fetches_left_total,
            Read::RacesHeldBack => &self.races_held_back_total,
            Read::Withdrawals => &self.withdrawals_total,
            Read::FormatFailures => &self.format_failures_total,
            Read::FormatUnrecovered => &self.format_failures_unrecovered_total,
        }
    }

    /// Adds `n` to `read` of `kind`.
    pub(crate) fn add(&self, read: Read, kind: ReadsKind, n: u64) {
        self.family(read).with(kind).add(n);
    }

    /// Counts a startup request held at its floor.
    pub(crate) fn startup_floor_held(&self) {
        self.scheduler_startup_floor_holds_total.inc();
    }

    /// Startup requests held at their floor since the process started.
    pub fn startup_floor_holds(&self) -> u64 {
        self.scheduler_startup_floor_holds_total.value()
    }

    /// Records a class's requests in flight and waiting.
    pub(crate) fn places(&self, class: RequestClass, in_flight: usize, waiting: usize) {
        self.scheduler_in_flight.with(class).set(gauge(in_flight));
        self.scheduler_waiting.with(class).set(gauge(waiting));
    }

    /// Records the floor of each background class, highest first.
    pub(crate) fn floors(&self, floors: [usize; BACKGROUND_CLASSES]) {
        let classes = [
            FloorClass::Startup,
            FloorClass::MemoryFill,
            FloorClass::DiskFill,
            FloorClass::Publish,
        ];
        for (class, floor) in classes.into_iter().zip(floors) {
            self.scheduler_floor.with(class).set(gauge(floor));
        }
    }

    /// Counts a move of the startup floor.
    pub(crate) fn floor_changed(&self, change: FloorChange) {
        let why = match change {
            FloorChange::Raise { .. } => FloorWhy::Raise,
            FloorChange::Cut { .. } => FloorWhy::Cut,
        };
        self.scheduler_floor_changes_total.with(why).inc();
    }

    /// Moves of the startup floor since the process started: raises, then cuts.
    pub fn floor_changes(&self) -> (u64, u64) {
        (
            self.scheduler_floor_changes_total.get(FloorWhy::Raise),
            self.scheduler_floor_changes_total.get(FloorWhy::Cut),
        )
    }

    /// Counts a request of `class` given a place.
    pub(crate) fn started(&self, class: RequestClass) {
        self.scheduler_started_total.with(class).inc();
    }

    /// Counts a promotion.
    pub(crate) fn promoted(&self) {
        self.scheduler_promoted_total.inc();
    }

    /// Counts a request that waited for a place.
    pub(crate) fn queued(&self) {
        self.scheduler_queued_total.inc();
    }

    /// Records the background budget and the demand ceiling.
    pub(crate) fn scheduler_bounds(&self, budget: usize, ceiling: usize) {
        self.scheduler_budget.set(gauge(budget));
        self.scheduler_demand_ceiling.set(gauge(ceiling));
    }

    /// Records the window budget.
    pub(crate) fn window_budget(&self, bytes: u64) {
        self.scheduler_window_budget_bytes.set(raw(bytes));
    }

    /// Counts a request of a peer only a seed names.
    pub(crate) fn seeded_read(&self) {
        self.peer_seeded_reads_total.inc();
    }

    /// Counts `bytes` that a peer sent and a flight kept.
    pub(crate) fn peer_fetched(&self, bytes: u64) {
        self.peer_fetched_bytes_total.add(bytes);
    }

    /// Counts a request of a peer that failed, or that was answered `busy`.
    pub(crate) fn peer_read_failed(&self, busy: bool) {
        if busy {
            self.peer_busy_reads_total.inc();
        } else {
            self.peer_failed_reads_total.inc();
        }
    }

    /// Counts a request of a peer that does not hold the object.
    pub(crate) fn peer_lacked(&self) {
        self.peer_lacked_reads_total.inc();
    }

    /// Requests of peers that failed, and those answered busy, since the process started.
    pub fn peer_reads_failed(&self) -> (u64, u64) {
        (
            self.peer_failed_reads_total.value(),
            self.peer_busy_reads_total.value(),
        )
    }

    /// The bytes peers sent and flights kept, since the process started.
    pub fn peer_fetched_bytes(&self) -> u64 {
        self.peer_fetched_bytes_total.value()
    }

    /// Requests of peers only a seed names, since the process started.
    pub fn seeded_reads(&self) -> u64 {
        self.peer_seeded_reads_total.value()
    }

    /// Records the origin's times to a first byte as the startup floor read them; a quantile the
    /// origin cannot answer yet is 0.
    pub(crate) fn first_byte_times(
        &self,
        p10: Option<Duration>,
        p50: Option<Duration>,
        p95: Option<Duration>,
    ) {
        for (quantile, time) in [
            (FirstByteQuantile::P10, p10),
            (FirstByteQuantile::P50, p50),
            (FirstByteQuantile::P95, p95),
        ] {
            self.origin_first_byte_seconds
                .with(quantile)
                .set_duration(time.unwrap_or_default());
        }
    }

    /// Counts a response buffer of `bytes` a running fetch keeps.
    pub(crate) fn response_buffer_kept(&self, bytes: u64) {
        self.fetch_response_buffers.inc();
        self.fetch_response_buffer_bytes
            .with(BufferEnded::No)
            .add(raw(bytes));
    }

    /// Moves `bytes` of a fetch's buffers to those that outlive their fetch, as it ends.
    pub(crate) fn response_buffers_ended(&self, bytes: u64) {
        if bytes == 0 {
            return;
        }
        self.fetch_response_buffer_bytes
            .with(BufferEnded::No)
            .add(-raw(bytes));
        self.fetch_response_buffer_bytes
            .with(BufferEnded::Yes)
            .add(raw(bytes));
    }

    /// Lets `count` buffers of `bytes` go, of a fetch that `ended` or not.
    pub(crate) fn response_buffers_dropped(&self, count: usize, bytes: u64, ended: bool) {
        if count == 0 && bytes == 0 {
            return;
        }
        let ended = if ended {
            BufferEnded::Yes
        } else {
            BufferEnded::No
        };
        self.fetch_response_buffers.add(-gauge(count));
        self.fetch_response_buffer_bytes
            .with(ended)
            .add(-raw(bytes));
    }

    /// The response buffers fetches keep now: how many, the bytes of those whose fetch runs and
    /// the bytes of those that outlive their fetch.
    pub fn response_buffers(&self) -> (i64, i64, i64) {
        (
            self.fetch_response_buffers.value(),
            self.fetch_response_buffer_bytes.get(BufferEnded::No),
            self.fetch_response_buffer_bytes.get(BufferEnded::Yes),
        )
    }

    /// The counts of `kind`'s brokers since the process started.
    pub fn reads_of(&self, kind: ReadsKind) -> ReadStatsSnapshot {
        let get = |read: Read| self.family(read).get(kind);
        ReadStatsSnapshot {
            faulted_bytes: get(Read::FaultedBytes),
            fetched_bytes: get(Read::FetchedBytes),
            discarded_bytes: get(Read::DiscardedBytes),
            local_reads: get(Read::LocalReads),
            local_read_errors: get(Read::LocalReadErrors),
            local_damaged: get(Read::LocalDamaged),
            cache_hit_chunks: get(Read::CacheHitChunks),
            cache_miss_chunks: get(Read::CacheMissChunks),
            cache_corrupt_chunks: get(Read::CacheCorruptChunks),
            cache_read_errors: get(Read::CacheReadErrors),
            cache_write_failures: get(Read::CacheWriteFailures),
            cache_writes_skipped: get(Read::CacheWritesSkipped),
            flights: get(Read::Flights),
            single_flight_waits: get(Read::SingleFlightWaits),
            source_attempts: get(Read::SourceAttempts),
            source_retries: get(Read::SourceRetries),
            source_failures: get(Read::SourceFailures),
            hedges: get(Read::Hedges),
            hedges_won: get(Read::HedgesWon),
            losers_drained: get(Read::LosersDrained),
            losers_cut: get(Read::LosersCut),
            readaheads: get(Read::Readaheads),
            readaheads_reached: get(Read::ReadaheadsReached),
            windows_doubled: get(Read::WindowsDoubled),
            windows_cut: get(Read::WindowsCut),
            fetches_left: get(Read::FetchesLeft),
            races_held_back: get(Read::RacesHeldBack),
            withdrawals: get(Read::Withdrawals),
            format_failures: get(Read::FormatFailures),
            format_unrecovered: get(Read::FormatUnrecovered),
        }
    }

    /// The counts of every broker since the process started: the sum of the kinds.
    pub fn reads(&self) -> ReadStatsSnapshot {
        ReadsKind::ALL
            .iter()
            .map(|kind| self.reads_of(*kind))
            .fold(ReadStatsSnapshot::default(), |sum, part| sum.plus(&part))
    }
}

/// A count as a gauge's value.
fn gauge(value: usize) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

/// Bytes as a gauge's value.
fn raw(bytes: u64) -> i64 {
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

#[cfg(test)]
#[path = "metrics.test.rs"]
mod tests;
