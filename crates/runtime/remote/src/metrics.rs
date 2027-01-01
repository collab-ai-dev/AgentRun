//! The remote process's own families, named `agentrun_remote_<name>`.

use std::sync::atomic::{AtomicU64, Ordering};

use agentrun_metrics::{Collection, Counter, Gauge, LabelSet};

/// The kind of device a read handed off as a task serves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "kind")]
pub enum WaitingKind {
    /// A memory device.
    Memory,
    /// A served disk base.
    Disk,
    /// An image device.
    Image,
}

/// What became of the decoded image that a disk's order names under its chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq, LabelSet)]
#[label(name = "outcome")]
pub enum HeldBaseOutcome {
    /// The chain is read over it.
    Used,
    /// Its file did not open.
    Gone,
    /// It is no disk of the chain's size, or stands for more layers than the chain has.
    Unfit,
}

/// The remote process's families.
#[derive(Collection)]
#[metrics(prefix = "agentrun_remote_")]
pub struct RemoteMetrics {
    /// Backings served.
    pub backings: Gauge,
    /// The process's start, in seconds since the epoch: a change means a restart.
    pub start_time_seconds: Gauge,
    /// The process's proportional set size, in bytes: its private pages and its share of the
    /// pages it maps with other processes. 0 where the kernel states none.
    pub proportional_set_bytes: Gauge,
    /// The most memory the process's settings let it use, in bytes.
    pub memory_bound_bytes: Gauge,
    /// How long the process's shared state last left its probe unanswered, in seconds.
    pub unanswered_seconds: Gauge,
    /// How long a task waited for a worker of the background runtime, or waits now, in
    /// milliseconds: the longer of the two.
    pub background_lag_milliseconds: Gauge,
    /// Held-manifest entries the process could not read and did not hold.
    pub held_manifests_refused_total: Counter,
    /// Channel connections refused before their request was read.
    pub channel_refusals_total: Counter,
    /// Requests answered `Unsupported`.
    pub channel_unsupported_total: Counter,
    /// Peer connections dialed.
    pub peer_dials_total: Counter,
    /// Microseconds spent dialing peers.
    pub peer_dial_micros_total: Counter,
    /// Reads that reused a kept peer connection.
    pub peer_connection_reuses_total: Counter,
    /// Reads of a named peer asked again: it was busy, or the exchange failed.
    pub peer_reads_repeated_total: Counter,
    /// Started devices of nodes that are gone from the host for good, which the sweep stops.
    pub gone_nodes_devices_total: Counter,
    /// 1 while the node's peer endpoint is bound.
    pub peer_endpoint_up: Gauge,
    /// Digests read with no holder at hand, which the cell is asked about.
    pub peer_interests: Gauge,
    /// Digests that left the interests for others, unread the longest.
    pub peer_interests_dropped_total: Counter,
    /// Reads of a manifest or a root that name no tenant, about which the cell is not asked.
    pub peer_reads_without_tenant_total: Counter,
    /// Fetches of a root or a chain document started.
    pub documents_fetched_total: Counter,
    /// Reads of a root or a chain document that joined a fetch in flight.
    pub documents_joined_total: Counter,
    /// Requests for a root or a chain document made again after a failure that may pass.
    pub documents_retried_total: Counter,
    /// Fetches of a root or a chain document that waited for room for its bytes.
    pub documents_waited_total: Counter,
    /// Seeds of holders taken.
    pub peer_seeds_total: Counter,
    /// Peer reads served.
    pub peer_serve_requests: Counter,
    /// Bytes served to peers.
    pub peer_serve_bytes: Counter,
    /// Peer reads answered busy.
    pub peer_serve_busy: Counter,
    /// Background peer reads answered busy.
    pub peer_serve_busy_background: Counter,
    /// Peer connections ended because their reader took nothing of an answer.
    pub peer_serve_stalled: Counter,
    /// Peer reads refused by authorization.
    pub peer_serve_unauthorized: Counter,
    /// Peer reads answered busy because their caller is no current member.
    pub peer_serve_strangers: Counter,
    /// Peer connections closed at once: too many handshakes ran, or too many connections were open.
    pub peer_serve_turned_away: Counter,
    /// Peer reads of what this node does not hold.
    pub peer_serve_not_held: Counter,
    /// Peer reads of what this node holds and could not read.
    pub peer_serve_read_failures: Counter,
    /// Objects a fill brought in whole.
    pub fill_objects_total: Counter,
    /// Bytes a fill brought in.
    pub fill_bytes_total: Counter,
    /// Bytes an ended writer of an object had staged whole, which the next one took up again.
    pub fill_resumed_bytes_total: Counter,
    /// Objects a fill failed.
    pub fill_failures_total: Counter,
    /// Objects of a memory chain kept from the root that carries them.
    pub carried_objects_kept_total: Counter,
    /// Flattens that ended flattened.
    pub flattens_total: Counter,
    /// Backing opens.
    pub backing_opens_total: Counter,
    /// Microseconds opens spent on the runtime before asking a place: the table's checks and an
    /// earlier entry's close.
    pub backing_open_room_micros_total: Counter,
    /// Microseconds opens waited for a place on the block-file pool.
    pub backing_open_wait_micros_total: Counter,
    /// Microseconds opens worked on their thread: records directory, records, devices and
    /// descriptor.
    pub backing_open_work_micros_total: Counter,
    /// Of that work, the microseconds spent founding or joining devices.
    pub backing_open_device_micros_total: Counter,
    /// Microseconds from an open's work's end to its answer's task running again.
    pub backing_open_answer_micros_total: Counter,
    /// Shared devices founded.
    pub device_founds_total: Counter,
    /// Microseconds spent founding them.
    pub device_found_micros_total: Counter,
    /// First opens that waited, holding no thread, for another open's founding of their device.
    pub device_found_waits_total: Counter,
    /// Microseconds they waited.
    pub device_found_wait_micros_total: Counter,
    /// Foundings that gave their block-file place back for a founding place.
    pub device_found_place_trades_total: Counter,
    /// Devices that stay started with nobody using them now.
    pub idle_devices: Gauge,
    /// Opens that joined one of those.
    pub idle_devices_joined_total: Counter,
    /// Devices kept started ahead of demand now.
    pub device_ahead_devices: Gauge,
    /// Devices started ahead.
    pub device_ahead_starts_total: Counter,
    /// Starts ahead that ran beside a guest's start, because the starts never paused.
    pub device_ahead_beside_starts_total: Counter,
    /// Starts ahead that failed.
    pub device_ahead_start_failures_total: Counter,
    /// Starts that took a device started ahead.
    pub device_ahead_takes_total: Counter,
    /// Starts of a kept shape that found no device started ahead.
    pub device_ahead_misses_total: Counter,
    /// Microseconds taken devices spent resized to their start's size.
    pub device_ahead_resize_micros_total: Counter,
    /// Devices started ahead whose resize to a start's size failed: each was stopped, and its
    /// start added its own.
    pub device_ahead_resize_failures_total: Counter,
    /// Devices started ahead whose queue failed while they waited: each was stopped at a take,
    /// and its start added its own.
    pub device_ahead_failed_total: Counter,
    /// Device reads that failed, whichever path answered them: each answered the guest `EIO`.
    pub device_read_failures_total: Counter,
    /// Device reads handed off that waited for room among the waiting reads' buffers until
    /// their guest read deadline: each answered the guest `EIO`.
    pub device_reads_out_of_room_total: Counter,
    /// Device reads handed off whose fetch, or whose wait for a waiting-read permit, did not
    /// end by their guest read deadline: each answered the guest `EIO`.
    pub device_reads_past_deadline_total: Counter,
    /// Device reads handed off as tasks of the device reads' runtime and not yet answered, by
    /// the kind of device: each waits on a fetch holding no thread.
    pub device_reads_waiting: Gauge<WaitingKind, { WaitingKind::CARDINALITY }>,
    /// Device reads whose bytes are here and that wait for room among the waiting reads' buffers.
    pub device_reads_waiting_for_room: Gauge,
    /// Generations of memory chains that open chains share now, each decoded once.
    pub memory_generations: Gauge,
    /// The bytes of their bitmaps with the ranks.
    pub memory_generation_bitmap_bytes: Gauge,
    /// Generations decoded for a memory device.
    pub memory_generations_decoded_total: Counter,
    /// The decoded block cache's bound, in bytes.
    pub decoded_cache_capacity_bytes: Gauge,
    /// The bytes it holds.
    pub decoded_cache_held_bytes: Gauge,
    /// Its term of the node's memory: the bytes it holds with their bookkeeping.
    pub decoded_cache_bytes: Gauge,
    /// The blocks it holds.
    pub decoded_cache_blocks: Gauge,
    /// Blocks released because no read touched them.
    pub decoded_cache_idle_released_blocks_total: Counter,
    /// Their bytes.
    pub decoded_cache_idle_released_bytes_total: Counter,
    /// Blocks a read found decoded.
    pub decoded_cache_hits_total: Counter,
    /// Blocks a read did not find, each decoded then.
    pub decoded_cache_misses_total: Counter,
    /// Those that another read had decoded and kept by then.
    pub decoded_cache_duplicate_decodes_total: Counter,
    /// The bytes of the merged indexes and the jump tables of the disk chains open now.
    pub disk_chain_index_bytes: Gauge,
    /// The most bytes that these may take together.
    pub disk_chain_index_bound_bytes: Gauge,
    /// Opens of disk chains that found no room for their index.
    pub disk_chains_refused_total: Counter,
    /// Chains of disks opened whose order names a decoded image of their lowest layers, by what
    /// became of it.
    pub held_bases_total: Counter<HeldBaseOutcome, { HeldBaseOutcome::CARDINALITY }>,
    /// Bytes that disks read from such images.
    pub held_base_read_bytes_total: Counter,
    /// Requests that the shared devices answered.
    pub device_requests_total: Counter<WaitingKind, { WaitingKind::CARDINALITY }>,
    /// Those of them that waited on a fetch.
    pub device_reads_waited_total: Counter<WaitingKind, { WaitingKind::CARDINALITY }>,
    /// Requests that brought recorded first reads of disks and images in.
    pub disk_playback_requests_total: Counter,
    /// Their bytes.
    pub disk_playback_bytes_total: Counter,
    /// Those that failed, each the last of its disk or image.
    pub disk_playback_failures_total: Counter,
}

