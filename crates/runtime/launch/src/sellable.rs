//! What a node sells, derived once at start from its host and its settings.

use snafu::OptionExt;

use crate::charge::{Charge, MILLICORES_PER_VCPU, Overcommit};
use crate::error::{
    HostTooSmallSnafu, OvercommitWithoutReportingSnafu, OverflowSnafu, Result, invalid,
};

/// The most the node reserve keeps when its setting is 0, in MiB.
pub const NODE_RESERVE_MAX_MIB: u64 = 16 * 1_024;

/// The most sandboxes a node may be set to hold.
pub const MAX_SANDBOXES_LIMIT: u64 = 1 << 20;

/// The scale of a watermark: millionths of a filesystem or of the host.
pub const PPM: u64 = 1_000_000;

/// The role of a filesystem that holds a data directory: the guest volume is sold as one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum VolumeRole {
    /// All of it below `refuse_above`, less the node reserve, is sold.
    Sellable,
    /// The same, less its own reserve for the host.
    Mixed {
        /// MiB the host keeps of this filesystem.
        reserve_mib: u64,
    },
}

/// One filesystem of the guest volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GuestVolume {
    /// The filesystem's size in MiB.
    pub size_mib: u64,
    /// Its role.
    pub role: VolumeRole,
}

impl GuestVolume {
    /// The volume a node uses when it names none: the first data directory's filesystem,
    /// `mixed`, keeping a tenth for the host.
    pub const fn default_mixed(size_mib: u64) -> Self {
        GuestVolume {
            size_mib,
            role: VolumeRole::Mixed {
                reserve_mib: size_mib / 10,
            },
        }
    }
}

/// The host as the node measures it at start.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct HostFacts {
    /// Physical memory in MiB.
    pub physical_memory_mib: u64,
    /// Logical CPUs.
    pub logical_cpus: u32,
    /// Each filesystem that holds a data directory.
    pub guest_volumes: Vec<GuestVolume>,
    /// Whether native networking is on: without it the node sells no network slot.
    pub native_networking: bool,
    /// Whether the guests' balloons report free pages: a memory factor above 1 needs it.
    pub free_page_reporting: bool,
}

/// The node's own processes' requests, which the host keeps out of what it sells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ComponentRequests {
    /// Memory of the control, remote and network processes, in MiB.
    pub memory_mib: u64,
    /// CPU of the same, in millicores.
    pub cpu_millicores: u64,
}

impl Default for ComponentRequests {
    fn default() -> Self {
        // Control, remote and network.
        ComponentRequests {
            memory_mib: 256 + 4_096 + 256,
            cpu_millicores: 1_000 + 2_000 + 1_000,
        }
    }
}

/// The settings that decide what a node sells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SellableSettings {
    /// `node.max_sandboxes`.
    pub max_sandboxes: u64,
    /// `admission.max_network_slots`.
    pub max_network_slots: u64,
    /// `capacity.cpu.overcommit`.
    pub cpu_overcommit: Overcommit,
    /// `capacity.cpu.reserved`, in millicores.
    pub cpu_reserved_millicores: u64,
    /// `capacity.memory.overcommit`.
    pub memory_overcommit: Overcommit,
    /// `capacity.memory.reserved_mib`.
    pub memory_reserved_mib: u64,
    /// `capacity.disk.overcommit`.
    pub disk_overcommit: Overcommit,
    /// `capacity.disk.refuse_above`, in millionths.
    pub disk_refuse_above_ppm: u64,
    /// `capacity.disk.node_reserve_mib`; 0 keeps a twentieth of the guest volume, at most
    /// 16 GiB.
    pub disk_node_reserve_mib: u64,
    /// `capacity.components.*`, summed.
    pub components: ComponentRequests,
}

/// What a node sells: the ceiling of each resource of its capacity ledger.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Sellable {
    ceiling: Charge,
    schedulable_memory_mib: u64,
    guest_volume_mib: u64,
    node_reserve_mib: u64,
}

