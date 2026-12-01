//! Planning a start: a pure function of the resolution (what the node holds for this start,
//! pinned to immutable content) and the node's facts, returning ranked candidates and named
//! rejections over the root mode, the memory backing, the backend and the network.
//!
//! A local root ranks before a served one, and memory mapped with no device before memory over
//! a device. Admission offers the launch ledger the top-ranked candidate only: it never falls
//! through to a second one.

use std::fmt;

use agentrun_identity::ProcessEpoch;
use agentrun_vmm_ir::{CapabilityMatrix, HostProofs};

use crate::ownership::HostObjects;
use crate::refusal::{Refusal, RefusalCode, RefusalSubject};

/// The detail of a start with no plan.
pub const NO_LAUNCH_PLAN: &str = "no launch plan for this request";

/// How a start's root disk is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RootMode {
    /// A delta of the guest's own over a flat file the node holds: no range request on any read.
    LocalDelta,
    /// A delta over the shared read-only device of the chain, through ublk.
    Served,
}

impl RootMode {
    /// Every mode, best first.
    pub const RANKED: [RootMode; 2] = [RootMode::LocalDelta, RootMode::Served];

    /// The mode's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            RootMode::LocalDelta => "local_delta",
            RootMode::Served => "served",
        }
    }

    /// The root realization a request names to accept this mode.
    pub const fn realization(self) -> RootRealization {
        match self {
            RootMode::LocalDelta => RootRealization::Assembled,
            RootMode::Served => RootRealization::Served,
        }
    }
}

/// A root realization a start accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RootRealization {
    /// A ublk device.
    Served,
    /// A local flat image.
    Assembled,
}

impl RootRealization {
    /// The realization's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            RootRealization::Served => "served",
            RootRealization::Assembled => "assembled",
        }
    }
}

/// A remote memory backend a start accepts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MemoryBackend {
    /// Remote memory through a ublk device.
    Device,
    /// A `userfaultfd` pager.
    Pager,
}

impl MemoryBackend {
    /// The backend's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            MemoryBackend::Device => "device",
            MemoryBackend::Pager => "pager",
        }
    }
}

/// How a start's memory is backed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MemoryBacking {
    /// A boot: the empty base of its size.
    Fresh,
    /// A restore mapped with no device: images and layers the node holds.
    Mapped,
    /// A restore over the memory device.
    Device,
    /// A restore served by the pager.
    Pager,
}

impl MemoryBacking {
    /// The backing's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            MemoryBacking::Fresh => "fresh",
            MemoryBacking::Mapped => "mapped",
            MemoryBacking::Device => "device",
            MemoryBacking::Pager => "pager",
        }
    }

    /// The remote backend this backing is, if it is one.
    pub const fn backend(self) -> Option<MemoryBackend> {
        match self {
            MemoryBacking::Device => Some(MemoryBackend::Device),
            MemoryBacking::Pager => Some(MemoryBackend::Pager),
            MemoryBacking::Fresh | MemoryBacking::Mapped => None,
        }
    }
}

/// What kind of start is planned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StartKind {
    /// A boot of a template.
    Boot,
    /// A restore of a checkpoint.
    Restore,
}

/// What the node holds for the start's root.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RootSources {
    /// A local root can be built: a current realization with every lower realized, or a chain
    /// laid out here.
    pub local: bool,
    /// A served root can be built: the chain's manifest is held.
    pub served: bool,
    /// The restore's disk has a sealed chain: without one a served root lacks every write of the
    /// guest.
    pub sealed_chain: bool,
}

/// What the node can map of a restore's memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct MemorySources {
    /// Mapped with no device.
    pub mapped: bool,
    /// Over the memory device.
    pub device: bool,
    /// Served by the pager.
    pub pager: bool,
}

/// Whether the node's backend can run the start, as the resolve stage found.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum BackendFit {
    /// It can.
    Qualified,
    /// It cannot, for this reason.
    NotQualified(String),
}

