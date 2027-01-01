//! The `remote`, `remote_block`, `remote_memory` and `remote_read` sections: the remote
//! process, served disks and memory, peers and reads.

use std::net::SocketAddr;
use std::path::PathBuf;

use serde::Deserialize;

use crate::values::{Check, Choice, number, socket_address};

/// One KiB.
const KIB: u64 = 1_024;
/// One MiB.
const MIB: u64 = 1_024 * KIB;

/// The most the remote process reads ahead on a memory device, in KiB.
pub const READ_AHEAD_MAX_KIB: u64 = 16_384;

/// The most workers either runtime of the remote process runs.
pub const REMOTE_THREADS_MAX: u32 = 1_024;

/// The length of a peer endpoint's ID: an Ed25519 public key in lowercase hex.
pub const ENDPOINT_ID_LEN: usize = 64;

/// The `[remote]` section: the remote process.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RemoteSettings {
    /// The startup class floor; 0 is 8.
    pub startup_floor: u32,
    /// The floor of the fills of memory chains; 0 is 64, or what the budget has beside the other
    /// floors where that is less.
    pub memory_fill_floor: u32,
    /// The floor of the fills of disks and images; 0 is 1.
    pub disk_fill_floor: u32,
    /// The publish class floor; 0 is 1.
    pub publish_floor: u32,
    /// Whether the startup floor adapts.
    pub startup_floor_follows: bool,
    /// The floors' window, in milliseconds.
    pub floor_window_ms: u64,
    /// How long a cut floor holds before it may rise again, in milliseconds.
    pub floor_hold_ms: u64,
    /// How much a floor is raised, in percent.
    pub floor_raise_percent: u32,
    /// The p50 past which, in percent of the lowest p10, the floor is cut.
    pub floor_queue_percent: u32,
    /// How much a floor is cut, in percent.
    pub floor_cut_percent: u32,
    /// Guest-blocking requests in flight.
    pub demand_ceiling: u32,
    /// Background requests in flight.
    pub background_budget: u32,
    /// Window bytes on the wire, in MiB.
    pub window_budget_mib: u64,
    /// What the indexes of all open disk chains may take, in MiB.
    pub chain_index_mib: u64,
    /// The decoded block cache, in MiB.
    pub decoded_cache_mib: u64,
    /// Ring threads of the device plane.
    pub device_ring_threads: u32,
    /// Threads of the device I/O pool: every device read that waits and that no backing
    /// detaches.
    pub device_io_threads: u32,
    /// Workers of the device reads' runtime, where a memory device's reads that must fetch run
    /// as tasks that hold no thread.
    pub device_read_threads: u32,
    /// Read-ahead of a memory device, in KiB.
    pub memory_read_ahead_kib: u64,
    /// The read-ahead of the devices that serve images, in KiB: how much of an image one fault
    /// of a guest reads, whatever the host's tuning gives a block device.
    pub image_read_ahead_kib: u64,
    /// Kernel workers of the device control ring; 0 leaves the kernel's bound.
    pub device_control_workers: u32,
    /// Workers of the serving runtime.
    pub serving_threads: u32,
    /// Workers of the background runtime.
    pub background_threads: u32,
    /// Where the process serves `GET /metrics`.
    #[serde(deserialize_with = "socket_address")]
    pub metrics_listen: SocketAddr,
    /// The secret file of the scraper's bearer tokens for it, one a line. A listener that other
    /// hosts reach needs one, or `metrics_open`.
    pub metrics_token_file: Option<PathBuf>,
    /// Whether it answers whoever reaches it, on a listener that other hosts reach.
    pub metrics_open: bool,
}

impl Default for RemoteSettings {
    fn default() -> Self {
        RemoteSettings {
            startup_floor: 0,
            memory_fill_floor: 0,
            disk_fill_floor: 0,
            publish_floor: 0,
            startup_floor_follows: true,
            floor_window_ms: 5_000,
            floor_hold_ms: 2_000,
            floor_raise_percent: 125,
            floor_queue_percent: 300,
            floor_cut_percent: 50,
            demand_ceiling: 1_024,
            background_budget: 128,
            window_budget_mib: 512,
            chain_index_mib: 1_024,
            decoded_cache_mib: 128,
            device_ring_threads: 64,
            device_io_threads: 64,
            device_read_threads: 64,
            memory_read_ahead_kib: 128,
            image_read_ahead_kib: 4096,
            device_control_workers: 0,
            serving_threads: 16,
            background_threads: 2,
            metrics_listen: SocketAddr::from(([127, 0, 0, 1], 2_677)),
            metrics_token_file: None,
            metrics_open: false,
        }
    }
}