impl std::fmt::Debug for RemoteMetrics {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RemoteMetrics")
            .field("backings", &self.backings.value())
            .finish_non_exhaustive()
    }
}

/// The process's families.
pub static METRICS: RemoteMetrics = RemoteMetrics::new();

/// How often the proportional set size is read again: the kernel walks the process's every
/// mapping to state it.
const PROPORTIONAL_SET_PERIOD_MS: u64 = 5_000;

/// When the proportional set size was last read, in Unix milliseconds.
static PROPORTIONAL_SET_READ_AT: AtomicU64 = AtomicU64::new(0);

/// The proportional set size `/proc/<pid>/smaps_rollup` states, in bytes: its `Pss:` line, in
/// KiB. None where the text holds no such line.
pub fn proportional_set_of(smaps_rollup: &str) -> Option<u64> {
    smaps_rollup.lines().find_map(|line| {
        let kib = line.strip_prefix("Pss:")?.trim().strip_suffix("kB")?.trim();
        kib.parse::<u64>().ok().map(|kib| kib.saturating_mul(1_024))
    })
}

/// The process's own proportional set size, in bytes.
#[cfg(target_os = "linux")]
fn read_proportional_set() -> Option<u64> {
    std::fs::read_to_string("/proc/self/smaps_rollup")
        .ok()
        .as_deref()
        .and_then(proportional_set_of)
}

