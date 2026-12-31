//! The `capacity`, `machine` and `diagnostics` sections: what the node sells, a sandbox's
//! default and bounds, and the diagnostics store.

use std::path::PathBuf;

use serde::Deserialize;

use crate::values::{Check, number};

/// The `[capacity]` section.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CapacitySettings {
    /// CPU overcommit and reserve.
    pub cpu: CpuSettings,
    /// Memory overcommit, reserves and pressure thresholds.
    pub memory: MemorySettings,
    /// Disk overcommit, watermarks, reserves and volumes.
    pub disk: DiskSettings,
    /// The resident overhead charged for each running sandbox.
    pub overhead: OverheadSettings,
    /// The node's own processes' requests.
    pub components: CapacityComponents,
}

/// `[capacity.cpu]`.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CpuSettings {
    /// The CPU overcommit factor, 1 to 32.
    #[serde(deserialize_with = "number")]
    pub overcommit: f64,
    /// CPUs the host keeps.
    pub reserved: u32,
}

impl Default for CpuSettings {
    fn default() -> Self {
        CpuSettings {
            overcommit: 20.0,
            reserved: 1,
        }
    }
}

/// `[capacity.memory]`.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MemorySettings {
    /// The memory overcommit factor, 1 to 16.
    #[serde(deserialize_with = "number")]
    pub overcommit: f64,
    /// MiB the host keeps.
    pub reserved_mib: u64,
    /// The floor of available memory no start's reservation goes below.
    pub min_available_mib: u64,
    /// The most one start reserves of available memory.
    pub start_reserve_mib: u64,
    /// Used memory at which pressure is elevated.
    #[serde(deserialize_with = "number")]
    pub elevated_used_ratio: f64,
    /// The `some avg10` stall, in percent, at which pressure is elevated.
    #[serde(deserialize_with = "number")]
    pub elevated_stall_percent: f64,
    /// Used memory at which pressure is high.
    #[serde(deserialize_with = "number")]
    pub high_used_ratio: f64,
    /// The page cache a VMM's leaf allows beside the guest and its overhead; not charged.
    pub vmm_page_cache_mib: u64,
}

impl Default for MemorySettings {
    fn default() -> Self {
        MemorySettings {
            overcommit: 8.0,
            reserved_mib: 2_048,
            min_available_mib: 1_024,
            start_reserve_mib: 256,
            elevated_used_ratio: 0.85,
            elevated_stall_percent: 10.0,
            high_used_ratio: 0.95,
            vmm_page_cache_mib: 128,
        }
    }
}

/// `[capacity.disk]`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DiskSettings {
    /// The disk overcommit factor, 1 to 16.
    #[serde(deserialize_with = "number")]
    pub overcommit: f64,
    /// Above it the disk guard evicts.
    #[serde(deserialize_with = "number")]
    pub evict_above: f64,
    /// What eviction brings usage down to.
    #[serde(deserialize_with = "number")]
    pub evict_to: f64,
    /// Above it, after eviction, pressure is high.
    #[serde(deserialize_with = "number")]
    pub high_above: f64,
    /// Above it, after eviction, writes that add are refused.
    #[serde(deserialize_with = "number")]
    pub refuse_above: f64,
    /// What the guest volume keeps for the node; 0 keeps a twentieth, at most 16 GiB.
    pub node_reserve_mib: u64,
    /// How often each data directory's filesystem is measured, in seconds.
    pub usage_refresh_secs: u64,
    /// Each mounted disk's role; empty is one `mixed` volume, the first data directory's.
    pub volumes: Vec<VolumeSettings>,
}

impl Default for DiskSettings {
    fn default() -> Self {
        DiskSettings {
            overcommit: 2.0,
            evict_above: 0.85,
            evict_to: 0.75,
            high_above: 0.90,
            refuse_above: 0.95,
            node_reserve_mib: 0,
            usage_refresh_secs: 5,
            volumes: Vec::new(),
        }
    }
}

/// The role of a mounted disk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum VolumeRole {
    /// The OS and node data: sold nothing.
    Internal,
    /// All of it below `refuse_above`, less the node reserve, is sold.
    Sellable,
    /// The same, less its own `reserve_mib`.
    Mixed,
}

impl VolumeRole {
    /// Whether the volume holds guests.
    pub const fn holds_guests(self) -> bool {
        matches!(self, VolumeRole::Sellable | VolumeRole::Mixed)
    }
}

