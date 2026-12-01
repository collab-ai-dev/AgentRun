//! What a sandbox costs the capacity ledger: the five resources a node sells, the charge vector,
//! the overcommit factors as exact fixed point, and the one function that charges a sandbox.

use std::fmt;

use agentrun_scheduling::{
    DISK, MEMORY, NATIVE_NETWORK_SLOTS, ResourceName, ResourceVector, SANDBOX, VCPU,
};
use snafu::OptionExt;

use crate::error::{DiskBelowTemplateSnafu, OverflowSnafu, Result, invalid};

/// One MiB in bytes.
pub const MIB: u64 = 1 << 20;

/// Millicores in one vCPU.
pub const MILLICORES_PER_VCPU: u64 = 1_000;

/// A resource the node sells.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Resource {
    /// Sandbox slots (a count, accounted by request).
    Sandbox,
    /// Virtual CPUs, in millicores (accounted by limit).
    Vcpu,
    /// Memory, in MiB (bytes on the wire, quantum 1 MiB).
    Memory,
    /// Disk, in MiB (bytes on the wire, quantum 1 MiB).
    Disk,
    /// Native network slots (a count, accounted by request).
    NetworkSlots,
}

impl Resource {
    /// Every resource, in the order of the charge vector.
    pub const ALL: [Resource; 5] = [
        Resource::Sandbox,
        Resource::Vcpu,
        Resource::Memory,
        Resource::Disk,
        Resource::NetworkSlots,
    ];

    /// The resource's name in the scheduling catalog.
    pub const fn name(self) -> &'static str {
        match self {
            Resource::Sandbox => SANDBOX,
            Resource::Vcpu => VCPU,
            Resource::Memory => MEMORY,
            Resource::Disk => DISK,
            Resource::NetworkSlots => NATIVE_NETWORK_SLOTS,
        }
    }

    /// The resource as a refusal's detail names it.
    pub const fn label(self) -> &'static str {
        match self {
            Resource::Sandbox => "sandboxes",
            Resource::Vcpu => "vCPU",
            Resource::Memory => "memory",
            Resource::Disk => "disk",
            Resource::NetworkSlots => "network slots",
        }
    }

    /// The unit of the ledger's quantity of this resource.
    pub const fn unit(self) -> &'static str {
        match self {
            Resource::Sandbox | Resource::NetworkSlots => "",
            Resource::Vcpu => " millicores",
            Resource::Memory | Resource::Disk => " MiB",
        }
    }

    const fn index(self) -> usize {
        self as usize
    }
}

impl fmt::Display for Resource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

/// A quantity of each resource the node sells: a sandbox's charge, a ledger's total, a ceiling.
/// Memory and disk are in MiB, vCPUs in millicores.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Charge {
    quantities: [u64; 5],
}

impl Charge {
    /// The empty charge.
    pub const ZERO: Charge = Charge { quantities: [0; 5] };

    /// A charge of these quantities.
    pub const fn new(
        sandboxes: u64,
        vcpu_millicores: u64,
        memory_mib: u64,
        disk_mib: u64,
        network_slots: u64,
    ) -> Self {
        Charge {
            quantities: [
                sandboxes,
                vcpu_millicores,
                memory_mib,
                disk_mib,
                network_slots,
            ],
        }
    }

    /// The quantity of `resource`.
    pub const fn get(&self, resource: Resource) -> u64 {
        self.quantities[resource.index()]
    }

    /// The charge with `resource` set to `quantity`.
    pub const fn with(mut self, resource: Resource, quantity: u64) -> Self {
        self.quantities[resource.index()] = quantity;
        self
    }

    /// Sandbox slots.
    pub const fn sandboxes(&self) -> u64 {
        self.get(Resource::Sandbox)
    }

    /// vCPU millicores.
    pub const fn vcpu_millicores(&self) -> u64 {
        self.get(Resource::Vcpu)
    }

    /// Memory in MiB.
    pub const fn memory_mib(&self) -> u64 {
        self.get(Resource::Memory)
    }

    /// Disk in MiB.
    pub const fn disk_mib(&self) -> u64 {
        self.get(Resource::Disk)
    }

    /// Native network slots.
    pub const fn network_slots(&self) -> u64 {
        self.get(Resource::NetworkSlots)
    }

    /// Whether every quantity is 0.
    pub fn is_zero(&self) -> bool {
        self.quantities.iter().all(|quantity| *quantity == 0)
    }

    /// The sum, or `None` when a quantity overflows.
    pub fn checked_add(&self, other: &Charge) -> Option<Charge> {
        let mut out = *self;
        for (sum, add) in out.quantities.iter_mut().zip(other.quantities) {
            *sum = sum.checked_add(add)?;
        }
        Some(out)
    }

