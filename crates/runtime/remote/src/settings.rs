//! The remote process's settings, read from its view of the node file: the unit's paths, the
//! thread and memory bounds, the keepers' clocks, the provider's limits and the device shape.
//! A term the node file does not carry keeps its design default.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use agentrun_node_config::{Choice, RemoteSection, Switch};
use agentrun_remote_reads::{EngineSettings, FloorRules, ReadTerms, SchedulerSettings};
use agentrun_ublk::DeviceShape;

use crate::bound::BoundSettings;
use crate::driver::instances::IdleDevices;
use crate::driver::{DriverSettings, PagerTerms};
use crate::keeper::KeeperSettings;
use crate::peer::{AdmissionLimits, ProviderSettings};
use crate::process::RemoteUnit;

/// Everything the remote process reads of the node file.
#[derive(Clone, Debug, PartialEq)]
pub struct ProcessSettings {
    pub unit: RemoteUnit,
    pub bounds: BoundSettings,
    pub keeper: KeeperSettings,
    pub driver: DriverSettings,
    /// Whether the node serves its peers, and where.
    pub provider_enabled: bool,
    pub provider_bind: SocketAddr,
    pub admission: AdmissionLimits,
    pub provider: ProviderSettings,
    /// The endpoint IDs a provider serves; empty serves the cluster's current members.
    pub allowed_endpoints: Vec<String>,
    /// The node's range identity (`remote_block.range_identity_path`, else
    /// `<system_dir>/range-identity.key`).
    pub range_identity: PathBuf,
    /// The hydration store's directories; empty is `hydrated/` in each data directory, which
    /// the caller resolves.
    pub hydration_dirs: Vec<PathBuf>,
    /// Whether a fill checks a whole object against its digest (`hydration.verify_digest`).
    pub verify_digest: bool,
    /// `capacity.disk.evict_above`, in percent.
    pub evict_above_percent: u64,
    /// `capacity.disk.refuse_above`, in percent.
    pub refuse_above_percent: u64,
    /// `capacity.disk.usage_refresh_secs`.
    pub measure_every: Duration,
    /// Where the process serves `GET /metrics` (`remote.metrics_listen`).
    pub metrics_listen: SocketAddr,
    /// The read engine's settings: the `[remote]` floors, ceiling and budgets.
    pub engine: EngineSettings,
    /// The share of a request's timeout after which the origin's silent body is given up
    /// (`remote_read.body_stall_percent`).
    pub body_stall_percent: u32,
    /// Whether the startup floor follows the origin (`remote.startup_floor_follows`).
    pub floor_follows: bool,
}

/// The read engine's settings of `remote`: each floor 0 is its default (startup 8, memory fills 64
/// or what the budget has beside the others, disk fills and uploads 1), the startup floor's rules are the node file's, and the window budget is in MiB.
/// A read of one origin is hedged at `hedge_quantile` (`remote_read.hedge.quantile`).
pub fn engine_settings(
    remote: &agentrun_node_config::RemoteSettings,
    hedge_quantile: f64,
) -> EngineSettings {
    let defaults = SchedulerSettings::default();
    let floor = |value: u32, default: usize| match value {
        0 => default,
        value => narrow(u64::from(value), default),
    };
    let scheduler = SchedulerSettings {
        demand_ceiling: narrow(u64::from(remote.demand_ceiling), defaults.demand_ceiling),
        background_budget: narrow(
            u64::from(remote.background_budget),
            defaults.background_budget,
        ),
        startup_floor: floor(remote.startup_floor, defaults.startup_floor),
        memory_fill_floor: narrow(
            u64::from(remote.memory_fill_floor_used()),
            defaults.memory_fill_floor,
        ),
        disk_fill_floor: floor(remote.disk_fill_floor, defaults.disk_fill_floor),
        publish_floor: floor(remote.publish_floor, defaults.publish_floor),
        floor_rules: FloorRules {
            window: Duration::from_millis(remote.floor_window_ms.max(1)),
            hold: Duration::from_millis(remote.floor_hold_ms),
            raise_percent: remote.floor_raise_percent,
            queue_percent: remote.floor_queue_percent,
            cut_percent: remote.floor_cut_percent,
        },
        ..defaults
    };
    EngineSettings {
        scheduler,
        window_budget: remote.window_budget_mib.saturating_mul(1 << 20),
        hedge_quantile,
        ..EngineSettings::default()
    }
}

/// How every broker of the process reads, from `remote_read`.
pub fn read_terms(read: &agentrun_node_config::RemoteReadSettings) -> ReadTerms {
    ReadTerms {
        hedge: read.hedge.enabled,
        background_peer_first: read.background_peer_first,
        max_window_bytes: read.stream.max_window_bytes,
        readahead: read.stream.readahead,
        readahead_percent: narrow(u64::from(read.stream.readahead_percent), 100),
        guest_deadline: Duration::from_secs(read.guest_read_deadline_secs),
    }
}

