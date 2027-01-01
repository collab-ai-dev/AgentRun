//! What a start asks of its node: a create, and a start that reads a sandbox's checkpoint (an
//! archived resume, a migration's target, a handoff's next candidate, the restore of a replica
//! and the children of a fork).
//!
//! The placement step's planner chooses: every filter and every rank is its own. Here the
//! checkpoint, the sandbox's plan and the tenant's policy become what it filters by.

use std::collections::BTreeMap;
use std::sync::Arc;

use agentrun_cp_placement::nodes::NodeList;
use agentrun_cp_placement::planner::{Start, StartAnswer};
use agentrun_domain::NodeCapability;
use agentrun_error::PublicCode;
use agentrun_identity::{ArtifactId, InstanceId, NodeId, OperationId};
use agentrun_internal_api::models as internal;
use agentrun_internal_api::models::template_platform;
use agentrun_scheduling::{
    DISK, MEMORY, MountDemand, NATIVE_NETWORK_SLOTS, NodeKey, NodeKind, NodeSnapshot,
    PlacementConstraints, ResourceVector, RestoreFormat, SANDBOX, Unmet, VCPU, VirtRequirement,
};

use crate::error::{ApiError, Result};
use crate::nodes::{NodeEntry, NodeView, kind_of};
use crate::placement::Placer;

const MIB: u64 = 1 << 20;

/// The room a start needs on its node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Room {
    /// Its vCPUs.
    pub vcpus: u32,
    /// Its memory, in MiB.
    pub mem_mib: u64,
    /// Its disk, in MiB.
    pub disk_mib: u64,
}

impl Room {
    /// The room of a sandbox of `resources`.
    pub fn of(resources: &internal::ResourceRequest) -> Self {
        Room {
            vcpus: resources.vcpus,
            mem_mib: resources.mem_mib,
            // What the sandbox takes of a node's disk: its root, and the scratch disks beside it.
            disk_mib: resources
                .disk_mib
                .saturating_add(resources.scratch_mib.unwrap_or(0)),
        }
    }

    /// What it takes of a node.
    pub fn request(self) -> agentrun_scheduling::Result<ResourceVector> {
        ResourceVector::of(&[
            (SANDBOX, 1),
            (NATIVE_NETWORK_SLOTS, 1),
            (VCPU, u64::from(self.vcpus).saturating_mul(1_000)),
            (MEMORY, self.mem_mib.saturating_mul(MIB)),
            (DISK, self.disk_mib.saturating_mul(MIB)),
        ])
    }
}

/// The memory of a checkpoint, and what a node needs to restore it.
#[derive(Clone, Debug, Default)]
pub struct Memory {
    /// The CPU template the guest saw; empty where it saw the host's own.
    pub cpu_template: String,
    /// The format it is saved in, where it is known.
    pub restore_format: Option<RestoreFormat>,
    /// The kind of node it was taken on, where it is known: only that kind reads it.
    pub kind: Option<NodeKind>,
    /// The major of the wire its agent speaks, where it is known.
    pub agent_wire_major: Option<u32>,
    /// The checkpoint, whose decoded memory a node may hold.
    pub image: Option<ArtifactId>,
    /// The checkpoint its memory is based on.
    pub base: Option<ArtifactId>,
    /// The name of the network link its guest holds, where it holds one.
    pub guest_link: Option<String>,
}

impl Memory {
    /// The memory of the sandbox `record`, which runs on `node`: a checkpoint of it is saved as
    /// that node saves. A node that holds the checkpoint it is based on reads only what differs.
    pub fn of_running(record: &internal::NodeSandboxRecord, node: &NodeEntry) -> Self {
        let format = node.restore_format.clone();
        let base = record.memory_base.as_deref();
        Memory {
            cpu_template: record.cpu_template.clone(),
            restore_format: format.map(|(family, revision)| RestoreFormat { family, revision }),
            kind: node.kind,
            base: base.and_then(|base| ArtifactId::parse(base).ok()),
            guest_link: node.guest_link.clone(),
            ..Memory::default()
        }
    }

    /// What a node of the kind `virt` asks for must present to restore it, whatever else the
    /// start needs.
    pub(crate) fn asks(self, virt: VirtRequirement) -> PlacementConstraints {
        PlacementConstraints {
            virt,
            required_capabilities: self.link_capability().into_iter().collect(),
            cpu_template: Some(self.cpu_template).filter(|template| !template.is_empty()),
            restore_format: self.restore_format,
            agent_wire_major: self.agent_wire_major,
            ..PlacementConstraints::default()
        }
    }