    /// The difference, or `None` when a quantity of `other` is larger.
    pub fn checked_sub(&self, other: &Charge) -> Option<Charge> {
        let mut out = *self;
        for (left, sub) in out.quantities.iter_mut().zip(other.quantities) {
            *left = left.checked_sub(sub)?;
        }
        Some(out)
    }

    /// The difference, each quantity at least 0: what `self` holds beyond `other`.
    pub fn saturating_sub(&self, other: &Charge) -> Charge {
        let mut out = *self;
        for (left, sub) in out.quantities.iter_mut().zip(other.quantities) {
            *left = left.saturating_sub(sub);
        }
        out
    }

    /// The larger quantity of each resource.
    pub fn max(&self, other: &Charge) -> Charge {
        let mut out = *self;
        for (left, right) in out.quantities.iter_mut().zip(other.quantities) {
            *left = (*left).max(right);
        }
        out
    }

    /// Whether each quantity is at most `limit`'s.
    pub fn fits_within(&self, limit: &Charge) -> bool {
        self.quantities
            .iter()
            .zip(limit.quantities)
            .all(|(quantity, limit)| *quantity <= limit)
    }

    /// The first resource, in vector order, of which `self` asks more than `room` holds, with
    /// what was asked and what is left.
    pub fn shortfall(&self, room: &Charge) -> Option<Shortfall> {
        Resource::ALL.into_iter().find_map(|resource| {
            let asked = self.get(resource);
            let left = room.get(resource);
            (asked > left).then_some(Shortfall {
                resource,
                asked,
                left,
            })
        })
    }

    /// The charge as the scheduling vocabulary's resource vector, in the catalog's units:
    /// memory and disk in bytes, vCPUs in millicores. Every resource is named, zero or not.
    pub fn to_resource_vector(&self) -> Result<ResourceVector> {
        let mut entries = Vec::with_capacity(Resource::ALL.len());
        for resource in Resource::ALL {
            let quantity = self.get(resource);
            let quantity = match resource {
                Resource::Memory | Resource::Disk => {
                    quantity.checked_mul(MIB).context(OverflowSnafu {
                        what: "resource bytes",
                    })?
                }
                Resource::Sandbox | Resource::Vcpu | Resource::NetworkSlots => quantity,
            };
            let name = ResourceName::parse(resource.name())
                .ok()
                .context(OverflowSnafu {
                    what: "resource name",
                })?;
            entries.push((name, quantity));
        }
        ResourceVector::from_entries(entries)
            .ok()
            .context(OverflowSnafu {
                what: "resource vector",
            })
    }

    /// The charge a resource vector in the catalog's units asks for: bytes are rounded up to
    /// whole MiB, and a resource the node does not sell is refused.
    pub fn from_resource_vector(vector: &ResourceVector) -> Result<Charge> {
        let mut charge = Charge::ZERO;
        for (name, quantity) in vector.iter() {
            let Some(resource) = Resource::ALL
                .into_iter()
                .find(|resource| resource.name() == name.as_str())
            else {
                return invalid("resource vector", "names a resource the node does not sell");
            };
            let quantity = match resource {
                Resource::Memory | Resource::Disk => quantity.div_ceil(MIB),
                Resource::Sandbox | Resource::Vcpu | Resource::NetworkSlots => quantity,
            };
            charge = charge.with(resource, quantity);
        }
        Ok(charge)
    }
}

impl fmt::Debug for Charge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Charge")
            .field("sandboxes", &self.sandboxes())
            .field("vcpu_millicores", &self.vcpu_millicores())
            .field("memory_mib", &self.memory_mib())
            .field("disk_mib", &self.disk_mib())
            .field("network_slots", &self.network_slots())
            .finish()
    }
}

impl fmt::Display for Charge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} sandboxes, {} vCPU millicores, {} MiB memory, {} MiB disk, {} network slots",
            self.sandboxes(),
            self.vcpu_millicores(),
            self.memory_mib(),
            self.disk_mib(),
            self.network_slots()
        )
    }
}

/// The resource a charge does not fit: what was asked and what is left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Shortfall {
    /// The resource that is short.
    pub resource: Resource,
    /// What the admission asked.
    pub asked: u64,
    /// What the ceiling has left.
    pub left: u64,
}

impl fmt::Display for Shortfall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let unit = self.resource.unit();
        write!(
            f,
            "{} short: asked {}{unit}, left {}{unit}",
            self.resource.label(),
            self.asked,
            self.left
        )
    }
}

/// The scale of an overcommit factor: thousandths.
pub const OVERCOMMIT_SCALE: u64 = 1_000;

/// An overcommit factor, held exactly in thousandths so that every charge is integer arithmetic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Overcommit(u64);

