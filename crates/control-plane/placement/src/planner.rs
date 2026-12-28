//! Where a start that reads a checkpoint goes: an archived resume, the target of a migration or
//! of a handoff's next attempt, the restore of a replica, and the children of a fork.
//!
//! Such a start asks no ticket and waits in no queue: it is given a few nodes, best first, and
//! asks them in turn; each node's own ledger decides. Every filter and every rank is read of the
//! nodes the last round listed, the fault board, and the in-flight account, where a start given
//! to a node takes its room at once: starts planned within one beat do not spend it twice.

use std::cmp::{Ordering, Reverse};
use std::collections::BinaryHeap;
use std::sync::Arc;

use agentrun_identity::{NodeId, OperationId};
use agentrun_scheduling::{
    Answer, DomainId, FaultBand, MEMORY, MemoryDistance, NodeKey, NodeSnapshot,
    PlacementConstraints, PressureLevel, ResourceVector, SANDBOX, Subject, TemplateDistance,
    UnixMs, VCPU, settled_by_traits, stable_tie, unmet_constraint, unmet_trait,
};
use ahash::AHashMap;

use crate::board::FaultBoard;
use crate::claims::InFlightClaims;
use crate::create::{subjects_of, template_key_of};
use crate::nodes::NodeList;

/// The nodes a start is given at most: where it is tried, and where next.
pub const TARGETS: usize = 3;

const MIB: u64 = 1 << 20;

/// What keeps a node from being given starts, beside its room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlannerSettings {
    /// The starts under way at which a node is passed over: those it reports and those this
    /// replica sent it since.
    pub max_starting_per_node: u32,
    /// The least free disk of a node, in each of its two trees; at least 1 MiB.
    pub min_free_disk_mib: u64,
}

impl Default for PlannerSettings {
    fn default() -> Self {
        PlannerSettings {
            max_starting_per_node: 16,
            min_free_disk_mib: 1,
        }
    }
}

/// A start that reads a checkpoint: what it takes of its node and what the node must present.
#[derive(Clone, Debug)]
pub struct Start {
    operation: OperationId,
    request: Arc<ResourceVector>,
    constraints: PlacementConstraints,
    origin: Option<NodeId>,
    /// What the origin must present, where it holds what the start reads.
    at_origin: Option<PlacementConstraints>,
    template_key: Option<String>,
    /// The subjects that keep a fault score.
    carried: Vec<Subject>,
}

impl Start {
    /// The start of `operation`, which takes `request` and asks `constraints` of its node.
    pub fn new(
        operation: OperationId,
        request: ResourceVector,
        constraints: PlacementConstraints,
    ) -> agentrun_scheduling::Result<Self> {
        let constraints = constraints.normalize()?;
        Ok(Start {
            operation,
            request: Arc::new(request),
            origin: None,
            at_origin: None,
            template_key: template_key_of(&constraints),
            carried: subjects_of(&constraints)
                .into_iter()
                .filter(Subject::keeps_fault_score)
                .collect(),
            constraints,
        })
    }

    /// The start prefers `node`, which the sandbox left.
    #[must_use]
    pub fn from_node(mut self, node: NodeId) -> Self {
        self.origin = Some(node);
        self
    }

    /// The start prefers `node`, which holds the checkpoint: there it needs no remote memory.
    #[must_use]
    pub fn from_holder(mut self, node: NodeId) -> Self {
        self.at_origin = Some(PlacementConstraints {
            memory_backends: Vec::new(),
            ..self.constraints.clone()
        });
        self.from_node(node)
    }

    /// Its operation, under which its room is spoken for.
    pub fn operation(&self) -> OperationId {
        self.operation
    }

    /// Whether `node` is one that takes starts and presents what this one needs, whatever room it
    /// has now.
    pub fn is_met_by(&self, node: &NodeSnapshot) -> bool {
        let key = self.template_key.as_deref();
        let meets =
            |constraints: &PlacementConstraints| unmet_constraint(node, constraints, key).is_none();
        let lays_out = || {
            node.traits
                .withdrew_memory(&self.constraints.memory_backends)
                && meets(&PlacementConstraints {
                    memory_backends: Vec::new(),
                    ..self.constraints.clone()
                })
        };
        node.placeable && (meets(&self.constraints) || lays_out())
    }

    /// What it takes of its node.
    pub fn request(&self) -> &ResourceVector {
        &self.request
    }

    /// What a node must present.
    pub fn constraints(&self) -> &PlacementConstraints {
        &self.constraints
    }
}