/// `[[capacity.disk.volumes]]`: one mounted disk.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VolumeSettings {
    /// The disk's mount point.
    pub mount: PathBuf,
    /// Its role.
    pub role: VolumeRole,
    /// What a `mixed` volume keeps for the host, in MiB.
    pub reserve_mib: Option<u64>,
}

/// `[capacity.overhead]`: the resident overhead of one running sandbox. Design goals, not
/// measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OverheadSettings {
    /// MiB every VMM holds.
    pub memory_base_mib: u64,
    /// MiB for each GiB of guest memory.
    pub memory_per_guest_gib_mib: u64,
    /// MiB for each vCPU.
    pub memory_per_vcpu_mib: u64,
    /// MiB the remote process holds for one guest.
    pub memory_remote_mib: u64,
    /// CPU millicores beside the guest's vCPUs.
    pub cpu_millicores: u64,
    /// MiB for each GiB of guest memory that a VMM's limit leaves on a PVM host for the shadow
    /// page tables of its guest: a page and its translations for each, of which KVM keeps a
    /// fiftieth of the guest's pages.
    pub pvm_shadow_limit_per_guest_gib_mib: u64,
    /// MiB for each GiB of guest memory that a sandbox is charged on a PVM host for them.
    pub pvm_shadow_charge_per_guest_gib_mib: u64,
}

impl Default for OverheadSettings {
    fn default() -> Self {
        OverheadSettings {
            memory_base_mib: 48,
            memory_per_guest_gib_mib: 16,
            memory_per_vcpu_mib: 4,
            memory_remote_mib: 15,
            cpu_millicores: 0,
            pvm_shadow_limit_per_guest_gib_mib: 41,
            pvm_shadow_charge_per_guest_gib_mib: 21,
        }
    }
}

/// One process's request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComponentRequest {
    /// Memory in MiB: the unit's memory protection.
    pub memory_mib: u64,
    /// CPU in millicores.
    pub cpu_millicores: u64,
}

/// `[capacity.components]`: the node's own processes' requests, which the host keeps out of
/// what it sells and which each unit's memory protection must equal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CapacityComponents {
    /// The control process (`MemoryLow`).
    pub control: ComponentRequest,
    /// The remote process (`MemoryMin`).
    pub remote: ComponentRequest,
    /// The network process (`MemoryLow`).
    pub network: ComponentRequest,
}

impl Default for CapacityComponents {
    fn default() -> Self {
        CapacityComponents {
            control: ComponentRequest {
                memory_mib: 256,
                cpu_millicores: 1_000,
            },
            remote: ComponentRequest {
                memory_mib: 4_096,
                cpu_millicores: 2_000,
            },
            network: ComponentRequest {
                memory_mib: 256,
                cpu_millicores: 1_000,
            },
        }
    }
}

/// Which memory protection a unit holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MemoryProtection {
    /// `MemoryLow`: best-effort protection.
    Low(u64),
    /// `MemoryMin`: hard protection.
    Min(u64),
}

impl CapacityComponents {
    /// The memory of the three processes, in MiB.
    pub fn memory_mib(&self) -> u64 {
        self.control
            .memory_mib
            .saturating_add(self.remote.memory_mib)
            .saturating_add(self.network.memory_mib)
    }

    /// The CPU of the three processes, in millicores.
    pub fn cpu_millicores(&self) -> u64 {
        self.control
            .cpu_millicores
            .saturating_add(self.remote.cpu_millicores)
            .saturating_add(self.network.cpu_millicores)
    }