fn narrow<T: TryFrom<u64>>(value: u64, fallback: T) -> T {
    T::try_from(value).unwrap_or(fallback)
}

impl ProcessSettings {
    /// The settings of `section` on a host of `max_vcpus` virtual CPUs per guest.
    pub fn from_section(section: &RemoteSection<'_>, max_vcpus: u64) -> Self {
        let remote = section.remote;
        let block = section.remote_block;
        let provider = &block.range_provider;
        let device = block.device;
        let bounds = BoundSettings {
            device_ring_threads: u64::from(remote.device_ring_threads),
            device_io_threads: u64::from(remote.device_io_threads),
            device_read_threads: u64::from(remote.device_read_threads),
            peer_serves: u64::from(provider.limits.max_requests),
            device_queues: u64::from(device.queues),
            max_vcpus,
            max_sandboxes: section.node.max_sandboxes,
            encode_threads: u64::from(section.snapshot.encode_threads),
            decoded_cache_mib: remote.decoded_cache_mib,
            chain_index_mib: remote.chain_index_mib,
            window_budget_mib: remote.window_budget_mib,
            background_budget: u64::from(remote.background_budget),
            demand_ceiling: u64::from(remote.demand_ceiling),
            serving_threads: u64::from(remote.serving_threads),
            background_threads: u64::from(remote.background_threads),
            ..BoundSettings::default()
        };
        let unit = RemoteUnit {
            run_dir: section.node.run_dir.clone(),
            system_dir: section.node.system_dir.clone(),
        };
        let percent = |share: f64| (share.clamp(0.0, 1.0) * 100.0).round() as u64;
        ProcessSettings {
            range_identity: block
                .range_identity_path
                .clone()
                .unwrap_or_else(|| unit.range_identity()),
            unit,
            bounds,
            keeper: KeeperSettings {
                worker_stall: Duration::from_secs(device.worker_stall_secs),
                guest_read_deadline: Duration::from_secs(
                    section.remote_read.guest_read_deadline_secs,
                ),
            },
            driver: DriverSettings {
                disk: DeviceShape {
                    queues: narrow(u64::from(device.queues), DeviceShape::DEFAULT.queues),
                    queue_depth: narrow(
                        u64::from(device.queue_depth),
                        DeviceShape::DEFAULT.queue_depth,
                    ),
                    max_io_bytes: narrow(device.max_io_bytes, DeviceShape::DEFAULT.max_io_bytes),
                },
                reads: read_terms(section.remote_read),
                max_image_devices: narrow(
                    u64::from(block.lower_device.max_devices),
                    crate::driver::MAX_IMAGE_DEVICES,
                ),
                playback_bytes: match (block.playback, block.playback_budget_mib) {
                    (Switch::Off, _) => 0,
                    (Switch::On, 0) => crate::driver::images::PLAYED_BYTES,
                    (Switch::On, mib) => mib.saturating_mul(1 << 20),
                },
                memory_read_ahead_kib: remote.memory_read_ahead_kib,
                image_read_ahead_kib: remote.image_read_ahead_kib,
                idle: IdleDevices {
                    most: section.pool.ublk.disk.started_high_watermark as usize,
                    time: Duration::from_secs(section.pool.ublk.disk.started_idle_secs),
                },
                pager: (section.remote_memory.userfaultfd != Choice::Off).then_some(PagerTerms {
                    takes_over: section.remote_memory.pager_recovery,
                }),
            },
            provider_enabled: provider.enabled,
            provider_bind: provider.bind_addr,
            admission: AdmissionLimits {
                max_requests: provider.limits.max_requests,
                concurrency_limit: provider.concurrency_limit,
                background_percent: provider.limits.background_percent,
                max_buffered_bytes: provider.limits.max_buffered_bytes,
                max_consumers: narrow(u64::from(provider.limits.max_consumers), usize::MAX),
            },
            allowed_endpoints: provider.allowed_endpoints.clone(),
            provider: ProviderSettings {
                max_read_bytes: provider.max_read_bytes,
                ..ProviderSettings::default()
            },
            hydration_dirs: section.hydration.dirs.clone(),
            // The reads that may wait run under as many permits as the serving runtime's
            // blocking threads count for them.
            engine: EngineSettings {
                waiting_read_threads: narrow(
                    bounds.waiting_read_threads,
                    EngineSettings::default().waiting_read_threads,
                ),
                ..engine_settings(remote, section.remote_read.hedge.quantile)
            },
            body_stall_percent: section.remote_read.body_stall_percent,
            floor_follows: remote.startup_floor_follows,
            verify_digest: section.hydration.verify_digest,
            metrics_listen: remote.metrics_listen,
            evict_above_percent: percent(section.capacity.disk.evict_above),
            refuse_above_percent: percent(section.capacity.disk.refuse_above),
            measure_every: Duration::from_secs(section.capacity.disk.usage_refresh_secs.max(1)),
        }
    }
}

#[cfg(test)]
#[path = "settings.test.rs"]
mod tests;
