//! The remote process's settings, read from its view of the node file: the unit's paths, the
//! thread and memory bounds, the keepers' clocks, the provider's limits and the device shape.
//! A term the node file does not carry keeps its design default.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

use agentrun_node_config::RemoteSection;
use agentrun_ublk::DeviceShape;

use crate::bound::BoundSettings;
use crate::driver::DriverSettings;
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
    /// `capacity.disk.refuse_above`, in percent.
    pub refuse_above_percent: u64,
    /// `capacity.disk.usage_refresh_secs`.
    pub measure_every: Duration,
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
            peer_serves: u64::from(provider.limits.max_requests),
            device_queues: u64::from(device.queues),
            max_vcpus,
            encode_threads: u64::from(section.snapshot.encode_threads),
            decoded_cache_mib: remote.decoded_cache_mib,
            window_budget_mib: remote.window_budget_mib,
            background_budget: u64::from(remote.background_budget),
            response_piece_mib: remote.response_piece_mib,
            serving_threads: u64::from(remote.serving_threads),
            background_threads: u64::from(remote.background_threads),
            ..BoundSettings::default()
        };
        let unit = RemoteUnit {
            run_dir: section.node.run_dir.clone(),
            system_dir: section.node.system_dir.clone(),
        };
        let refuse_above = section.capacity.disk.refuse_above.clamp(0.0, 1.0);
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
                background_peer_first: section.remote_read.background_peer_first,
                max_image_devices: narrow(
                    u64::from(block.lower_device.max_devices),
                    crate::driver::MAX_IMAGE_DEVICES,
                ),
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
            refuse_above_percent: (refuse_above * 100.0).round() as u64,
            measure_every: Duration::from_secs(section.capacity.disk.usage_refresh_secs.max(1)),
        }
    }
}

#[cfg(test)]
#[path = "settings.test.rs"]
mod tests;