    /// The capability of the nodes that give the link its guest holds.
    fn link_capability(&self) -> Option<String> {
        let link = self.guest_link.as_deref()?;
        Some(NodeCapability::GuestLink(link).to_string())
    }

    /// The memory saved as `format`, of a guest under `cpu_template`.
    pub fn of_format(cpu_template: &str, format: &internal::RestoreFormat) -> Self {
        Memory {
            cpu_template: cpu_template.to_owned(),
            restore_format: Some(RestoreFormat {
                family: format.family.clone(),
                revision: format.revision,
            }),
            kind: kind_of(format.virt),
            guest_link: format.guest_link.clone(),
            ..Memory::default()
        }
    }

    /// The memory of the ready checkpoint `ready`.
    pub fn of_ready(ready: &internal::ReadyArtifactDescriptor) -> Self {
        Memory {
            agent_wire_major: wire_major(&ready.agent_wire),
            image: ArtifactId::parse(&ready.artifact_id).ok(),
            base: ready
                .memory_base
                .as_deref()
                .and_then(|base| ArtifactId::parse(base).ok()),
            ..Memory::of_format(&ready.cpu_template, &ready.restore_format)
        }
    }

    /// The memory of the checkpoint `record`, of a guest under `cpu_template`.
    pub fn of_checkpoint(cpu_template: &str, record: &internal::InternalArtifactRecord) -> Self {
        let format = record.restore_format.as_ref();
        Memory {
            cpu_template: cpu_template.to_owned(),
            restore_format: format.map(|format| RestoreFormat {
                family: format.family.clone(),
                revision: format.revision,
            }),
            kind: format.and_then(|format| kind_of(format.virt)),
            guest_link: format.and_then(|format| format.guest_link.clone()),
            agent_wire_major: record.agent_wire.as_deref().and_then(wire_major),
            image: ArtifactId::parse(&record.artifact_id).ok(),
            base: record
                .memory_base
                .as_deref()
                .and_then(|base| ArtifactId::parse(base).ok()),
        }
    }
}

/// The major of an agent wire's version, `major.minor`.
pub(crate) fn wire_major(text: &str) -> Option<u32> {
    text.split('.').next()?.parse().ok()
}

/// The origin a durable location, `origin://<origin>/<key>`, lies at.
fn origin_in(location: &str) -> Option<&str> {
    let (origin, key) = location.strip_prefix("origin://")?.split_once('/')?;
    (!origin.is_empty() && !key.is_empty()).then_some(origin)
}

/// The origin a start reads: where its checkpoint lies, or its template. A node reads one origin,
/// so a start whose checkpoint and template lie at two runs on none.
pub(crate) fn one_origin(
    checkpoint: Option<&internal::ReadyArtifactDescriptor>,
    template: Option<&internal::StoreTemplateRecord>,
) -> Result<Option<String>> {
    let checkpoint = checkpoint.and_then(|ready| origin_in(&ready.object_url));
    let template = template.map(|record| record.origin.as_str());
    match (checkpoint, template) {
        (Some(one), Some(other)) if one != other => Err(ApiError::refused(
            PublicCode::InvalidRequest,
            "the checkpoint and the template are kept at two origins, and a node reads one",
        )),
        (one, other) => Ok(one.or(other).map(str::to_owned)),
    }
}

/// What a start asks of its node beside room.
#[derive(Clone, Debug, Default)]
pub struct Needs {
    /// The registered template it starts from.
    pub template: Option<ArtifactId>,
    /// The origin it reads, where it is known.
    pub origin: Option<String>,
    /// The major of the wire that the agent it boots speaks, where it is known; a restored
    /// agent's is its memory's.
    pub agent_wire_major: Option<u32>,
    /// The VMM a boot's template was made for, whose kernel it carries; a restore's is its
    /// memory's.
    pub backend: Option<internal::NodeBackend>,
    /// The guest it boots, by the capability of a node that boots it; none for a restore, whose
    /// guest is its memory's.
    pub guest: Vec<String>,
    /// The kinds of node whose kernel the version it boots pins; any where it pins none. A
    /// restore boots no kernel.
    pub kernels: Option<Vec<NodeKind>>,
    /// What its mounts ask of each live-mount provider.
    pub mounts: Vec<MountDemand>,
    /// What its network needs of a node.
    pub network: Vec<String>,
    /// Whether a disk of it keeps versions: only a node whose backend cuts a running disk
    /// takes it.
    pub versions: bool,
    /// The one node that can take it: the node that holds the disk version a disk of it
    /// begins as.
    pub node: Option<NodeId>,
    /// The memory it restores; none for a start that reads none, and for one whose checkpoint
    /// its node resolves.
    pub memory: Option<Memory>,
}