impl RemoteSettings {
    /// The floors of the startup, disk fill and publish classes together.
    fn other_floors(&self) -> u32 {
        let or = |floor: u32, default: u32| if floor == 0 { default } else { floor };
        or(self.startup_floor, 8)
            .saturating_add(or(self.disk_fill_floor, 1))
            .saturating_add(or(self.publish_floor, 1))
    }

    /// The floor of the fills of memory chains that the process uses.
    pub fn memory_fill_floor_used(&self) -> u32 {
        match self.memory_fill_floor {
            0 => (self.background_budget.saturating_sub(self.other_floors())).clamp(1, 64),
            floor => floor,
        }
    }

    pub(crate) fn check(&self, check: &mut Check) {
        crate::metrics::check_listener(
            check,
            "remote",
            self.metrics_listen,
            self.metrics_token_file.as_deref(),
            self.metrics_open,
        );
        check.at_most(
            "remote.memory_read_ahead_kib",
            self.memory_read_ahead_kib,
            READ_AHEAD_MAX_KIB,
        );
        check.at_most(
            "remote.image_read_ahead_kib",
            self.image_read_ahead_kib,
            READ_AHEAD_MAX_KIB,
        );
        let floors = self
            .other_floors()
            .saturating_add(self.memory_fill_floor_used());
        if floors > self.background_budget {
            check.fail(
                "remote.background_budget",
                "the floors of the background classes together, or more",
            );
        }
        check.at_least("remote.floor_window_ms", self.floor_window_ms, 1);
        check.at_most("remote.floor_cut_percent", self.floor_cut_percent, 100);
        check.at_least("remote.floor_raise_percent", self.floor_raise_percent, 100);
        check.at_least("remote.floor_queue_percent", self.floor_queue_percent, 100);
        for (key, value) in [
            ("remote.demand_ceiling", u64::from(self.demand_ceiling)),
            (
                "remote.background_budget",
                u64::from(self.background_budget),
            ),
            ("remote.window_budget_mib", self.window_budget_mib),
            ("remote.chain_index_mib", self.chain_index_mib),
            (
                "remote.device_ring_threads",
                u64::from(self.device_ring_threads),
            ),
        ] {
            check.at_least(key, value, 1);
        }
        check.range(
            "remote.device_io_threads",
            self.device_io_threads,
            1,
            REMOTE_THREADS_MAX,
        );
        check.range(
            "remote.device_read_threads",
            self.device_read_threads,
            1,
            REMOTE_THREADS_MAX,
        );
        check.range(
            "remote.serving_threads",
            self.serving_threads,
            1,
            REMOTE_THREADS_MAX,
        );
        check.range(
            "remote.background_threads",
            self.background_threads,
            1,
            REMOTE_THREADS_MAX,
        );
    }
}

/// An on/off switch spelled as text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Switch {
    /// On.
    #[default]
    On,
    /// Off.
    Off,
}

/// A root realization.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Realization {
    /// A ublk device.
    Served,
    /// A local flat image.
    Assembled,
}

/// The `[remote_block]` section.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RemoteBlockSettings {
    /// The sparse chunk cache; `<system_dir>/sparse-chunks` where unset.
    pub sparse_cache_dir: Option<PathBuf>,
    /// The bytes that cache may hold beside the hot entries; 0 is a tenth of its filesystem, at
    /// most 32 GiB.
    pub sparse_cache_max_bytes: u64,
    /// The most played back of one disk or image, in MiB; 0 is 1 GiB.
    pub playback_budget_mib: u64,
    /// Play back the first reads recorded of a disk and of its images.
    pub playback: Switch,
    /// The standalone realization set; never empty.
    pub realizations: Vec<Realization>,
    /// Serve a startup build over a DAX-mapped lower, so its reads are recorded.
    pub serve_overlay_startup_builds: bool,
    /// Keep every start on a served root.
    pub serve_held_images: bool,
    /// Attach overlay images as DAX pmem.
    pub lower_dax: Choice,
    /// Cuts of a persistent root pending at once.
    pub max_pending_cuts: u32,
    /// Bytes of cuts pending at once.
    pub max_pending_cut_bytes: u64,
    /// The period of the maintenance loop: the export of due cuts, the compaction of chains
    /// near their ceiling and the publication of chain heads, in seconds.
    pub maintenance_interval_secs: u64,
    /// Shared image devices.
    pub lower_device: LowerDeviceSettings,
    /// A served disk's device.
    pub device: BlockDeviceSettings,
    /// The range provider for peers.
    pub range_provider: RangeProviderSettings,
    /// The node's range identity: 32 raw bytes, the Ed25519 secret key;
    /// `<system_dir>/range-identity.key` where unset.
    pub range_identity_path: Option<PathBuf>,
}