/// The resolution: the start pinned to what the node holds.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Resolution {
    /// The kind of start.
    pub start: StartKind,
    /// What the node holds for the root.
    pub root: RootSources,
    /// What the node can map of a restore's memory; a boot's is fresh.
    pub memory: MemorySources,
    /// The root realizations the start accepts.
    pub accepted_roots: Vec<RootRealization>,
    /// The remote memory backends the start accepts.
    pub accepted_memory: Vec<MemoryBackend>,
    /// Whether the node's backend can run it.
    pub backend: BackendFit,
    /// Whether the start holds a native network slot.
    pub native_network: bool,
    /// The mounts the sandbox holds.
    pub mounts: u64,
    /// The guest's memory in MiB.
    pub guest_memory_mib: u64,
}

/// The planes a node runs, fixed for its incarnation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Planes {
    /// A qualified block reader and ublk front end serve disks.
    pub disks_served: bool,
    /// The memory device is qualified.
    pub memory_device: bool,
    /// The pager is on.
    pub pager: bool,
    /// The peer transport is on.
    pub peer_transport: bool,
}

/// What the host and the remote process serve, before the backend is asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct RemotePlanes {
    /// The remote process runs, and the host qualified its block reader and ublk front end.
    pub block_devices: bool,
    /// The remote process serves memory devices on qualified ublk.
    pub memory_devices: bool,
    /// The pager is on (`userfaultfd`).
    pub pager: bool,
    /// The peer transport is on.
    pub peer_transport: bool,
}

impl Planes {
    /// The planes of a node whose backend offers `capabilities`, on a host that proved
    /// `proofs`: disks are served where the backend runs a local writer over a read-only
    /// device base, and the memory device where the backend restores from one.
    pub fn of(capabilities: &CapabilityMatrix, proofs: &HostProofs, remote: RemotePlanes) -> Self {
        Planes {
            disks_served: remote.block_devices && capabilities.local_writer_over_device_base,
            memory_device: remote.memory_devices
                && capabilities
                    .restore_memory_device
                    .available(proofs.memory_device),
            pager: remote.pager,
            peer_transport: remote.peer_transport,
        }
    }
}

/// The backend profile's per-VM quantities of host objects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct BackendProfile {
    /// Control sockets per VM.
    pub sockets_per_vm: u64,
    /// Descriptors held per VM for its life.
    pub descriptors_per_vm: u64,
    /// The disk device's queues.
    pub disk_device_queues: u64,
    /// The memory device's queues.
    pub memory_device_queues: u64,
    /// Tags of each ublk queue.
    pub queue_depth: u64,
    /// The largest merged index of a served disk, in bytes.
    pub largest_merged_index_bytes: u64,
    /// Page-fault permits of a paged guest.
    pub fault_permits: u64,
    /// Peer session permits of a start that reads remotely.
    pub peer_permits: u64,
}

/// The node's facts for this incarnation: what a plan is made and admitted under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeFacts {
    /// The control process start these facts belong to; a candidate carries it as its bindings.
    pub epoch: ProcessEpoch,
    /// `node.max_sandboxes`.
    pub max_sandboxes: u64,
    /// Native network slots; 0 without native networking.
    pub max_network_slots: u64,
    /// The mounts one sandbox may hold.
    pub mounts_per_sandbox: u64,
    /// The planes the node runs.
    pub planes: Planes,
    /// The backend profile.
    pub profile: BackendProfile,
    /// The largest guest whose mappings fit the host's map count, in MiB.
    pub mapping_bound_mib: u64,
}

/// What may change between plans: inputs the resolve stage reads afresh.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PlanConditions {
    /// The remote process is serving: while it is not, its devices are withdrawn.
    pub remote_serving: bool,
    /// The host's ublk devices are nearly all taken.
    pub device_room_low: bool,
}

impl Default for PlanConditions {
    fn default() -> Self {
        PlanConditions {
            remote_serving: true,
            device_room_low: false,
        }
    }
}

/// What a rejection is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Dimension {
    /// The node's backend.
    Backend,
    /// The network.
    Network,
    /// The mounts.
    Mounts,
    /// A root mode.
    Root(RootMode),
    /// A memory backing.
    Memory(MemoryBacking),
}

impl fmt::Display for Dimension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Dimension::Backend => f.write_str("backend"),
            Dimension::Network => f.write_str("network"),
            Dimension::Mounts => f.write_str("mounts"),
            Dimension::Root(mode) => write!(f, "{} root", mode.as_str()),
            Dimension::Memory(backing) => write!(f, "{} memory", backing.as_str()),
        }
    }
}

