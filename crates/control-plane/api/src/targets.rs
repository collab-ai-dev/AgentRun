//! Where a start that reads a sandbox's checkpoint goes: an archived resume, a migration's
//! target, a handoff's next candidate and the restore of a replica.
//!
//! The choice only ranks: the node's own ledger decides. What the placement step states of a
//! node passes it over where the start cannot run there, so a full node is not asked again and
//! again while another has room; a node the placement step states nothing of is asked last.

use std::cmp::Reverse;
use std::sync::Arc;

use agentrun_identity::{ArtifactId, Uuid};
use agentrun_internal_api::models as internal;
use agentrun_scheduling::{
    DISK, MEMORY, NATIVE_NETWORK_SLOTS, NodeKind, NodeSnapshot, PressureLevel, SANDBOX, VCPU,
    VirtRequirement,
};

use crate::nodes::NodeEntry;

/// The targets one start tries at most.
pub const RESTORE_TARGETS: usize = 3;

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

    /// What it takes of each resource a node sells.
    fn needs(self) -> [(&'static str, u64); 5] {
        [
            (SANDBOX, 1),
            (NATIVE_NETWORK_SLOTS, 1),
            (VCPU, u64::from(self.vcpus).saturating_mul(1_000)),
            (MEMORY, self.mem_mib.saturating_mul(MIB)),
            (DISK, self.disk_mib.saturating_mul(MIB)),
        ]
    }

    /// How many such starts the free room of `fact` holds; a resource the node does not sell
    /// bounds nothing.
    fn fits(self, fact: &NodeSnapshot) -> u64 {
        self.needs()
            .into_iter()
            .filter(|(name, need)| *need > 0 && fact.allocatable.get(name) > 0)
            .map(|(name, need)| fact.free.get(name) / need)
            .min()
            .unwrap_or(u64::MAX)
    }
}

/// The class of node that restores a checkpoint's memory.
#[derive(Clone, Copy, Debug)]
pub struct MemoryClass<'a> {
    /// The CPU template the guest saw.
    pub cpu_template: &'a str,
    /// The checkpoint's restore format, where it is known: its family and revision.
    pub restore_format: Option<(&'a str, u64)>,
    /// The kind of node it was taken on, where it is known: only that kind reads its memory.
    pub kind: Option<NodeKind>,
}

impl MemoryClass<'_> {
    /// Whether `node` may restore the class. A node that states no class is not passed over:
    /// it refuses what it cannot restore.
    fn admits(&self, node: &NodeEntry, kind: Option<NodeKind>) -> bool {
        let template = self.cpu_template.is_empty()
            || node.cpu_templates.is_empty()
            || node.cpu_templates.iter().any(|t| t == self.cpu_template);
        let format = match (self.restore_format, &node.restore_format) {
            (Some((family, revision)), Some((reads, newest))) => {
                reads == family && *newest >= revision
            }
            _ => true,
        };
        let same_kind = match (self.kind, kind) {
            (Some(taken_on), Some(kind)) => taken_on == kind,
            _ => true,
        };
        template && format && same_kind
    }
}

/// What a node must be to run a start, whatever room it has.
#[derive(Clone, Copy, Debug, Default)]
pub struct Admits<'a> {
    /// The kind of node the tenant's policy asks for.
    pub virt: VirtRequirement,
    /// The class its memory needs; none for a start that reads the disk alone.
    pub class: Option<MemoryClass<'a>>,
}

impl Admits<'_> {
    /// Whether `node`, of which the placement step states `fact`, may run the start. A node
    /// that names no kind is passed over where the tenant asks for one: nothing after this
    /// choice reads the tenant's policy.
    pub fn admits(&self, node: &NodeEntry, fact: Option<&NodeSnapshot>) -> bool {
        let kind = fact.and_then(|fact| fact.kind).or(node.kind);
        let virt =
            self.virt == VirtRequirement::Any || kind.is_some_and(|kind| self.virt.admits(kind));
        virt && self.class.is_none_or(|class| class.admits(node, kind))
    }
}

/// The fact of `node`'s incarnation among `facts`.
pub fn fact_of<'a>(facts: &'a [Arc<NodeSnapshot>], node: &NodeEntry) -> Option<&'a NodeSnapshot> {
    facts
        .iter()
        .find(|fact| {
            fact.key.node_id == node.node_id && fact.key.incarnation.uuid() == node.instance
        })
        .map(Arc::as_ref)
}

/// What a start ranks its targets by.
#[derive(Clone, Copy, Debug)]
pub struct RestorePlacement<'a> {
    /// The node the sandbox left, where it may be asked: it may keep a copy of the checkpoint.
    pub source: Option<&'a str>,
    /// The incarnations that are not asked.
    pub excluded: &'a [Uuid],
    /// The checkpoint, whose decoded memory image a node may hold.
    pub artifact: Option<&'a ArtifactId>,
    /// The room the start needs.
    pub room: Room,
    /// What a node must be to run it.
    pub admits: Admits<'a>,
}

/// The nodes a start tries, best first, at most [`RESTORE_TARGETS`]. A node of another kind than
/// the tenant's policy asks for, or whose class cannot restore the checkpoint, is passed over; so
/// is one the placement step states is not placeable or has no room in a resource it sells. The rest rank calm host pressure first, then a node
/// that holds a decoded memory image of the checkpoint, then the node the sandbox left, then
/// the most starts of this size its free room holds, then its free memory. A node the placement
/// step states nothing of ranks after them all.
pub fn restore_targets(
    nodes: impl IntoIterator<Item = Arc<NodeEntry>>,
    facts: &[Arc<NodeSnapshot>],
    placement: &RestorePlacement<'_>,
) -> Vec<Arc<NodeEntry>> {
    let mut ranked: Vec<_> = nodes
        .into_iter()
        .filter(|node| !placement.excluded.contains(&node.instance))
        .filter_map(|node| {
            let fact = fact_of(facts, &node);
            if !placement.admits.admits(&node, fact) {
                return None;
            }
            let fits = fact.map_or(0, |fact| placement.room.fits(fact));
            if fact.is_some_and(|fact| !fact.placeable) || (fact.is_some() && fits == 0) {
                return None;
            }
            let rank = (
                fact.is_none(),
                fact.map_or(PressureLevel::Normal, |fact| fact.pressure),
                !fact.is_some_and(|fact| fact.holds_image(placement.artifact)),
                Some(node.node_id.as_str()) != placement.source,
                Reverse(fits),
                Reverse(fact.map_or(0, |fact| fact.free.get(MEMORY) / MIB)),
                node.node_id.to_string(),
            );
            Some((rank, node))
        })
        .collect();
    ranked.sort_by(|a, b| a.0.cmp(&b.0));
    ranked
        .into_iter()
        .take(RESTORE_TARGETS)
        .map(|(_, node)| node)
        .collect()
}

#[cfg(test)]
#[path = "targets.test.rs"]
mod tests;