/// What the tenant's policy lets a start use, as its request narrowed it.
#[derive(Clone, Copy, Debug)]
pub struct Allowed<'a> {
    /// The kind of node.
    pub virt: VirtRequirement,
    /// The remote memory backends a restore may read through; a start that names none is held to
    /// none, and a node that needs one refuses it.
    pub remote_memory: &'a [internal::RemoteMemoryBackend],
    /// The realizations its root may take; any where it names none.
    pub rootfs: &'a [internal::RootfsRealization],
}

impl Needs {
    /// What the placement step filters and ranks the nodes by. A checkpoint whose memory only
    /// the other kind of node reads than the tenant asks for is refused with both named, and so
    /// is a boot of a version with no kernel for the kind the tenant asks for.
    ///
    /// Every constraint is named here, so one that is added is decided on for every start.
    pub fn constraints(self, allowed: Allowed<'_>) -> Result<PlacementConstraints> {
        let reads_memory = self.memory.is_some();
        let memory = self.memory.unwrap_or_default();
        let virt = match memory.kind {
            Some(kind) if !allowed.virt.admits(kind) => return Err(other_kind(allowed.virt, kind)),
            Some(NodeKind::Hardware) => VirtRequirement::Hardware,
            Some(NodeKind::Pvm) => VirtRequirement::Pvm,
            None => allowed.virt,
        };
        let virt = match &self.kernels {
            Some(kinds) => with_a_kernel(virt, kinds)?,
            None => virt,
        };
        Ok(PlacementConstraints {
            // All else that a node may lack has a constraint of its own below.
            required_capabilities: (self.backend.map(backend_capability).into_iter())
                .chain(self.guest)
                .chain(self.network)
                .chain((self.versions).then(|| NodeCapability::DiskVersions.to_string()))
                .chain(memory.link_capability())
                .collect(),
            pinned_node: self.node,
            cpu_template: Some(memory.cpu_template).filter(|template| !template.is_empty()),
            restore_format: memory.restore_format,
            // A template a node file names is on every node that names it, and no node states it.
            template: None,
            origin: self.origin,
            memory_backends: match reads_memory {
                true => named(allowed.remote_memory),
                false => Vec::new(),
            },
            root_realizations: named(allowed.rootfs),
            memory_image: memory.image,
            agent_wire_major: memory.agent_wire_major.or(self.agent_wire_major),
            virt,
            mounts: self.mounts,
            registered_template: self.template,
            memory_base: memory.base,
        })
    }
}

/// A start that reads a checkpoint.
#[derive(Clone, Debug)]
pub struct Restore<'a> {
    /// The operation its room is held under.
    pub operation: OperationId,
    /// The room it needs.
    pub room: Room,
    /// The kind of node the tenant's policy asks for.
    pub virt: VirtRequirement,
    /// The template of the sandbox.
    pub template_ref: &'a str,
    /// The sandbox's mounts.
    pub mounts: &'a [internal::NodeMountDeclaration],
    /// What its network needs of a node.
    pub network: &'a [internal::NodeNetworkRequirement],
    /// The realizations its root may take; any where it names none.
    pub rootfs: &'a [internal::RootfsRealization],
    /// The remote memory backends it may take; a start that names none is held to none.
    pub remote_memory: &'a [internal::RemoteMemoryBackend],
    /// Its memory; none for a start that reads the disk alone.
    pub memory: Option<Memory>,
}