impl Overcommit {
    /// No overcommit.
    pub const ONE: Overcommit = Overcommit(OVERCOMMIT_SCALE);

    /// The most a CPU factor may be.
    pub const CPU_MAX: u64 = 32;
    /// The most a memory or disk factor may be.
    pub const MEMORY_MAX: u64 = 16;
    /// The most a disk factor may be.
    pub const DISK_MAX: u64 = 16;

    /// A factor of `thousandths / 1000`, from 1 to `max`.
    pub fn from_thousandths(thousandths: u64, max: u64) -> Result<Self> {
        if thousandths < OVERCOMMIT_SCALE {
            return invalid("overcommit factor", "below 1");
        }
        if thousandths > max.saturating_mul(OVERCOMMIT_SCALE) {
            return invalid("overcommit factor", "above its maximum");
        }
        Ok(Overcommit(thousandths))
    }

    /// The factor of a configuration's decimal value, rounded to the nearest thousandth, from 1
    /// to `max`.
    pub fn from_factor(factor: f64, max: u64) -> Result<Self> {
        if !factor.is_finite() {
            return invalid("overcommit factor", "not a finite number");
        }
        let scaled = (factor * OVERCOMMIT_SCALE as f64).round();
        if scaled < OVERCOMMIT_SCALE as f64 {
            return invalid("overcommit factor", "below 1");
        }
        if scaled > (max.saturating_mul(OVERCOMMIT_SCALE)) as f64 {
            return invalid("overcommit factor", "above its maximum");
        }
        // In range [1000, max * 1000], so the cast is exact.
        Overcommit::from_thousandths(scaled as u64, max)
    }

    /// The factor in thousandths.
    pub const fn thousandths(self) -> u64 {
        self.0
    }

    /// Whether the factor is above 1.
    pub const fn overcommits(self) -> bool {
        self.0 > OVERCOMMIT_SCALE
    }

    /// `quantity` times the factor, rounded down: what a host's quantity sells as.
    pub fn sell(self, quantity: u64) -> Result<u64> {
        let product = u128::from(quantity) * u128::from(self.0) / u128::from(OVERCOMMIT_SCALE);
        u64::try_from(product).ok().context(OverflowSnafu {
            what: "sellable quantity",
        })
    }

    /// `quantity` times the factor, rounded up: what a resident cost is charged.
    pub fn charge(self, quantity: u64) -> Result<u64> {
        let product =
            (u128::from(quantity) * u128::from(self.0)).div_ceil(u128::from(OVERCOMMIT_SCALE));
        u64::try_from(product).ok().context(OverflowSnafu {
            what: "charged quantity",
        })
    }
}

impl fmt::Display for Overcommit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}.{:03}",
            self.0 / OVERCOMMIT_SCALE,
            self.0 % OVERCOMMIT_SCALE
        )
    }
}

/// The resident overhead of one running sandbox beside its guest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Overhead {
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
}

impl Default for Overhead {
    fn default() -> Self {
        Overhead {
            memory_base_mib: 48,
            memory_per_guest_gib_mib: 16,
            memory_per_vcpu_mib: 4,
            memory_remote_mib: 15,
            cpu_millicores: 0,
        }
    }
}

impl Overhead {
    /// The overhead the VMM itself holds resident for a guest of this shape, in MiB: the base,
    /// the share of guest memory (rounded up to a whole MiB) and the share of vCPUs.
    pub fn vmm_resident_mib(&self, vcpus: u32, guest_mib: u64) -> Result<u64> {
        let per_guest = u128::from(self.memory_per_guest_gib_mib) * u128::from(guest_mib);
        let per_guest = u64::try_from(per_guest.div_ceil(1_024))
            .ok()
            .context(OverflowSnafu {
                what: "memory overhead",
            })?;
        let per_vcpu = self
            .memory_per_vcpu_mib
            .checked_mul(u64::from(vcpus))
            .context(OverflowSnafu {
                what: "memory overhead",
            })?;
        self.memory_base_mib
            .checked_add(per_guest)
            .and_then(|sum| sum.checked_add(per_vcpu))
            .context(OverflowSnafu {
                what: "memory overhead",
            })
    }

    /// The whole memory overhead of a guest of this shape, in MiB: the VMM's and the remote
    /// process's share.
    pub fn memory_mib(&self, vcpus: u32, guest_mib: u64) -> Result<u64> {
        self.vmm_resident_mib(vcpus, guest_mib)?
            .checked_add(self.memory_remote_mib)
            .context(OverflowSnafu {
                what: "memory overhead",
            })
    }
}