/// Takes from the children the second and third nodes that they could not go to within `bound`.
/// A node counts every child that may come to it, so the bound holds whichever nodes refuse.
fn keep_spread(children: &mut [Vec<NodeKey>], bound: u32) {
    let mut coming: AHashMap<NodeKey, u32> = AHashMap::new();
    for first in children.iter().filter_map(|nodes| nodes.first()) {
        *coming.entry(first.clone()).or_default() += 1;
    }
    for nodes in children {
        let mut others = 0..;
        nodes.retain(|node| {
            if others.next() == Some(0) {
                return true;
            }
            let coming = coming.entry(node.clone()).or_default();
            let fits = *coming < bound;
            *coming += u32::from(fits);
            fits
        });
    }
}

/// How the children of a fork are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Children {
    /// How many there are.
    pub count: u32,
    /// The most one node is given.
    pub max_per_node: Option<u32>,
    /// A node at that bound ranks last; otherwise it is given no more.
    pub relax: bool,
}

/// What became of a start at its node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartAnswer {
    /// It runs.
    Started,
    /// The node refused it for what it is or for what the node holds.
    Refused,
    /// The node had no room for it.
    Busy,
    /// The node failed.
    Fault,
    /// No answer came: it may run.
    Unanswered,
    /// It was never sent.
    NotSent,
}

/// The rank of a node for a start: compared field by field, less is better. What the caller
/// prefers comes first, then what is so of every start.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    /// It offers no remote memory the start may take now.
    lays_out: bool,
    /// Its sandboxes cannot be reached now.
    traffic_degraded: bool,
    /// A fork's child: the node has as many of its children as one node should.
    at_spread: bool,
    /// A fork's child: the node has as many starts under way as it takes at once.
    at_starts: bool,
    band: FaultBand,
    pressure: PressureLevel,
    /// A sandbox: how near the node is to its memory. Children rank by it below.
    own_memory: MemoryDistance,
    /// A fork's child: the node has none of its children yet.
    unopened: bool,
    elsewhere: bool,
    template: TemplateDistance,
    memory: MemoryDistance,
    /// How many more of it the node holds after it: the least of its vCPUs, memory, slots and
    /// the host's own memory.
    fit: Reverse<u64>,
    headroom_mib: Reverse<u64>,
    tie: u64,
    place: usize,
}

/// What a node has room for, less what is spoken for, in copies of a start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Room {
    /// Of everything the start takes that the node sells.
    copies: u64,
    /// Of what the fit is told by.
    fit: u64,
    free_memory: u64,
    /// It withdrew the remote memory the start may take: it would lay the memory out whole
    /// before the start, if it can at all.
    lays_out: bool,
}

/// One planning of starts.
#[derive(Clone, Copy, Debug)]
pub struct Planner<'a> {
    /// The nodes of the last round.
    pub nodes: &'a NodeList,
    /// The faults this replica holds against nodes.
    pub board: &'a FaultBoard,
    /// The room this replica's starts and creates took that no report shows.
    pub claims: &'a InFlightClaims,
    /// The settings.
    pub settings: &'a PlannerSettings,
    /// The placement domain.
    pub domain: &'a DomainId,
    /// The instant.
    pub now: UnixMs,
}