impl Restore<'_> {
    /// What the placement step plans by. A checkpoint whose memory only the other kind of node
    /// reads than the tenant asks for is refused with both named.
    pub fn start(self) -> Result<Start> {
        let constraints = Needs {
            // A registered template is held under its artifact's ID.
            template: ArtifactId::parse(self.template_ref).ok(),
            origin: None,
            agent_wire_major: None,
            backend: None,
            guest: Vec::new(),
            kernels: None,
            mounts: mount_demands(self.mounts),
            network: named(self.network),
            versions: false,
            node: None,
            memory: self.memory,
        }
        .constraints(Allowed {
            virt: self.virt,
            remote_memory: self.remote_memory,
            rootfs: self.rootfs,
        })?;
        self.room
            .request()
            .and_then(|request| Start::new(self.operation, request, constraints))
            .map_err(|error| {
                ApiError::refused(PublicCode::InvalidRequest, format!("the restore: {error}"))
            })
    }
}

/// What a node lacks for a start, in words.
pub(crate) fn lacking(unmet: Unmet<'_>) -> String {
    match unmet {
        Unmet::Pinned => "it is not the node the start names".to_owned(),
        Unmet::Kind(virt) => format!("it is not a {} node", virt.as_str()),
        Unmet::Capability(name) => format!("it does not have {name}"),
        Unmet::CpuTemplate(name) => format!("it does not run the CPU template {name}"),
        Unmet::RestoreFormat(format) => format!(
            "it does not read the restore format {} of revision {}",
            format.family, format.revision
        ),
        Unmet::Template(name) => format!("it does not hold the template {name}"),
        Unmet::Origin(name) => format!("it does not read the origin {name}"),
        Unmet::MemoryBackends(names, _) => {
            format!("it serves none of the memory backends {}", names.join(", "))
        }
        Unmet::RootRealizations(names, _) => {
            format!("it serves none of the roots {}", names.join(", "))
        }
        Unmet::AgentWire(major) => format!("it runs no agent of wire {major}"),
        Unmet::MountProvider(name, false) => format!("it has no room for mounts of {name}"),
        Unmet::MountProvider(name, true) => format!("its server of {name} is away"),
    }
}

/// The capability by which a node states that it runs `backend`.
fn backend_capability(backend: internal::NodeBackend) -> String {
    let vmm = match backend {
        internal::NodeBackend::Firecracker => "firecracker",
        internal::NodeBackend::CloudHv => "cloud-hypervisor",
        internal::NodeBackend::Simulated => "simulated",
    };
    NodeCapability::Backend(vmm).to_string()
}

/// The capabilities of a node that boots the guests of a template of `runtime`. A template that
/// names none has Linux guests, and does not say of which architecture. One whose guests boot
/// firmware runs on the nodes of that very firmware, sectors and shape: they are named by what
/// they are first, so that a refusal says it in words.
pub fn guest_capabilities(runtime: Option<&internal::TemplateRuntime>) -> Vec<String> {
    let exact = runtime
        .filter(|runtime| {
            matches!(
                runtime.boot,
                internal::TemplateRuntimeBoot::TemplateFirmwareBoot(_)
            )
        })
        .and_then(crate::guests::runtime_of)
        .map(|runtime| runtime.capability());
    std::iter::once(guest_capability(runtime))
        .chain(exact)
        .collect()
}

fn guest_capability(runtime: Option<&internal::TemplateRuntime>) -> String {
    match runtime {
        None => NodeCapability::GuestSystem("linux").to_string(),
        Some(runtime) => {
            let system = match runtime.platform.os {
                template_platform::Os::Linux => "linux",
                template_platform::Os::Android => "android",
                template_platform::Os::Windows => "windows",
                template_platform::Os::Macos => "macos",
            };
            let architecture = match runtime.platform.architecture {
                template_platform::Architecture::X8664 => "x86_64",
                template_platform::Architecture::Aarch64 => "aarch64",
            };
            NodeCapability::Guest(system, architecture).to_string()
        }
    }
}

/// The nodes that `virt` admits and whose kernel is among those of `kinds`.
fn with_a_kernel(virt: VirtRequirement, kinds: &[NodeKind]) -> Result<VirtRequirement> {
    let mut admitted = kinds.iter().copied().filter(|kind| virt.admits(*kind));
    match (admitted.next(), admitted.next()) {
        (None, _) => Err(ApiError::refused(
            PublicCode::UnsupportedCombination,
            format!(
                "the tenant's sandboxes run on {} nodes, and the template's version pins no kernel for them",
                virt.as_str()
            ),
        )),
        (Some(kind), None) => Ok(kind.into()),
        (Some(_), Some(_)) => Ok(virt),
    }
}