impl Default for RemoteBlockSettings {
    fn default() -> Self {
        RemoteBlockSettings {
            sparse_cache_dir: None,
            sparse_cache_max_bytes: 0,
            playback_budget_mib: 0,
            playback: Switch::On,
            realizations: vec![Realization::Served, Realization::Assembled],
            serve_overlay_startup_builds: false,
            serve_held_images: false,
            lower_dax: Choice::Auto,
            max_pending_cuts: 4,
            max_pending_cut_bytes: 8 * 1_024 * MIB,
            maintenance_interval_secs: 15,
            lower_device: LowerDeviceSettings::default(),
            device: BlockDeviceSettings::default(),
            range_provider: RangeProviderSettings::default(),
            range_identity_path: None,
        }
    }
}

/// `[remote_block.lower_device]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LowerDeviceSettings {
    /// Shared image devices at once.
    pub max_devices: u32,
}

impl Default for LowerDeviceSettings {
    fn default() -> Self {
        LowerDeviceSettings { max_devices: 256 }
    }
}

/// The most queues the ublk driver gives a device.
const DEVICE_QUEUES_MAX: u32 = 4_096;
/// The most requests it takes on one.
const DEVICE_DEPTH_MAX: u32 = 4_096;

/// `[remote_block.device]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BlockDeviceSettings {
    /// Queues of a disk device.
    pub queues: u32,
    /// Tags of each queue.
    pub queue_depth: u32,
    /// The largest transfer, in bytes.
    pub max_io_bytes: u64,
    /// How long a queue may hold a request before the device is judged stuck, in seconds.
    pub worker_stall_secs: u64,
    /// A device outlives the process that serves it, and the next process takes it back.
    pub worker_recovery: Choice,
}

impl Default for BlockDeviceSettings {
    fn default() -> Self {
        BlockDeviceSettings {
            queues: 4,
            queue_depth: 64,
            max_io_bytes: 256 * KIB,
            worker_stall_secs: 120,
            worker_recovery: Choice::Auto,
        }
    }
}

/// `[remote_block.range_provider]`.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RangeProviderSettings {
    /// Serve ranges to peers.
    pub enabled: bool,
    /// The peer endpoint's TCP listen address.
    #[serde(deserialize_with = "socket_address")]
    pub bind_addr: SocketAddr,
    /// The fewest reads in flight a provider grants one consumer.
    pub concurrency_limit: u32,
    /// Bytes per range read.
    pub max_read_bytes: u64,
    /// The provider's limits.
    pub limits: RangeProviderLimits,
    /// The endpoint IDs a provider serves (a standalone node's allow list); empty serves the
    /// cluster's current members.
    pub allowed_endpoints: Vec<String>,
}

impl Default for RangeProviderSettings {
    fn default() -> Self {
        RangeProviderSettings {
            enabled: true,
            bind_addr: SocketAddr::from(([0, 0, 0, 0], 0)),
            concurrency_limit: 8,
            max_read_bytes: 4 * MIB,
            limits: RangeProviderLimits::default(),
            allowed_endpoints: Vec::new(),
        }
    }
}

/// `[remote_block.range_provider.limits]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RangeProviderLimits {
    /// Serves in flight.
    pub max_requests: u32,
    /// The share of serves background reads may hold, in percent.
    pub background_percent: u32,
    /// Response bytes buffered at once.
    pub max_buffered_bytes: u64,
    /// Consumers tracked at once.
    pub max_consumers: u32,
}