impl Planner<'_> {
    /// The nodes `start` is tried on, best first, of those `among` admits: at most [`TARGETS`].
    pub fn targets(&self, start: &Start, among: &dyn Fn(&NodeKey) -> bool) -> Vec<NodeKey> {
        let mut best: Vec<Rank> = Vec::with_capacity(TARGETS + 1);
        self.each(start, |place, node, room| {
            if self.starting(node) >= self.settings.max_starting_per_node {
                return;
            }
            let mut rank = self.rank(start, place, node, room);
            rank.own_memory = rank.memory;
            let at = best.partition_point(|kept| *kept < rank);
            if at < TARGETS && among(&node.key) {
                best.insert(at, rank);
                best.truncate(TARGETS);
            }
        });
        self.asked(best.iter()).collect()
    }

    /// The nodes each child of a fork is tried on, best first, of those `among` admits. A child
    /// takes its room before the next is laid out, so children fill a node before they open
    /// another; one that fits nowhere is given none. A node with as many starts under way as it
    /// takes at once ranks last and is not left out: a fork's children wait for their node.
    pub fn children(
        &self,
        start: &Start,
        children: Children,
        among: &dyn Fn(&NodeKey) -> bool,
    ) -> Vec<Vec<NodeKey>> {
        let mut seats: BinaryHeap<Reverse<Seat>> = BinaryHeap::new();
        self.each(start, |place, node, room| {
            if !among(&node.key) {
                return;
            }
            let mut rank = self.rank(start, place, node, room);
            rank.at_starts = self.starting(node) >= self.settings.max_starting_per_node;
            rank.unopened = true;
            seats.push(Reverse(Seat {
                rank,
                room,
                placed: 0,
            }));
        });
        let bound = children.max_per_node.unwrap_or(u32::MAX);
        let asked_mib = start.request.get(MEMORY) / MIB;
        let mut laid: Vec<Vec<NodeKey>> = (0..children.count)
            .map(|_| {
                let mut tried: Vec<Seat> = (0..TARGETS)
                    .filter_map(|_| seats.pop().map(|Reverse(seat)| seat))
                    .collect();
                let nodes = self.asked(tried.iter().map(|seat| &seat.rank)).collect();
                if let Some(first) = tried.first_mut() {
                    first.placed += 1;
                    first.room.copies -= 1;
                    first.rank.unopened = false;
                    first.rank.at_spread = first.placed >= bound;
                    first.rank.fit.0 = first.rank.fit.0.saturating_sub(1);
                    first.rank.headroom_mib.0 = first.rank.headroom_mib.0.saturating_sub(asked_mib);
                }
                seats.extend(
                    tried
                        .into_iter()
                        .filter(|seat| {
                            seat.room.copies > 0 && (children.relax || seat.placed < bound)
                        })
                        .map(Reverse),
                );
                nodes
            })
            .collect();
        if !children.relax {
            keep_spread(&mut laid, bound);
        }
        laid
    }

    /// Takes the room of `copies` of `start` at `node` until a report shows them.
    pub fn claim(&self, start: &Start, node: &NodeKey, copies: u32) {
        let mut request = Arc::clone(&start.request);
        if copies > 1 {
            let mut all = ResourceVector::new();
            for _ in 0..copies {
                if all.checked_add_assign(&start.request).is_err() {
                    break;
                }
            }
            request = Arc::new(all);
        }
        self.claims
            .claim_start(node, start.operation, request, self.now);
        self.claims
            .takes_mounts(node, start.operation, &start.constraints.mounts, copies);
    }

    /// What became of `start` at `node`: what it took is given back or left for a report to show,
    /// and the node is weighed by it.
    pub fn answered(&self, start: &Start, node: &NodeKey, answer: StartAnswer) {
        let says = match answer {
            StartAnswer::Started => Some(Answer::Accepted),
            StartAnswer::Refused | StartAnswer::NotSent => None,
            StartAnswer::Busy => Some(Answer::TakeBusy),
            StartAnswer::Fault => Some(Answer::TakeFault),
            StartAnswer::Unanswered => Some(Answer::NoAnswer),
        };
        if !matches!(answer, StartAnswer::Fault | StartAnswer::Unanswered) {
            self.claims.release(node, start.operation);
        }
        if let Some(says) = says {
            let holdings = self
                .nodes
                .get(node)
                .map_or(0, |node| node.holdings_revision);
            self.board
                .weigh(node, says, &start.carried, holdings, self.now);
        }
    }

    /// The nodes of `ranks`, in order. One that would have to lay the memory out is asked only
    /// where no node offers it remotely.
    fn asked<'r>(
        &'r self,
        ranks: impl Iterator<Item = &'r Rank> + 'r,
    ) -> impl Iterator<Item = NodeKey> + 'r {
        let mut first = None;
        ranks
            .take_while(move |rank| *first.get_or_insert(rank.lays_out) == rank.lays_out)
            .map(|rank| self.nodes[rank.place].key.clone())
    }

    /// The starts under way at `node`: those it reported, and those of this replica since.
    fn starting(&self, node: &NodeSnapshot) -> u32 {
        let sent = u32::try_from(self.claims.count(&node.key)).unwrap_or(u32::MAX);
        node.starting.saturating_add(sent)
    }

    /// Every node that may take `start` and has room for it now.
    fn each(&self, start: &Start, mut may: impl FnMut(usize, &NodeSnapshot, Room)) {
        let ask = self.nodes.ask(&start.request);
        // What the traits of a node settle is asked once for all nodes of those traits.
        let without_image = PlacementConstraints {
            memory_image: None,
            ..start.constraints.clone()
        };
        let without_backends = PlacementConstraints {
            memory_backends: Vec::new(),
            ..start.constraints.clone()
        };
        let by_traits = settled_by_traits(&without_image);
        let mut meets: AHashMap<usize, bool> = AHashMap::new();
        for (place, node) in self.nodes.iter().enumerate() {
            // Most nodes of a full cell are told from the columns alone. A node that could hold
            // none may be one that does not sell all the start takes.
            if !node.placeable || self.nodes.copies(place, &ask) == Some(0) {
                continue;
            }
            let at_origin = start
                .at_origin
                .as_ref()
                .filter(|_| start.origin.as_ref() == Some(&node.key.node_id));
            let constraints = at_origin.unwrap_or(&start.constraints);
            let key = start.template_key.as_deref();
            let meets = (by_traits
                && *meets
                    .entry(self.nodes.traits_at(place))
                    .or_insert_with(|| unmet_trait(&node.traits, &without_image).is_none()))
                || unmet_constraint(node, constraints, key).is_none();
            let lays_out = !meets
                && node.traits.withdrew_memory(&constraints.memory_backends)
                && unmet_constraint(node, &without_backends, key).is_none();
            if !(meets || lays_out)
                || node.traits.domain != *self.domain
                || !node
                    .free_disk_mib
                    .is_some_and(|free| free >= self.settings.min_free_disk_mib.max(1))
                // A node states its holdings before it is asked for a registered template.
                || (start.constraints.registered_template.is_some() && node.holdings.is_none())
            {
                continue;
            }
            if let Some(room) = self.room(start, node) {
                may(place, node, Room { lays_out, ..room });
            }
        }
    }

    /// The room `node` has for `start` less what is spoken for there; none where it has none. A
    /// resource the node does not sell bounds nothing.
    fn room(&self, start: &Start, node: &NodeSnapshot) -> Option<Room> {
        let claimed = self.claims.held(&node.key);
        let free = |name| {
            let claimed = claimed.as_ref().map_or(0, |held| held.quantity(name));
            node.free.quantity(name).saturating_sub(claimed)
        };
        let mount_copies = match start.constraints.mounts.is_empty() {
            true => u64::MAX,
            false => node.mount_copies(&start.constraints, &self.claims.mounts(&node.key)),
        };
        let mut room = Room {
            copies: mount_copies,
            fit: mount_copies,
            free_memory: 0,
            lays_out: false,
        };
        for (name, asked) in start.request.iter() {
            if node.allocatable.quantity(name) == 0 {
                continue;
            }
            let free = free(name);
            let copies = free / asked;
            room.copies = room.copies.min(copies);
            if [VCPU, MEMORY, SANDBOX].contains(&name.as_str()) {
                room.fit = room.fit.min(copies);
            }
            if name.as_str() == MEMORY {
                room.free_memory = free;
                if let Some(host) = node.host_memory {
                    let left = host.total_mib.saturating_sub(host.used_mib);
                    room.fit = room.fit.min(left / (asked / MIB).max(1));
                }
            }
        }
        (room.copies > 0).then_some(room)
    }

    fn rank(&self, start: &Start, place: usize, node: &NodeSnapshot, room: Room) -> Rank {
        let (_, band) =
            self.board
                .look(&node.key, &start.carried, node.holdings_revision, self.now);
        let asked = start.request.get(MEMORY);
        Rank {
            lays_out: room.lays_out,
            traffic_degraded: node.traffic_degraded,
            at_spread: false,
            at_starts: false,
            band: node.band(band),
            pressure: node.pressure,
            own_memory: MemoryDistance::None,
            unopened: false,
            elsewhere: start.origin.as_ref() != Some(&node.key.node_id),
            template: node.template_distance(start.template_key.as_deref()),
            memory: node.memory_distance(&start.constraints),
            fit: Reverse(room.fit.saturating_sub(1)),
            headroom_mib: Reverse(room.free_memory.saturating_sub(asked) / MIB),
            tie: stable_tie(&start.operation, &node.key.node_id),
            place,
        }
    }
}

/// A node as the children of a fork are laid out.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Seat {
    rank: Rank,
    room: Room,
    placed: u32,
}

impl PartialOrd for Seat {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Seat {
    /// No two seats have one place, which every rank ends with.
    fn cmp(&self, other: &Self) -> Ordering {
        self.rank.cmp(&other.rank)
    }
}

#[cfg(test)]
#[path = "planner.test.rs"]
mod tests;