/// No kernel but Linux states a proportional set size.
#[cfg(not(target_os = "linux"))]
fn read_proportional_set() -> Option<u64> {
    None
}

/// Sets the proportional set size gauge where its last reading is older than its period at
/// `now_ms`. A status answer calls it on a serving worker, and the kernel walks the process's page
/// tables for the reading, so a blocking thread takes it.
pub fn refresh_proportional_set(now_ms: u64) {
    let last = PROPORTIONAL_SET_READ_AT.load(Ordering::Relaxed);
    if now_ms.saturating_sub(last) < PROPORTIONAL_SET_PERIOD_MS
        || PROPORTIONAL_SET_READ_AT
            .compare_exchange(last, now_ms, Ordering::Relaxed, Ordering::Relaxed)
            .is_err()
    {
        return;
    }
    let read = || {
        if let Some(bytes) = read_proportional_set() {
            METRICS
                .proportional_set_bytes
                .set(i64::try_from(bytes).unwrap_or(i64::MAX));
        }
    };
    match tokio::runtime::Handle::try_current() {
        Ok(serving) => drop(serving.spawn_blocking(read)),
        Err(_) => read(),
    }
}

/// The collections the remote process serves: its own, its devices', its read engine's, its
/// pagers', the origin client's and its publications'. The control process encodes, and serves the
/// families of that.
pub fn collections() -> &'static [&'static dyn agentrun_metrics::Collection] {
    const COLLECTIONS: &[&'static dyn agentrun_metrics::Collection] = &[
        &METRICS,
        &agentrun_ublk::METRICS,
        &agentrun_remote_reads::METRICS,
        &agentrun_pager::METRICS,
        &agentrun_origin::METRICS,
        &agentrun_publication::METRICS,
    ];
    COLLECTIONS
}

#[cfg(test)]
#[path = "metrics.test.rs"]
mod tests;