impl Default for RangeProviderLimits {
    fn default() -> Self {
        RangeProviderLimits {
            max_requests: 32,
            background_percent: 50,
            max_buffered_bytes: 256 * MIB,
            max_consumers: 4_096,
        }
    }
}

impl RemoteBlockSettings {
    pub(crate) fn check(&self, check: &mut Check) {
        if self.realizations.is_empty() {
            check.fail("remote_block.realizations", "never empty");
        }
        let mut sorted = self.realizations.clone();
        sorted.sort();
        if sorted.windows(2).any(|pair| pair[0] == pair[1]) {
            check.fail("remote_block.realizations", "a realization is named twice");
        }
        if let Some(dir) = &self.sparse_cache_dir {
            check.absolute("remote_block.sparse_cache_dir", dir);
        }
        check.range(
            "remote_block.device.worker_stall_secs",
            self.device.worker_stall_secs,
            60,
            3_600,
        );
        check.range(
            "remote_block.device.queues",
            self.device.queues,
            1,
            DEVICE_QUEUES_MAX,
        );
        check.range(
            "remote_block.device.queue_depth",
            self.device.queue_depth,
            1,
            DEVICE_DEPTH_MAX,
        );
        check.rule(
            self.device.max_io_bytes.is_power_of_two()
                && (4 * KIB..=1 << 30).contains(&self.device.max_io_bytes),
            "remote_block.device.max_io_bytes",
            "a power of two from 4 KiB to 1 GiB",
        );
        // A boot stands on served devices only where the node does not hold the template's files:
        // a node that asks for more would boot from a file, and say nothing.
        for (key, asked) in [
            ("remote_block.serve_held_images", self.serve_held_images),
            (
                "remote_block.serve_overlay_startup_builds",
                self.serve_overlay_startup_builds,
            ),
        ] {
            check.rule(
                !asked,
                key,
                "false: a boot of a template that the node holds uses its files",
            );
        }
        check.at_least("remote_block.max_pending_cuts", self.max_pending_cuts, 1);
        check.at_least(
            "remote_block.maintenance_interval_secs",
            self.maintenance_interval_secs,
            1,
        );
        check.at_least(
            "remote_block.lower_device.max_devices",
            self.lower_device.max_devices,
            1,
        );
        let provider = &self.range_provider;
        check.at_least(
            "remote_block.range_provider.concurrency_limit",
            provider.concurrency_limit,
            1,
        );
        check.at_least(
            "remote_block.range_provider.max_read_bytes",
            provider.max_read_bytes,
            1,
        );
        check.at_least(
            "remote_block.range_provider.limits.max_requests",
            provider.limits.max_requests,
            1,
        );
        check.at_most(
            "remote_block.range_provider.limits.background_percent",
            provider.limits.background_percent,
            100,
        );
        check.at_least(
            "remote_block.range_provider.limits.max_buffered_bytes",
            provider.limits.max_buffered_bytes,
            provider.max_read_bytes.max(1),
        );
        check.at_least(
            "remote_block.range_provider.limits.max_consumers",
            provider.limits.max_consumers,
            1,
        );
        let mut seen = std::collections::BTreeSet::new();
        for endpoint in &provider.allowed_endpoints {
            let hex = endpoint.len() == ENDPOINT_ID_LEN
                && endpoint
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
            check.rule(
                hex,
                "remote_block.range_provider.allowed_endpoints",
                "each an endpoint ID: 64 lowercase hex digits",
            );
            check.rule(
                seen.insert(endpoint.as_str()),
                "remote_block.range_provider.allowed_endpoints",
                "an endpoint is named twice",
            );
        }
        if let Some(path) = &self.range_identity_path {
            check.absolute("remote_block.range_identity_path", path);
        }
    }
}

/// What a memory restore plays back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Playback {
    /// None.
    Off,
    /// The newest generation's own data runs.
    NewestGeneration,
    /// The manifest's prefetch list.
    Recorded,
    /// The prefetch list where it holds extents, otherwise the newest generation's data runs.
    #[default]
    RecordedOrNewest,
}