/// Why a plan rejects a dimension.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RejectionReason {
    /// The request does not accept this root realization.
    RootNotAccepted,
    /// The node holds nothing to build this root from.
    RootAbsent,
    /// A served root is not qualified for a restore without a sealed chain.
    ServedRootWithoutSealedChain,
    /// The node serves no disks: no qualified block reader and ublk front end.
    DisksNotServed,
    /// The remote process is not serving, so its devices are withdrawn.
    RemoteWithdrawn,
    /// The host's ublk devices are nearly all taken.
    NoDeviceRoom,
    /// The request does not allow this memory backend.
    MemoryBackendNotAllowed,
    /// The memory device is not qualified on this node.
    MemoryDeviceNotQualified,
    /// Remote memory is not qualified now: the remote process is not serving.
    RemoteMemoryNotQualified,
    /// The pager is off: no plan takes it.
    PagerOff,
    /// The checkpoint cannot be mapped with no device here.
    NoLocalMemory,
    /// The checkpoint is not offered over this backing.
    NotOffered,
    /// The guest is past the mapping bound.
    PastMappingBound,
    /// The node's backend cannot run the start.
    BackendNotQualified(String),
    /// The start needs native networking and the node runs none.
    NativeNetworkOff,
    /// The sandbox holds more mounts than one sandbox may.
    TooManyMounts,
}

impl RejectionReason {
    /// Whether this reason, on a device or paged memory rejection, lets the plan's refusal name
    /// the memory backend as its subject: a backend not allowed, or a memory device or remote
    /// memory not qualified.
    const fn names_memory_backend(&self) -> bool {
        matches!(
            self,
            RejectionReason::MemoryBackendNotAllowed
                | RejectionReason::MemoryDeviceNotQualified
                | RejectionReason::RemoteMemoryNotQualified
                | RejectionReason::PagerOff
        )
    }
}

impl fmt::Display for RejectionReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RejectionReason::RootNotAccepted => f.write_str("not accepted by the request"),
            RejectionReason::RootAbsent => f.write_str("nothing to build it from"),
            RejectionReason::ServedRootWithoutSealedChain => {
                f.write_str("not qualified for a restore without a sealed chain")
            }
            RejectionReason::DisksNotServed => f.write_str("the node serves no disks"),
            RejectionReason::RemoteWithdrawn => f.write_str("the remote process is not serving"),
            RejectionReason::NoDeviceRoom => f.write_str("no device room"),
            RejectionReason::MemoryBackendNotAllowed => f.write_str("backend not allowed"),
            RejectionReason::MemoryDeviceNotQualified => f.write_str("memory device not qualified"),
            RejectionReason::RemoteMemoryNotQualified => f.write_str("remote memory not qualified"),
            RejectionReason::PagerOff => f.write_str("the pager is off"),
            RejectionReason::NoLocalMemory => f.write_str("no local memory source"),
            RejectionReason::NotOffered => f.write_str("not offered for this checkpoint"),
            RejectionReason::PastMappingBound => f.write_str("the guest is past the mapping bound"),
            RejectionReason::BackendNotQualified(reason) => {
                write!(f, "backend not qualified: {reason}")
            }
            RejectionReason::NativeNetworkOff => f.write_str("native networking is off"),
            RejectionReason::TooManyMounts => f.write_str("more mounts than a sandbox may hold"),
        }
    }
}

/// A named rejection.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Rejection {
    /// What it rejects.
    pub dimension: Dimension,
    /// Why.
    pub reason: RejectionReason,
}

impl fmt::Display for Rejection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.dimension, self.reason)
    }
}

/// A feasible way to launch the start, with the host objects it consumes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Candidate {
    root: RootMode,
    memory: MemoryBacking,
    native_network: bool,
    mounts: u64,
    bindings: ProcessEpoch,
    demand: HostObjects,
}

impl Candidate {
    /// The root mode.
    pub const fn root(&self) -> RootMode {
        self.root
    }

    /// The memory backing.
    pub const fn memory(&self) -> MemoryBacking {
        self.memory
    }

    /// Whether it holds a native network slot.
    pub const fn native_network(&self) -> bool {
        self.native_network
    }

    /// The mounts it holds.
    pub const fn mounts(&self) -> u64 {
        self.mounts
    }

    /// The facts it was planned under.
    pub const fn bindings(&self) -> ProcessEpoch {
        self.bindings
    }

