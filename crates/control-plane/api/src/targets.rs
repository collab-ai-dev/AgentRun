//! What a start that reads a sandbox's checkpoint asks of its node, and the nodes it is tried on:
//! an archived resume, a migration's target, a handoff's next candidate, the restore of a replica
//! and the children of a fork.
//!
//! The placement step's planner chooses: every filter and every rank is its own. Here the
//! checkpoint, the sandbox's plan and the tenant's policy become what it filters by.

use std::collections::BTreeMap;
use std::sync::Arc;

use agentrun_cp_placement::nodes::NodeList;
use agentrun_cp_placement::planner::{Start, StartAnswer};
use agentrun_error::PublicCode;
use agentrun_identity::{ArtifactId, InstanceId, OperationId};
use agentrun_internal_api::models as internal;
use agentrun_scheduling::{
    DISK, MEMORY, MountDemand, NATIVE_NETWORK_SLOTS, NodeKey, NodeKind, NodeSnapshot,
    PlacementConstraints, ResourceVector, RestoreFormat, SANDBOX, VCPU, VirtRequirement,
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
            disk_mib: resources.disk_mib,
        }
    }

    fn request(self) -> agentrun_scheduling::Result<ResourceVector> {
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
}

impl Memory {
    /// The memory of the sandbox that runs on `node` under `cpu_template`: a checkpoint of it is
    /// saved as that node saves.
    pub fn of_guest(cpu_template: &str, node: Option<&NodeEntry>) -> Self {
        Memory {
            cpu_template: cpu_template.to_owned(),
            restore_format: node
                .and_then(|node| node.restore_format.clone())
                .map(|(family, revision)| RestoreFormat { family, revision }),
            kind: node.and_then(|node| node.kind),
            ..Memory::default()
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
fn wire_major(text: &str) -> Option<u32> {
    text.split('.').next()?.parse().ok()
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
        let mut constraints = PlacementConstraints {
            virt: self.virt,
            // A registered template is held under its artifact's ID; a configured one is on every
            // node that names it, and no node states it.
            registered_template: ArtifactId::parse(self.template_ref).ok(),
            root_realizations: named(self.rootfs),
            mounts: mount_demands(self.mounts),
            ..PlacementConstraints::default()
        };
        if let Some(memory) = self.memory {
            if let Some(kind) = memory.kind {
                if !self.virt.admits(kind) {
                    return Err(other_kind(self.virt, kind));
                }
                constraints.virt = match kind {
                    NodeKind::Hardware => VirtRequirement::Hardware,
                    NodeKind::Pvm => VirtRequirement::Pvm,
                };
            }
            constraints.cpu_template =
                Some(memory.cpu_template).filter(|template| !template.is_empty());
            constraints.restore_format = memory.restore_format;
            constraints.agent_wire_major = memory.agent_wire_major;
            constraints.memory_backends = named(self.remote_memory);
            constraints.memory_image = memory.image;
            constraints.memory_base = memory.base;
        }
        self.room
            .request()
            .and_then(|request| Start::new(self.operation, request, constraints))
            .map_err(|error| {
                ApiError::refused(PublicCode::InvalidRequest, format!("the restore: {error}"))
            })
    }
}

fn other_kind(virt: VirtRequirement, kind: NodeKind) -> ApiError {
    ApiError::refused(
        PublicCode::UnsupportedCombination,
        format!(
            "the sandbox's memory is of a {} node and the tenant's sandboxes run on {} nodes",
            kind.as_str(),
            virt.as_str(),
        ),
    )
}

/// The names nodes state these by, sorted, each once.
fn named<T: ToString>(of: &[T]) -> Vec<String> {
    let mut names: Vec<String> = of.iter().map(ToString::to_string).collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// What `mounts` ask of each live-mount provider.
fn mount_demands(mounts: &[internal::NodeMountDeclaration]) -> Vec<MountDemand> {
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

/// Why no node takes a restore: a cell with no node of the tenant's kind never will.
pub fn no_target(facts: &NodeList, virt: VirtRequirement) -> ApiError {
    let kind = |node: &Arc<NodeSnapshot>| node.traits.kind;
    if virt != VirtRequirement::Any
        && !facts.is_empty()
        && !facts.iter().filter_map(kind).any(|kind| virt.admits(kind))
    {
        return ApiError::refused(
            PublicCode::UnsupportedCombination,
            format!("the cell has no {} node", virt.as_str()),
        );
    }
    ApiError::refused(
        PublicCode::CapacityUnavailable,
        "no node with room can restore the sandbox",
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
