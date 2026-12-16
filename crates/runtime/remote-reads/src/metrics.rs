//! The read engine's families: every count a broker keeps of its reads, by the kind of broker
//! that made it — `memory` (a memory device's), `rootfs` (a served disk's and its images') or
//! `fill` (a fill's or a file fetch's).
//!
//! Each family is sharded over 64 copies and keeps its three kinds' series in one shard's padded
//! line: a count is the same one relaxed add as before, and no lock.

use agentrun_metrics::{Collection, Counter, LabelSet, ShardedCounter};

use crate::broker::ReadStatsSnapshot;
use crate::object::BrokerKind;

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

/// A count a broker keeps of its reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Read {
    FaultedBytes,
    FetchedBytes,
    LocalReads,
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
    Readaheads,
    Withdrawals,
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
    /// Reads answered from a complete local object.
    local_reads_total: Family,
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
    /// Readahead flights.
    readaheads_total: Family,
    /// Chunks a reader withdrew.
    withdrawals_total: Family,
    /// Startup requests held at their floor, with budget left, because a guest was reading.
    scheduler_startup_floor_holds_total: Counter,
}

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
            Read::LocalReads => &self.local_reads_total,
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
            Read::Readaheads => &self.readaheads_total,
            Read::Withdrawals => &self.withdrawals_total,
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

    /// The counts of `kind`'s brokers since the process started.
    pub fn reads_of(&self, kind: ReadsKind) -> ReadStatsSnapshot {
        let get = |read: Read| self.family(read).get(kind);
        ReadStatsSnapshot {
            faulted_bytes: get(Read::FaultedBytes),
            fetched_bytes: get(Read::FetchedBytes),
            local_reads: get(Read::LocalReads),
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
            readaheads: get(Read::Readaheads),
            withdrawals: get(Read::Withdrawals),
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

#[cfg(test)]
#[path = "metrics.test.rs"]
mod tests;