impl Sellable {
    /// Derives what the node sells from its host and settings:
    ///
    /// - schedulable memory = physical − reserved − components; sellable = that × the memory
    ///   factor;
    /// - sellable vCPUs = (logical CPUs − reserved − components) × the CPU factor;
    /// - sellable disk = (Σ volume × `refuse_above` − each mixed volume's reserve − the node
    ///   reserve) × the disk factor.
    ///
    /// A host whose reserves take all of a resource, and a memory factor above 1 without free
    /// page reporting, refuse the node's start.
    pub fn derive(host: &HostFacts, settings: &SellableSettings) -> Result<Sellable> {
        if settings.max_sandboxes == 0 || settings.max_sandboxes > MAX_SANDBOXES_LIMIT {
            return invalid("max_sandboxes", "from 1 to 1,048,576");
        }
        if settings.disk_refuse_above_ppm == 0 || settings.disk_refuse_above_ppm > PPM {
            return invalid("refuse_above", "in (0, 1]");
        }
        if settings.memory_overcommit.overcommits() && !host.free_page_reporting {
            return OvercommitWithoutReportingSnafu.fail();
        }
        if host.guest_volumes.is_empty() {
            return invalid("guest volume", "no filesystem holds a data directory");
        }

        let schedulable_memory_mib = host
            .physical_memory_mib
            .checked_sub(settings.memory_reserved_mib)
            .and_then(|left| left.checked_sub(settings.components.memory_mib))
            .filter(|left| *left > 0)
            .context(HostTooSmallSnafu { resource: "memory" })?;
        let memory = settings.memory_overcommit.sell(schedulable_memory_mib)?;

        let cpu_millicores = u64::from(host.logical_cpus)
            .checked_mul(MILLICORES_PER_VCPU)
            .context(OverflowSnafu { what: "host CPUs" })?;
        let schedulable_millicores = cpu_millicores
            .checked_sub(settings.cpu_reserved_millicores)
            .and_then(|left| left.checked_sub(settings.components.cpu_millicores))
            .filter(|left| *left > 0)
            .context(HostTooSmallSnafu { resource: "vCPU" })?;
        let vcpu = settings.cpu_overcommit.sell(schedulable_millicores)?;

        let mut guest_volume_mib: u64 = 0;
        let mut below_refuse: u64 = 0;
        let mut host_reserve: u64 = 0;
        for volume in &host.guest_volumes {
            guest_volume_mib =
                guest_volume_mib
                    .checked_add(volume.size_mib)
                    .context(OverflowSnafu {
                        what: "guest volume",
                    })?;
            let usable = u128::from(volume.size_mib) * u128::from(settings.disk_refuse_above_ppm)
                / u128::from(PPM);
            // At most the volume's size, so it fits u64.
            below_refuse = below_refuse
                .checked_add(u64::try_from(usable).unwrap_or(volume.size_mib))
                .context(OverflowSnafu {
                    what: "guest volume",
                })?;
            if let VolumeRole::Mixed { reserve_mib } = volume.role {
                host_reserve = host_reserve
                    .checked_add(reserve_mib)
                    .context(OverflowSnafu {
                        what: "host reserve",
                    })?;
            }
        }
        let node_reserve_mib = match settings.disk_node_reserve_mib {
            0 => (guest_volume_mib / 20).min(NODE_RESERVE_MAX_MIB),
            reserve => reserve,
        };
        let sellable_disk = below_refuse
            .checked_sub(host_reserve)
            .and_then(|left| left.checked_sub(node_reserve_mib))
            .filter(|left| *left > 0)
            .context(HostTooSmallSnafu { resource: "disk" })?;
        let disk = settings.disk_overcommit.sell(sellable_disk)?;

        let network_slots = if host.native_networking {
            settings.max_network_slots
        } else {
            0
        };

        Ok(Sellable {
            ceiling: Charge::new(settings.max_sandboxes, vcpu, memory, disk, network_slots),
            schedulable_memory_mib,
            guest_volume_mib,
            node_reserve_mib,
        })
    }

    /// The ceiling of each resource: what the ledger may charge in all.
    pub const fn ceiling(&self) -> Charge {
        self.ceiling
    }

    /// Schedulable memory before the factor, in MiB.
    pub const fn schedulable_memory_mib(&self) -> u64 {
        self.schedulable_memory_mib
    }

    /// The guest volume's size, in MiB.
    pub const fn guest_volume_mib(&self) -> u64 {
        self.guest_volume_mib
    }

    /// What the guest volume keeps out for the node, in MiB.
    pub const fn node_reserve_mib(&self) -> u64 {
        self.node_reserve_mib
    }
}

#[cfg(test)]
#[path = "sellable.test.rs"]
mod tests;