/// The `[remote_memory]` section.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RemoteMemorySettings {
    /// Queues of a memory device.
    pub device_queues: u32,
    /// What a memory restore plays back.
    pub playback: Playback,
    /// Whether playback installs; unset follows the source.
    pub playback_install: Option<bool>,
    /// Bytes one restore plays back, in MiB; 0 is 1 GiB.
    pub playback_budget_mib: u64,
    /// The pager's span, in pages; 0 is 64.
    pub prefetch_pages: u32,
    /// A replacement remote process takes a pager's guest over.
    pub pager_recovery: bool,
    /// The pager: no plan takes it while it is off.
    pub userfaultfd: Choice,
    /// The sparse chunk cache; shares `remote_block`'s where unset.
    pub sparse_cache_dir: Option<PathBuf>,
}

impl Default for RemoteMemorySettings {
    fn default() -> Self {
        RemoteMemorySettings {
            device_queues: 4,
            playback: Playback::RecordedOrNewest,
            playback_install: None,
            playback_budget_mib: 0,
            prefetch_pages: 0,
            pager_recovery: true,
            userfaultfd: Choice::Off,
            sparse_cache_dir: None,
        }
    }
}

impl RemoteMemorySettings {
    pub(crate) fn check(&self, check: &mut Check) {
        check.range(
            "remote_memory.device_queues",
            self.device_queues,
            1,
            DEVICE_QUEUES_MAX,
        );
        if let Some(dir) = &self.sparse_cache_dir {
            check.absolute("remote_memory.sparse_cache_dir", dir);
        }
    }
}

/// The size of a chunk, the unit of a stream window.
pub const CHUNK_BYTES: u64 = 256 * KIB;

/// The `[remote_read]` section.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RemoteReadSettings {
    /// Hedging one origin.
    pub hedge: HedgeSettings,
    /// Background reads lead with a known holder.
    pub background_peer_first: bool,
    /// Stream windows.
    pub stream: StreamSettings,
    /// The stalled body bound, in percent.
    pub body_stall_percent: u32,
    /// A guest's read deadline, in seconds; 0 is refused.
    pub guest_read_deadline_secs: u64,
}

impl Default for RemoteReadSettings {
    fn default() -> Self {
        RemoteReadSettings {
            hedge: HedgeSettings::default(),
            background_peer_first: false,
            stream: StreamSettings::default(),
            body_stall_percent: 50,
            guest_read_deadline_secs: 30,
        }
    }
}

/// `[remote_read.hedge]`.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HedgeSettings {
    /// Whether reads of one origin are hedged.
    pub enabled: bool,
    /// The latency quantile past which a read is hedged.
    #[serde(deserialize_with = "number")]
    pub quantile: f64,
}

impl Default for HedgeSettings {
    fn default() -> Self {
        HedgeSettings {
            enabled: true,
            quantile: 0.95,
        }
    }
}

/// `[remote_read.stream]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StreamSettings {
    /// The longest stream window: a chunk multiple, 256 KiB to 4 MiB.
    pub max_window_bytes: u64,
    /// Whether streams read ahead.
    pub readahead: bool,
    /// How far, in percent of the window.
    pub readahead_percent: u32,
}

impl Default for StreamSettings {
    fn default() -> Self {
        StreamSettings {
            max_window_bytes: 4 * MIB,
            readahead: true,
            readahead_percent: 0,
        }
    }
}

impl RemoteReadSettings {
    pub(crate) fn check(&self, check: &mut Check) {
        check.at_least(
            "remote_read.guest_read_deadline_secs",
            self.guest_read_deadline_secs,
            1,
        );
        let window = self.stream.max_window_bytes;
        if !(CHUNK_BYTES..=4 * MIB).contains(&window) || !window.is_multiple_of(CHUNK_BYTES) {
            check.fail(
                "remote_read.stream.max_window_bytes",
                "a chunk multiple, 256 KiB to 4 MiB",
            );
        }
        check.at_most(
            "remote_read.stream.readahead_percent",
            self.stream.readahead_percent,
            100,
        );
        check.range(
            "remote_read.body_stall_percent",
            self.body_stall_percent,
            1,
            100,
        );
        // Below the median more than every second request would be sent twice.
        if !(self.hedge.quantile >= 0.5 && self.hedge.quantile < 1.0) {
            check.fail("remote_read.hedge.quantile", "in [0.5, 1)");
        }
    }
}

#[cfg(test)]
#[path = "remote.test.rs"]
mod tests;