    /// The memory protection each unit must declare, in MiB: the control and network units a
    /// `MemoryLow`, the remote unit a `MemoryMin`. A unit that declares another refuses the
    /// control process's start.
    pub const fn unit_memory_protection(&self) -> [(&'static str, MemoryProtection); 3] {
        [
            (
                "agentrund.service",
                MemoryProtection::Low(self.control.memory_mib),
            ),
            (
                "agentrund-remote.service",
                MemoryProtection::Min(self.remote.memory_mib),
            ),
            (
                "agentrund-net.service",
                MemoryProtection::Low(self.network.memory_mib),
            ),
        ]
    }
}

impl CapacitySettings {
    pub(crate) fn check(&self, check: &mut Check) {
        check_factor(check, "capacity.cpu.overcommit", self.cpu.overcommit, 32.0);
        check_factor(
            check,
            "capacity.memory.overcommit",
            self.memory.overcommit,
            16.0,
        );
        check_factor(
            check,
            "capacity.disk.overcommit",
            self.disk.overcommit,
            16.0,
        );

        let m = &self.memory;
        if !(m.elevated_used_ratio > 0.0
            && m.elevated_used_ratio < m.high_used_ratio
            && m.high_used_ratio <= 1.0)
        {
            check.fail(
                "capacity.memory",
                "0 < elevated_used_ratio < high_used_ratio <= 1",
            );
        }
        if !(m.elevated_stall_percent > 0.0 && m.elevated_stall_percent <= 100.0) {
            check.fail("capacity.memory.elevated_stall_percent", "in (0, 100]");
        }
        check.at_least("capacity.memory.min_available_mib", m.min_available_mib, 1);
        check.at_least("capacity.memory.start_reserve_mib", m.start_reserve_mib, 1);

        let d = &self.disk;
        if !(d.evict_to > 0.0
            && d.evict_to < d.evict_above
            && d.evict_above <= d.high_above
            && d.high_above <= d.refuse_above
            && d.refuse_above <= 1.0)
        {
            check.fail(
                "capacity.disk",
                "0 < evict_to < evict_above <= high_above <= refuse_above <= 1",
            );
        }
        check.range(
            "capacity.disk.usage_refresh_secs",
            d.usage_refresh_secs,
            1,
            3_600,
        );
        for volume in &d.volumes {
            check.absolute("capacity.disk.volumes.mount", &volume.mount);
            match (volume.role, volume.reserve_mib) {
                (VolumeRole::Mixed, None) => check.fail(
                    "capacity.disk.volumes.reserve_mib",
                    format!(
                        "the mixed volume {} names no reserve",
                        volume.mount.display()
                    ),
                ),
                (VolumeRole::Internal | VolumeRole::Sellable, Some(_)) => check.fail(
                    "capacity.disk.volumes.reserve_mib",
                    format!(
                        "only a mixed volume keeps a reserve ({})",
                        volume.mount.display()
                    ),
                ),
                _ => {}
            }
        }
        let mut mounts: Vec<&PathBuf> = d.volumes.iter().map(|volume| &volume.mount).collect();
        mounts.sort();
        if mounts.windows(2).any(|pair| pair[0] == pair[1]) {
            check.fail("capacity.disk.volumes", "a mount point is named twice");
        }
    }
}

fn check_factor(check: &mut Check, key: &str, factor: f64, max: f64) {
    if !(factor.is_finite() && (1.0..=max).contains(&factor)) {
        check.fail(key, format!("{factor} is not from 1 to {max}"));
    }
}

/// The largest file of the disk format, in MiB: the most memory a sandbox's maxima may name.
pub const DISK_FORMAT_MAX_MIB: u64 = 256 * 1_024;

/// The most vCPUs a sandbox's maxima may name.
pub const MACHINE_VCPUS_LIMIT: u32 = 1_024;

/// The fewest MiB a sandbox's memory may be.
pub const MACHINE_MEM_MIB_FLOOR: u64 = 128;

/// The orders of a guest's free blocks: up to the largest that its kernel hands out.
pub const PAGE_REPORTING_ORDERS: std::ops::RangeInclusive<u32> = 1..=10;

/// The longest that a guest leaves its CPUs' free lists alone, in seconds: an hour.
const TRIM_FREE_LISTS_SECS_MAX: u32 = 3_600;

/// The `[machine]` section: a sandbox's default and bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MachineSettings {
    /// vCPUs of a request that names none.
    pub default_vcpus: u32,
    /// MiB of a request that names none.
    pub default_mem_mib: u64,
    /// The fewest vCPUs.
    pub min_vcpus: u32,
    /// The most vCPUs.
    pub max_vcpus: u32,
    /// The fewest MiB.
    pub min_mem_mib: u64,
    /// The most MiB: the paged-memory ceiling of one sandbox.
    pub max_mem_mib: u64,
    /// The balloon's free page reporting: memory overcommit above 1 and Cloud Hypervisor's
    /// startup reclaim need it.
    pub balloon_free_page_reporting: bool,
    /// The order of the free blocks that every guest reports: 4 KiB times 2 to its power. Unset,
    /// each guest's size and the host's `vm.max_map_count` pick it.
    pub page_reporting_order: Option<u32>,
    /// Leaves the host's huge pages whole in the memory that guests give back: faster to fill
    /// again, and held by the host until it runs short.
    pub given_back_huge_pages: bool,
    /// How often a Linux guest gives back what its CPUs' free lists hold, in seconds; 0 is never.
    /// A guest is told at its start, so another value reaches a sandbox at its next resume and
    /// an adopted guest at the restart of the node's process.
    pub trim_free_lists_secs: u32,
}