    /// The host objects it consumes.
    pub const fn demand(&self) -> &HostObjects {
        &self.demand
    }
}

/// A plan: ranked candidates and named rejections.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct LaunchPlan {
    candidates: Vec<Candidate>,
    rejections: Vec<Rejection>,
    memory_backends: Vec<MemoryBackend>,
}

impl LaunchPlan {
    /// The candidates, best first.
    pub fn candidates(&self) -> &[Candidate] {
        &self.candidates
    }

    /// The rejections, in the order the plan named them.
    pub fn rejections(&self) -> &[Rejection] {
        &self.rejections
    }

    /// The top-ranked candidate, the only one admission is offered, or the `node_infeasible`
    /// refusal of a start with no plan.
    pub fn top(&self) -> Result<&Candidate, Refusal> {
        self.candidates.first().ok_or_else(|| self.refusal())
    }

    /// The refusal of a start with no plan: `node_infeasible`, "no launch plan for this
    /// request" with every rejection summarized. It names the subject `memory_backend` in one
    /// case only: every device and paged memory rejection names a backend not allowed or a memory
    /// device or remote memory not qualified, and a local memory rejection exists. The subject is
    /// then the request's backends without `pager`, sorted and joined by `,`.
    pub fn refusal(&self) -> Refusal {
        let summary = self
            .rejections
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ");
        let refusal = if summary.is_empty() {
            Refusal::new(RefusalCode::NodeInfeasible, NO_LAUNCH_PLAN)
        } else {
            Refusal::new(
                RefusalCode::NodeInfeasible,
                format!("{NO_LAUNCH_PLAN}: {summary}"),
            )
        };
        match self.memory_backend_subject() {
            Some(subject) => refusal.with_subject(RefusalSubject::MemoryBackend(subject)),
            None => refusal,
        }
    }

    fn memory_backend_subject(&self) -> Option<String> {
        let remote: Vec<&Rejection> = self
            .rejections
            .iter()
            .filter(|rejection| {
                matches!(
                    rejection.dimension,
                    Dimension::Memory(MemoryBacking::Device | MemoryBacking::Pager)
                )
            })
            .collect();
        let local_rejected = self
            .rejections
            .iter()
            .any(|rejection| rejection.dimension == Dimension::Memory(MemoryBacking::Mapped));
        let every_remote_names_backend = !remote.is_empty()
            && remote
                .iter()
                .all(|rejection| rejection.reason.names_memory_backend());
        if !(every_remote_names_backend && local_rejected) {
            return None;
        }
        let mut names: Vec<&str> = self
            .memory_backends
            .iter()
            .filter(|backend| **backend != MemoryBackend::Pager)
            .map(|backend| backend.as_str())
            .collect();
        names.sort_unstable();
        names.dedup();
        (!names.is_empty()).then(|| names.join(","))
    }
}

/// The refusal of a start whose plan input has gone since planning (a decoded image, the
/// remote disk plane): a retryable node fault, never a fall-through to another candidate.
pub fn plan_input_gone(what: &str) -> Refusal {
    Refusal::new(
        RefusalCode::NodeFault,
        format!("a plan input has gone since planning: {what}"),
    )
}