/// The kinds of node a boot of the version `record` finds a kernel for; none where it pins no
/// kernel.
pub(crate) fn kernels_of(record: &internal::StoreTemplateRecord) -> Option<Vec<NodeKind>> {
    let kernels = record.tools.as_ref()?.kernels.as_ref()?;
    let kinds = kernels
        .iter()
        .filter_map(|kernel| kind_of(Some(kernel.virt)));
    Some(kinds.collect())
}

fn other_kind(virt: VirtRequirement, kind: NodeKind) -> ApiError {
    ApiError::refused(
        PublicCode::UnsupportedCombination,
        format!(
            "the checkpoint's memory is of a {} node, the tenant's sandboxes run on {} nodes, and a guest's memory stays on the kind it was saved on",
            kind.as_str(),
            virt.as_str(),
        ),
    )
}

/// The names nodes state these by, sorted, each once.
pub(crate) fn named<T: ToString>(of: &[T]) -> Vec<String> {
    let mut names: Vec<String> = of.iter().map(ToString::to_string).collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// What `mounts` ask of each live-mount provider.
pub(crate) fn mount_demands(mounts: &[internal::NodeMountDeclaration]) -> Vec<MountDemand> {
    let mut demand: BTreeMap<&str, u32> = BTreeMap::new();
    for provider in mounts
        .iter()
        .filter_map(|mount| mount.source.provider.as_deref())
    {
        *demand.entry(provider).or_default() += 1;
    }
    demand
        .into_iter()
        .map(|(provider, count)| MountDemand {
            provider: provider.to_owned(),
            count,
        })
        .collect()
}

/// The incarnation of `node`.
pub fn key_of(node: &NodeEntry) -> NodeKey {
    NodeKey::new(node.node_id.clone(), InstanceId::from_uuid(node.instance))
}

/// The fact of `node`'s incarnation among `facts`.
pub fn fact_of<'a>(facts: &'a NodeList, node: &NodeEntry) -> Option<&'a NodeSnapshot> {
    facts.get(&key_of(node)).map(Arc::as_ref)
}

/// Whether `node` is of the kind `virt` asks for. One that names no kind is of none.
pub fn is_of_kind(node: &NodeEntry, facts: &NodeList, virt: VirtRequirement) -> bool {
    let stated = fact_of(facts, node).and_then(|fact| fact.traits.kind);
    virt == VirtRequirement::Any || stated.or(node.kind).is_some_and(|kind| virt.admits(kind))
}

/// Whether `node` can take `start` whatever room it has, as far as its facts say. Of a node with
/// no facts only the kind `virt` asks for is known, and the restore format it registered with.
pub fn can_take(node: &NodeEntry, facts: &NodeList, virt: VirtRequirement, start: &Start) -> bool {
    let reads = |saved: &RestoreFormat| {
        let own = node.restore_format.as_ref();
        own.is_some_and(|(family, revision)| *family == saved.family && *revision >= saved.revision)
    };
    match fact_of(facts, node) {
        Some(fact) => start.is_met_by(fact),
        None => {
            is_of_kind(node, facts, virt)
                && (start.constraints().restore_format.as_ref()).is_none_or(reads)
        }
    }
}

/// Those of `nodes` that are of the kind `virt` asks for; a cell without one is refused.
pub fn of_kind<'a>(
    nodes: impl Iterator<Item = &'a NodeEntry>,
    facts: &NodeList,
    virt: VirtRequirement,
) -> Result<Vec<&'a NodeEntry>> {
    let nodes: Vec<&NodeEntry> = nodes.filter(|node| is_of_kind(node, facts, virt)).collect();
    if nodes.is_empty() {
        return Err(no_target(facts, virt));
    }
    Ok(nodes)
}

/// The entry of an incarnation in the node table.
pub fn entry_of<'a>(view: &'a NodeView, key: &NodeKey) -> Option<&'a Arc<NodeEntry>> {
    view.incarnation(key.node_id.as_str(), &key.incarnation.uuid())
}

/// The nodes `start` is tried on, best first, of those of the node table that `admits` admits.
/// Its room at the first is held until [`Placer::start_answered`] says what became of it.
pub fn targets(
    placer: &dyn Placer,
    view: &NodeView,
    start: &Start,
    admits: impl Fn(&NodeEntry) -> bool,
) -> Vec<Arc<NodeEntry>> {
    let among = |key: &NodeKey| entry_of(view, key).is_some_and(|node| admits(node));
    placer
        .plan_start(start, &among)
        .iter()
        .filter_map(|key| entry_of(view, key).cloned())
        .collect()
}