/// What a sandbox asks of the node: its shape, its disks and whether it holds a native network
/// slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SandboxDemand {
    /// vCPUs.
    pub vcpus: u32,
    /// Guest memory in MiB.
    pub memory_mib: u64,
    /// The root's disk in MiB: the template's writable disk, or more where the request states
    /// more.
    pub disk_mib: u64,
    /// Scratch disks beside the root, in MiB.
    pub scratch_mib: u64,
    /// Whether the sandbox holds a native network slot.
    pub native_network: bool,
}

impl SandboxDemand {
    /// The root disk a start is charged: the template's writable disk, which every checkpoint
    /// keeps, or the request's where it states more. A request that states less is refused.
    pub fn root_disk_mib(template_mib: u64, requested_mib: Option<u64>) -> Result<u64> {
        match requested_mib {
            None => Ok(template_mib),
            Some(requested_mib) if requested_mib >= template_mib => Ok(requested_mib),
            Some(requested_mib) => DiskBelowTemplateSnafu {
                requested_mib,
                template_mib,
            }
            .fail(),
        }
    }
}

/// What a row of the node store is charged, by its state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChargedState {
    /// An ended row: nothing.
    Ended,
    /// A paused (local) or archiving row: its disk, and its scratch disks where its checkpoint
    /// keeps them.
    Paused {
        /// Whether the checkpoint keeps the scratch disks.
        keeps_scratch: bool,
    },
    /// Every other state, idle warm stock included: guest, overhead, disk, network slot.
    Running,
}

/// The one function that charges a sandbox: the overhead, and the overcommit factors it is
/// multiplied by because it is resident whatever the guest touches.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChargePolicy {
    overhead: Overhead,
    cpu_overcommit: Overcommit,
    memory_overcommit: Overcommit,
}

impl ChargePolicy {
    /// The policy of these settings.
    pub const fn new(
        overhead: Overhead,
        cpu_overcommit: Overcommit,
        memory_overcommit: Overcommit,
    ) -> Self {
        ChargePolicy {
            overhead,
            cpu_overcommit,
            memory_overcommit,
        }
    }

    /// The overhead.
    pub const fn overhead(&self) -> &Overhead {
        &self.overhead
    }

    /// The charge of a sandbox in `state`.
    pub fn charge(&self, demand: &SandboxDemand, state: ChargedState) -> Result<Charge> {
        match state {
            ChargedState::Ended => Ok(Charge::ZERO),
            ChargedState::Paused { keeps_scratch } => {
                let disk = if keeps_scratch {
                    demand
                        .disk_mib
                        .checked_add(demand.scratch_mib)
                        .context(OverflowSnafu {
                            what: "disk charge",
                        })?
                } else {
                    demand.disk_mib
                };
                Ok(Charge::new(0, 0, 0, disk, 0))
            }
            ChargedState::Running => self.running(demand),
        }
    }

    /// The charge of a running sandbox: one slot, its vCPUs and the CPU overhead times the CPU
    /// factor, its memory and the memory overhead times the memory factor, its root and scratch
    /// disks, and a network slot where it holds one.
    pub fn running(&self, demand: &SandboxDemand) -> Result<Charge> {
        let vcpu = u64::from(demand.vcpus)
            .checked_mul(MILLICORES_PER_VCPU)
            .and_then(|guest| {
                self.cpu_overcommit
                    .charge(self.overhead.cpu_millicores)
                    .ok()
                    .and_then(|overhead| guest.checked_add(overhead))
            })
            .context(OverflowSnafu {
                what: "vCPU charge",
            })?;
        let overhead = self.overhead.memory_mib(demand.vcpus, demand.memory_mib)?;
        let memory = demand
            .memory_mib
            .checked_add(self.memory_overcommit.charge(overhead)?)
            .context(OverflowSnafu {
                what: "memory charge",
            })?;
        let disk = demand
            .disk_mib
            .checked_add(demand.scratch_mib)
            .context(OverflowSnafu {
                what: "disk charge",
            })?;
        Ok(Charge::new(
            1,
            vcpu,
            memory,
            disk,
            u64::from(demand.native_network),
        ))
    }

    /// The memory limit the kernel holds a VMM to, in MiB: the guest's memory, the VMM's
    /// resident overhead and the page cache allowance, which the ledger does not charge.
    pub fn vmm_memory_max_mib(
        &self,
        vcpus: u32,
        guest_mib: u64,
        page_cache_mib: u64,
    ) -> Result<u64> {
        guest_mib
            .checked_add(self.overhead.vmm_resident_mib(vcpus, guest_mib)?)
            .and_then(|sum| sum.checked_add(page_cache_mib))
            .context(OverflowSnafu {
                what: "VMM memory limit",
            })
    }
}

#[cfg(test)]
#[path = "charge.test.rs"]
mod tests;