impl Default for MachineSettings {
    fn default() -> Self {
        MachineSettings {
            default_vcpus: 2,
            default_mem_mib: 2_048,
            min_vcpus: 1,
            max_vcpus: 16,
            min_mem_mib: 128,
            max_mem_mib: 32_768,
            balloon_free_page_reporting: true,
            page_reporting_order: None,
            given_back_huge_pages: false,
            trim_free_lists_secs: 10,
        }
    }
}

impl MachineSettings {
    pub(crate) fn check(&self, check: &mut Check) {
        if !(0 < self.min_vcpus
            && self.min_vcpus <= self.default_vcpus
            && self.default_vcpus <= self.max_vcpus
            && self.max_vcpus <= MACHINE_VCPUS_LIMIT)
        {
            check.fail(
                "machine",
                "0 < min_vcpus <= default_vcpus <= max_vcpus <= 1024",
            );
        }
        if !(MACHINE_MEM_MIB_FLOOR <= self.min_mem_mib
            && self.min_mem_mib <= self.default_mem_mib
            && self.default_mem_mib <= self.max_mem_mib
            && self.max_mem_mib <= DISK_FORMAT_MAX_MIB)
        {
            check.fail(
                "machine",
                "128 <= min_mem_mib <= default_mem_mib <= max_mem_mib <= 262144",
            );
        }
        if (self.page_reporting_order).is_some_and(|order| !PAGE_REPORTING_ORDERS.contains(&order))
        {
            check.fail("machine.page_reporting_order", "1 to 10");
        }
        if self.trim_free_lists_secs > TRIM_FREE_LISTS_SECS_MAX {
            check.fail("machine.trim_free_lists_secs", "0 to 3600");
        }
    }

    /// Whether the maxima fit what the node sells: one sandbox of the most vCPUs and memory.
    pub fn fits_sellable(&self, sellable_vcpu_millicores: u64, sellable_memory_mib: u64) -> bool {
        u64::from(self.max_vcpus).saturating_mul(1_000) <= sellable_vcpu_millicores
            && self.max_mem_mib <= sellable_memory_mib
    }
}

/// The `[diagnostics]` section: the diagnostics store.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DiagnosticsSettings {
    /// Hours a record is kept.
    pub retention_hours: u64,
    /// The store's most MiB.
    pub max_mib: u64,
    /// Samples kept a sandbox.
    pub keep_samples: u64,
    /// Events kept a sandbox.
    pub keep_events: u64,
    /// How often the guests are drained, in seconds.
    pub drain_period_secs: u64,
    /// Threads that drain.
    pub drain_threads: u64,
    /// The guest's sampling period, in seconds.
    pub period_secs: u64,
    /// Processes a sample names.
    pub top_n: u64,
    /// The share of the store at which old records are dropped, in percent.
    pub watermark_percent: u64,
}

impl Default for DiagnosticsSettings {
    fn default() -> Self {
        DiagnosticsSettings {
            retention_hours: 72,
            max_mib: 1_024,
            keep_samples: 60,
            keep_events: 8,
            drain_period_secs: 30,
            drain_threads: 4,
            period_secs: 5,
            top_n: 10,
            watermark_percent: 75,
        }
    }
}

impl DiagnosticsSettings {
    pub(crate) fn check(&self, check: &mut Check, node_reserve_mib: u64) {
        check.range(
            "diagnostics.retention_hours",
            self.retention_hours,
            1,
            8_760,
        );
        check.at_least("diagnostics.max_mib", self.max_mib, 16);
        if node_reserve_mib > 0 {
            check.at_most("diagnostics.max_mib", self.max_mib, node_reserve_mib / 4);
        }
        check.range("diagnostics.keep_samples", self.keep_samples, 1, 10_000);
        check.range("diagnostics.keep_events", self.keep_events, 1, 10_000);
        check.range(
            "diagnostics.drain_period_secs",
            self.drain_period_secs,
            1,
            60,
        );
        check.range("diagnostics.drain_threads", self.drain_threads, 1, 64);
        check.range("diagnostics.period_secs", self.period_secs, 1, 60);
        check.range("diagnostics.top_n", self.top_n, 1, 32);
        check.at_most("diagnostics.watermark_percent", self.watermark_percent, 100);
    }
}

#[cfg(test)]
#[path = "capacity.test.rs"]
mod tests;
