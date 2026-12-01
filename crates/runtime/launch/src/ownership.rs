//! Resource ownership: the host objects one start consumes, and the launch ledger that admits a
//! plan's candidate against the node's limits of each.
//!
//! The launch ledger sits beside the capacity ledger, which sells the five resources a tenant
//! buys. It is in memory only, owned by one task, and holds the node's facts for this
//! incarnation with no setter, so a plan admitted under them cannot drift. An admission computes
//! its whole result before it writes anything: a refused admission leaves the ledger unchanged.
//! After a restart it starts empty, and inventory admits every surviving row's re-planned
//! candidate before any route but health is served.

use std::collections::BTreeMap;
use std::fmt;

use crate::plan::{Candidate, MemoryBacking, NodeFacts, RootMode};
use crate::refusal::{Refusal, RefusalCode};

/// The detail prefix of a launch ledger refusal for want of a host object.
pub const LEDGER_EXHAUSTED: &str = "LEDGER_EXHAUSTED";

/// The detail prefix of a launch ledger refusal of a candidate planned under other facts.
pub const BINDINGS_MISMATCH: &str = "BINDINGS_MISMATCH";

/// A host object a start consumes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HostObject {
    /// VMM processes: 1 a sandbox.
    VmmProcesses,
    /// Native network slots: 1 a sandbox that holds one.
    NetworkSlots,
    /// Mount sessions: the mounts a sandbox holds.
    MountSessions,
    /// Realization pins (flat images pinned against eviction): one for a local root, one for a
    /// mapped memory image.
    RealizationPins,
    /// Control sockets (VMM API and guest control): the profile's per VM.
    ControlSockets,
    /// File descriptors held for the execution's life: the profile's per VM.
    HeldDescriptors,
    /// ublk devices: 1 for a served disk, 1 for a memory device.
    UblkDevices,
    /// ublk queues: the disk device's and the memory device's queues.
    UblkQueues,
    /// ublk outstanding I/O: queues times the profile's queue depth.
    UblkOutstandingIo,
    /// Block worker shards: 1 a served disk.
    BlockWorkerShards,
    /// Merged index bytes: the profile's largest merged index, a served disk.
    MergedIndexBytes,
    /// Memory backings: 1 where memory is paged.
    MemoryBackings,
    /// `userfaultfd` registrations: 1 where memory is paged.
    UffdRegistrations,
    /// Page-fault permits: the profile's where memory is paged.
    FaultPermits,
    /// Complete object pins: 1 where disks are served or memory is paged.
    ObjectPins,
    /// Peer session permits: the profile's, where the peer transport is on and the start reads
    /// remotely.
    PeerPermits,
}

impl HostObject {
    /// Every host object, in the order of the vector.
    pub const ALL: [HostObject; 16] = [
        HostObject::VmmProcesses,
        HostObject::NetworkSlots,
        HostObject::MountSessions,
        HostObject::RealizationPins,
        HostObject::ControlSockets,
        HostObject::HeldDescriptors,
        HostObject::UblkDevices,
        HostObject::UblkQueues,
        HostObject::UblkOutstandingIo,
        HostObject::BlockWorkerShards,
        HostObject::MergedIndexBytes,
        HostObject::MemoryBackings,
        HostObject::UffdRegistrations,
        HostObject::FaultPermits,
        HostObject::ObjectPins,
        HostObject::PeerPermits,
    ];

    /// The object's name.
    pub const fn as_str(self) -> &'static str {
        match self {
            HostObject::VmmProcesses => "vmm_processes",
            HostObject::NetworkSlots => "network_slots",
            HostObject::MountSessions => "mount_sessions",
            HostObject::RealizationPins => "realization_pins",
            HostObject::ControlSockets => "control_sockets",
            HostObject::HeldDescriptors => "held_descriptors",
            HostObject::UblkDevices => "ublk_devices",
            HostObject::UblkQueues => "ublk_queues",
            HostObject::UblkOutstandingIo => "ublk_outstanding_io",
            HostObject::BlockWorkerShards => "block_worker_shards",
            HostObject::MergedIndexBytes => "merged_index_bytes",
            HostObject::MemoryBackings => "memory_backings",
            HostObject::UffdRegistrations => "uffd_registrations",
            HostObject::FaultPermits => "fault_permits",
            HostObject::ObjectPins => "object_pins",
            HostObject::PeerPermits => "peer_permits",
        }
    }

    const fn index(self) -> usize {
        self as usize
    }
}

impl fmt::Display for HostObject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A quantity of each host object.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct HostObjects {
    quantities: [u64; 16],
}

impl HostObjects {
    /// None of any object.
    pub const ZERO: HostObjects = HostObjects {
        quantities: [0; 16],
    };

    /// The quantity of `object`.
    pub const fn get(&self, object: HostObject) -> u64 {
        self.quantities[object.index()]
    }