/// Whether `node` takes creates now and has room for `request`, as the nodes' reports say. A node
/// that this replica does not hear has none.
pub(crate) fn has_room(facts: &NodeList, node: &NodeId, request: &ResourceVector) -> bool {
    let ask = facts.ask(request);
    facts
        .places_of(node)
        .any(|place| facts.copies(place, &ask).is_some_and(|copies| copies > 0))
}

/// Refuses a start that no node of the cell takes, before anything is charged for it.
///
/// Where no node takes creates now nothing is decided: placement waits for one. Where some do,
/// a tenant bound to a kind of node of which none does is told whether the cell has such nodes,
/// and a checkpoint no node restores is told so at once.
pub(crate) fn check_nodes(
    constraints: &PlacementConstraints,
    table: &NodeView,
    facts: &NodeList,
) -> Result<()> {
    let of_kind = PlacementConstraints {
        virt: constraints.virt,
        ..PlacementConstraints::default()
    };
    let restores = PlacementConstraints {
        required_capabilities: (constraints.required_capabilities.iter())
            .filter(|name| NodeCapability::is_guest_link(name))
            .cloned()
            .collect(),
        cpu_template: constraints.cpu_template.clone(),
        restore_format: constraints.restore_format.clone(),
        // A boot's agent is refused by the nodes that do not speak its wire, with the wire named.
        agent_wire_major: constraints
            .agent_wire_major
            .filter(|_| constraints.restore_format.is_some()),
        ..of_kind.clone()
    };
    if facts.any_placeable(&restores) || !facts.takes_creates() {
        return Ok(());
    }
    if facts.any_placeable(&of_kind) {
        return Err(ApiError::refused(
            PublicCode::SnapshotNotRestorable,
            "no live node of the cell restores the checkpoint",
        ));
    }
    let virt = constraints.virt;
    let stated = |node: &Arc<NodeSnapshot>| node.traits.kind.is_some_and(|kind| virt.admits(kind));
    // A node that never spoke may be of the kind though its registration does not say so.
    let registered = |node: &Arc<NodeEntry>| match fact_of(facts, node) {
        Some(_) => false,
        None => node.kind.is_none_or(|kind| virt.admits(kind)),
    };
    Err(
        if facts.iter().any(stated) || table.nodes().any(registered) {
            ApiError::refused(
                PublicCode::CapacityUnavailable,
                format!("no {} node of the cell takes creates now", virt.as_str()),
            )
        } else {
            no_node_of(virt)
        },
    )
}

fn no_node_of(virt: VirtRequirement) -> ApiError {
    ApiError::refused(
        PublicCode::UnsupportedCombination,
        format!("the cell has no {} node", virt.as_str()),
    )
}

/// Why no node takes a restore: a cell with no node of the tenant's kind never will.
pub fn no_target(facts: &NodeList, virt: VirtRequirement) -> ApiError {
    let kind = |node: &Arc<NodeSnapshot>| node.traits.kind;
    if virt != VirtRequirement::Any
        && !facts.is_empty()
        && !facts.iter().filter_map(kind).any(|kind| virt.admits(kind))
    {
        return no_node_of(virt);
    }
    ApiError::refused(
        PublicCode::CapacityUnavailable,
        "no node with room can run the sandbox",
    )
}

/// What a node's answer to a start says of the start and of the node.
pub fn said<T>(answer: &Result<T>) -> StartAnswer {
    match answer {
        Ok(_) => StartAnswer::Started,
        Err(error) if error.never_began() => StartAnswer::NotSent,
        Err(error) => match error.peer_code() {
            None => StartAnswer::Unanswered,
            Some(internal::InternalErrorCode::CapacityUnavailable) => StartAnswer::Busy,
            Some(
                internal::InternalErrorCode::Internal
                | internal::InternalErrorCode::OperationOutcomeAmbiguous
                | internal::InternalErrorCode::CreateOutcomeAmbiguous,
            ) => StartAnswer::Fault,
            Some(_) => StartAnswer::Refused,
        },
    }
}

#[cfg(test)]
#[path = "targets.test.rs"]
mod tests;