/// Plans a start: a pure function of the resolution, the node's facts and the conditions read
/// with the resolution.
pub fn plan(resolution: &Resolution, facts: &NodeFacts, conditions: PlanConditions) -> LaunchPlan {
    let mut rejections = Vec::new();

    if let BackendFit::NotQualified(reason) = &resolution.backend {
        rejections.push(Rejection {
            dimension: Dimension::Backend,
            reason: RejectionReason::BackendNotQualified(reason.clone()),
        });
    }
    if resolution.native_network && facts.max_network_slots == 0 {
        rejections.push(Rejection {
            dimension: Dimension::Network,
            reason: RejectionReason::NativeNetworkOff,
        });
    }
    if resolution.mounts > facts.mounts_per_sandbox {
        rejections.push(Rejection {
            dimension: Dimension::Mounts,
            reason: RejectionReason::TooManyMounts,
        });
    }
    let whole_start_rejected = !rejections.is_empty();

    let mut roots = Vec::new();
    for mode in RootMode::RANKED {
        match root_rejection(resolution, facts, conditions, mode) {
            Some(reason) => rejections.push(Rejection {
                dimension: Dimension::Root(mode),
                reason,
            }),
            None => roots.push(mode),
        }
    }

    let backings: &[MemoryBacking] = match resolution.start {
        StartKind::Boot => &[MemoryBacking::Fresh],
        StartKind::Restore => &[
            MemoryBacking::Mapped,
            MemoryBacking::Device,
            MemoryBacking::Pager,
        ],
    };
    let mut memories = Vec::new();
    for backing in backings {
        // The pager is weighed only for a start that accepts it: no plan takes it otherwise,
        // and naming it in every refusal would say nothing.
        if *backing == MemoryBacking::Pager
            && !resolution.accepted_memory.contains(&MemoryBackend::Pager)
        {
            continue;
        }
        match memory_rejection(resolution, facts, conditions, *backing) {
            Some(reason) => rejections.push(Rejection {
                dimension: Dimension::Memory(*backing),
                reason,
            }),
            None => memories.push(*backing),
        }
    }

    let mut candidates = Vec::new();
    if !whole_start_rejected {
        for root in &roots {
            for memory in &memories {
                candidates.push(Candidate {
                    root: *root,
                    memory: *memory,
                    native_network: resolution.native_network,
                    mounts: resolution.mounts,
                    bindings: facts.epoch,
                    demand: HostObjects::demand(
                        facts,
                        *root,
                        *memory,
                        resolution.native_network,
                        resolution.mounts,
                    ),
                });
            }
        }
    }

    LaunchPlan {
        candidates,
        rejections,
        memory_backends: resolution.accepted_memory.clone(),
    }
}

fn root_rejection(
    resolution: &Resolution,
    facts: &NodeFacts,
    conditions: PlanConditions,
    mode: RootMode,
) -> Option<RejectionReason> {
    if !resolution.accepted_roots.contains(&mode.realization()) {
        return Some(RejectionReason::RootNotAccepted);
    }
    match mode {
        RootMode::LocalDelta => (!resolution.root.local).then_some(RejectionReason::RootAbsent),
        RootMode::Served => {
            if resolution.start == StartKind::Restore && !resolution.root.sealed_chain {
                Some(RejectionReason::ServedRootWithoutSealedChain)
            } else if !facts.planes.disks_served {
                Some(RejectionReason::DisksNotServed)
            } else if !conditions.remote_serving {
                Some(RejectionReason::RemoteWithdrawn)
            } else if conditions.device_room_low {
                Some(RejectionReason::NoDeviceRoom)
            } else if !resolution.root.served {
                Some(RejectionReason::RootAbsent)
            } else {
                None
            }
        }
    }
}

fn memory_rejection(
    resolution: &Resolution,
    facts: &NodeFacts,
    conditions: PlanConditions,
    backing: MemoryBacking,
) -> Option<RejectionReason> {
    let reason = match backing {
        MemoryBacking::Fresh => None,
        MemoryBacking::Mapped => {
            (!resolution.memory.mapped).then_some(RejectionReason::NoLocalMemory)
        }
        MemoryBacking::Device => {
            if !resolution.accepted_memory.contains(&MemoryBackend::Device) {
                Some(RejectionReason::MemoryBackendNotAllowed)
            } else if !facts.planes.memory_device {
                Some(RejectionReason::MemoryDeviceNotQualified)
            } else if !conditions.remote_serving {
                Some(RejectionReason::RemoteMemoryNotQualified)
            } else if conditions.device_room_low {
                Some(RejectionReason::NoDeviceRoom)
            } else if !resolution.memory.device {
                Some(RejectionReason::NotOffered)
            } else {
                None
            }
        }
        MemoryBacking::Pager => {
            if !resolution.accepted_memory.contains(&MemoryBackend::Pager) {
                Some(RejectionReason::MemoryBackendNotAllowed)
            } else if !facts.planes.pager {
                Some(RejectionReason::PagerOff)
            } else if !conditions.remote_serving {
                Some(RejectionReason::RemoteMemoryNotQualified)
            } else if !resolution.memory.pager {
                Some(RejectionReason::NotOffered)
            } else {
                None
            }
        }
    };
    reason.or_else(|| {
        (resolution.guest_memory_mib > facts.mapping_bound_mib)
            .then_some(RejectionReason::PastMappingBound)
    })
}

#[cfg(test)]
#[path = "plan.test.rs"]
mod tests;