    /// The vector with `object` set to `quantity`.
    pub const fn with(mut self, object: HostObject, quantity: u64) -> Self {
        self.quantities[object.index()] = quantity;
        self
    }

    /// Whether every quantity is 0.
    pub fn is_zero(&self) -> bool {
        self.quantities.iter().all(|quantity| *quantity == 0)
    }

    /// The sum, or `None` when a quantity overflows.
    pub fn checked_add(&self, other: &HostObjects) -> Option<HostObjects> {
        let mut out = *self;
        for (sum, add) in out.quantities.iter_mut().zip(other.quantities) {
            *sum = sum.checked_add(add)?;
        }
        Some(out)
    }

    /// The difference, each quantity at least 0.
    pub fn saturating_sub(&self, other: &HostObjects) -> HostObjects {
        let mut out = *self;
        for (left, sub) in out.quantities.iter_mut().zip(other.quantities) {
            *left = left.saturating_sub(sub);
        }
        out
    }

    /// Whether each quantity is at most `limit`'s.
    pub fn fits_within(&self, limit: &HostObjects) -> bool {
        self.quantities
            .iter()
            .zip(limit.quantities)
            .all(|(quantity, limit)| *quantity <= limit)
    }

    /// The first object, in vector order, of which `self` asks more than `room` holds.
    pub fn shortfall(&self, room: &HostObjects) -> Option<ObjectShortfall> {
        HostObject::ALL.into_iter().find_map(|object| {
            let asked = self.get(object);
            let left = room.get(object);
            (asked > left).then_some(ObjectShortfall {
                object,
                asked,
                left,
            })
        })
    }

    /// The node's limit of each object: one sandbox's share times `max_sandboxes`. A plane
    /// that is off has limit 0, so a plan that needs it is refused.
    pub fn limits(facts: &NodeFacts) -> HostObjects {
        let max = facts.max_sandboxes;
        let planes = facts.planes;
        let profile = facts.profile;
        let times = |share: u64| share.saturating_mul(max);
        let disk_queues = if planes.disks_served {
            profile.disk_device_queues
        } else {
            0
        };
        let memory_queues = if planes.memory_device {
            profile.memory_device_queues
        } else {
            0
        };
        let queues = disk_queues.saturating_add(memory_queues);
        let devices = u64::from(planes.disks_served) + u64::from(planes.memory_device);
        HostObjects::ZERO
            .with(HostObject::VmmProcesses, max)
            .with(HostObject::NetworkSlots, facts.max_network_slots)
            .with(HostObject::MountSessions, times(facts.mounts_per_sandbox))
            .with(HostObject::RealizationPins, times(2))
            .with(HostObject::ControlSockets, times(profile.sockets_per_vm))
            .with(
                HostObject::HeldDescriptors,
                times(profile.descriptors_per_vm),
            )
            .with(HostObject::UblkDevices, times(devices))
            .with(HostObject::UblkQueues, times(queues))
            .with(
                HostObject::UblkOutstandingIo,
                times(queues.saturating_mul(profile.queue_depth)),
            )
            .with(
                HostObject::BlockWorkerShards,
                times(u64::from(planes.disks_served)),
            )
            .with(
                HostObject::MergedIndexBytes,
                if planes.disks_served {
                    times(profile.largest_merged_index_bytes)
                } else {
                    0
                },
            )
            .with(HostObject::MemoryBackings, times(u64::from(planes.pager)))
            .with(
                HostObject::UffdRegistrations,
                times(u64::from(planes.pager)),
            )
            .with(
                HostObject::FaultPermits,
                if planes.pager {
                    times(profile.fault_permits)
                } else {
                    0
                },
            )
            .with(
                HostObject::ObjectPins,
                times(u64::from(planes.disks_served || planes.pager)),
            )
            .with(
                HostObject::PeerPermits,
                if planes.peer_transport {
                    times(profile.peer_permits)
                } else {
                    0
                },
            )
    }

    /// The objects one start of this shape consumes.
    pub fn demand(
        facts: &NodeFacts,
        root: RootMode,
        memory: MemoryBacking,
        native_network: bool,
        mounts: u64,
    ) -> HostObjects {
        let profile = facts.profile;
        let served = root == RootMode::Served;
        let device = memory == MemoryBacking::Device;
        let paged = memory == MemoryBacking::Pager;
        let pins =
            u64::from(root == RootMode::LocalDelta) + u64::from(memory == MemoryBacking::Mapped);
        let queues = if served {
            profile.disk_device_queues
        } else {
            0
        }
        .saturating_add(if device {
            profile.memory_device_queues
        } else {
            0
        });
        let remote = served || device || paged;
        HostObjects::ZERO
            .with(HostObject::VmmProcesses, 1)
            .with(HostObject::NetworkSlots, u64::from(native_network))
            .with(HostObject::MountSessions, mounts)
            .with(HostObject::RealizationPins, pins)
            .with(HostObject::ControlSockets, profile.sockets_per_vm)
            .with(HostObject::HeldDescriptors, profile.descriptors_per_vm)
            .with(
                HostObject::UblkDevices,
                u64::from(served) + u64::from(device),
            )
            .with(HostObject::UblkQueues, queues)
            .with(
                HostObject::UblkOutstandingIo,
                queues.saturating_mul(profile.queue_depth),
            )
            .with(HostObject::BlockWorkerShards, u64::from(served))
            .with(
                HostObject::MergedIndexBytes,
                if served {
                    profile.largest_merged_index_bytes
                } else {
                    0
                },
            )
            .with(HostObject::MemoryBackings, u64::from(paged))
            .with(HostObject::UffdRegistrations, u64::from(paged))
            .with(
                HostObject::FaultPermits,
                if paged { profile.fault_permits } else { 0 },
            )
            .with(HostObject::ObjectPins, u64::from(served || paged))
            .with(
                HostObject::PeerPermits,
                if facts.planes.peer_transport && remote {
                    profile.peer_permits
                } else {
                    0
                },
            )
    }
}

impl fmt::Debug for HostObjects {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut map = f.debug_map();
        for object in HostObject::ALL {
            let quantity = self.get(object);
            if quantity != 0 {
                map.entry(&object.as_str(), &quantity);
            }
        }
        map.finish()
    }
}

/// The host object a candidate does not fit: what was asked and what is left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ObjectShortfall {
    /// The object that is short.
    pub object: HostObject,
    /// What the candidate asked.
    pub asked: u64,
    /// What the limit has left.
    pub left: u64,
}

impl fmt::Display for ObjectShortfall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{} asked {}, left {}",
            self.object, self.asked, self.left
        )
    }
}

/// A launch admitted on the launch ledger. It is plain data, kept with the start, and its
/// release is idempotent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LaunchLease(u64);

impl LaunchLease {
    /// The lease's number, unique within one ledger.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// The launch ledger.
#[derive(Clone, Debug)]
pub struct LaunchLedger {
    facts: NodeFacts,
    limits: HostObjects,
    committed: HostObjects,
    leases: BTreeMap<LaunchLease, HostObjects>,
    next: u64,
}

impl LaunchLedger {
    /// An empty ledger over this incarnation's facts.
    pub fn new(facts: NodeFacts) -> Self {
        LaunchLedger {
            limits: HostObjects::limits(&facts),
            facts,
            committed: HostObjects::ZERO,
            leases: BTreeMap::new(),
            next: 1,
        }
    }

    /// The facts the ledger holds.
    pub const fn facts(&self) -> &NodeFacts {
        &self.facts
    }

    /// The limit of each object.
    pub const fn limits(&self) -> HostObjects {
        self.limits
    }

    /// The sum of every admitted launch.
    pub const fn committed(&self) -> HostObjects {
        self.committed
    }

    /// The number of launches admitted.
    pub fn len(&self) -> usize {
        self.leases.len()
    }

    /// Whether no launch is admitted.
    pub fn is_empty(&self) -> bool {
        self.leases.is_empty()
    }

    /// What a lease holds, if it is admitted.
    pub fn lease(&self, lease: LaunchLease) -> Option<HostObjects> {
        self.leases.get(&lease).copied()
    }

    /// Admits the one candidate it is given: one whose bindings are not this ledger's facts is
    /// refused; one whose vector fits the limits less what is committed is recorded; otherwise
    /// it refuses `capacity_unavailable` with `LEDGER_EXHAUSTED: <shortfall>`.
    pub fn admit(&mut self, candidate: &Candidate) -> Result<LaunchLease, Refusal> {
        if candidate.bindings() != self.facts.epoch {
            return Err(Refusal::new(
                RefusalCode::NodeFault,
                format!("{BINDINGS_MISMATCH}: the candidate was planned under other node facts"),
            ));
        }
        let demand = candidate.demand();
        let room = self.limits.saturating_sub(&self.committed);
        if let Some(shortfall) = demand.shortfall(&room) {
            return Err(Refusal::capacity(format!(
                "{LEDGER_EXHAUSTED}: {shortfall}"
            )));
        }
        let Some(committed) = self.committed.checked_add(demand) else {
            return Err(Refusal::capacity(format!(
                "{LEDGER_EXHAUSTED}: the committed objects overflow"
            )));
        };
        self.committed = committed;
        let lease = LaunchLease(self.next);
        self.next += 1;
        self.leases.insert(lease, *demand);
        Ok(lease)
    }

    /// Releases a launch: subtracts its vector. Answers what it held, or `None` when it was
    /// already released. Idempotent.
    pub fn release(&mut self, lease: LaunchLease) -> Option<HostObjects> {
        let held = self.leases.remove(&lease)?;
        self.committed = self.committed.saturating_sub(&held);
        Some(held)
    }
}

#[cfg(test)]
#[path = "ownership.test.rs"]
mod tests;
