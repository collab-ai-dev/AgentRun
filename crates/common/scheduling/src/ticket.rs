//! Wait tickets: an operation queued at a node for an offer of room, and the constraints a create
//! carries.

use std::collections::HashSet;
use std::fmt;

use agentrun_identity::{
    ArtifactId, NodeId, OperationId, SchedulerInstanceId, TemplateVersion, TenantId, WaitTicketId,
};
use serde::{Deserialize, Serialize};

use crate::analysis::RestoreFormat;
use crate::error::{Result, invalid};
use crate::grant::AdmissionGeneration;
use crate::node::VirtRequirement;
use crate::resource::{ResourceMeaning, ResourceVector};
use crate::value::{DomainId, NodeKey, UnixMs, WarmKeyText};

/// A demand for live-mount slots of one provider.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct MountDemand {
    /// The provider.
    pub provider: String,
    /// How many mounts of it the start makes; at least 1.
    pub count: u32,
}

/// What a node must present for a create, beyond room. Each field names a filter or a rank;
/// an empty field constrains nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct PlacementConstraints {
    /// Capabilities the node must list.
    pub required_capabilities: Vec<String>,
    /// The one node the create may run on.
    pub pinned_node: Option<NodeId>,
    /// The CPU template the node must run.
    pub cpu_template: Option<String>,
    /// The restore format the node must read: the same family, at the same or a newer revision.
    pub restore_format: Option<RestoreFormat>,
    /// A template a node that has published its holdings must hold; never beside
    /// `registered_template`.
    pub template: Option<TemplateVersion>,
    /// The origin the start reads.
    pub origin: Option<String>,
    /// Remote memory backends the node may offer, any one of them.
    pub memory_backends: Vec<String>,
    /// Root realizations the node may offer, any one of them.
    pub root_realizations: Vec<String>,
    /// A checkpoint whose decoded memory image the node should hold.
    pub memory_image: Option<ArtifactId>,
    /// The agent wire major the node must speak.
    pub agent_wire_major: Option<u32>,
    /// The tenant's kind requirement.
    pub virt: VirtRequirement,
    /// Live-mount demands, each provider once.
    pub mounts: Vec<MountDemand>,
    /// A registered template: a rank only (a node that lacks it pulls it).
    pub registered_template: Option<ArtifactId>,
    /// The startup snapshot the restored memory is based on: a rank only.
    pub memory_base: Option<ArtifactId>,
}

impl PlacementConstraints {
    /// Checks the constraints and puts every list in its one order (sorted).
    pub fn normalize(mut self) -> Result<Self> {
        if self.template.is_some() && self.registered_template.is_some() {
            return invalid(
                "placement constraints",
                "a template beside a registered template",
            );
        }
        for (list, what) in [
            (&mut self.required_capabilities, "required capabilities"),
            (&mut self.memory_backends, "memory backends"),
            (&mut self.root_realizations, "root realizations"),
        ] {
            if list.iter().any(String::is_empty) {
                return invalid(what, "an empty name");
            }
            list.sort_unstable();
            if list.windows(2).any(|pair| pair[0] == pair[1]) {
                return invalid(what, "a name given twice");
            }
        }
        self.mounts.sort_unstable();
        if self
            .mounts
            .iter()
            .any(|demand| demand.provider.is_empty() || demand.count == 0)
        {
            return invalid("mount demands", "an empty provider or a count of zero");
        }
        if self
            .mounts
            .windows(2)
            .any(|pair| pair[0].provider == pair[1].provider)
        {
            return invalid("mount demands", "a provider given twice");
        }
        Ok(self)
    }
}

/// The parts of a wait ticket, before validation.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WaitTicketParts {
    /// The ticket.
    pub ticket_id: WaitTicketId,
    /// The operation it queues.
    pub operation: OperationId,
    /// The node and incarnation it is queued at.
    pub node: NodeKey,
    /// The replica that sent it.
    pub scheduler: SchedulerInstanceId,
    /// The tenant charged.
    pub tenant: TenantId,
    /// The placement domain.
    pub domain: DomainId,
    /// The admission generation it was sent under.
    pub generation: AdmissionGeneration,
    /// The original request deadline.
    pub not_after: UnixMs,
    /// When the operation was received; the node queues tickets by it.
    pub arrival: UnixMs,
    /// The resources the create needs.
    pub request: ResourceVector,
    /// What each requested resource means in the sender's catalog.
    pub meanings: Vec<ResourceMeaning>,
    /// What the node must present.
    pub constraints: PlacementConstraints,
    /// The warm key of a stock build; `None` for any other create.
    pub warm_key: Option<WarmKeyText>,
}

/// A wait ticket: an operation queued at one node until the node offers room for it.
///
/// The request names a resource with a quantity above zero, the meanings name each resource
/// once (sorted), the arrival is not after the deadline, and the constraints are normalized.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WaitTicket(WaitTicketParts);

impl WaitTicket {
    /// A ticket from its parts, validated and normalized.
    pub fn new(mut parts: WaitTicketParts) -> Result<Self> {
        if parts.request.is_zero() {
            return invalid("wait ticket", "the request asks for nothing");
        }
        if parts.arrival > parts.not_after {
            return invalid("wait ticket", "the arrival is after the deadline");
        }
        parts
            .meanings
            .sort_unstable_by(|left, right| left.name.cmp(&right.name));
        let mut names = HashSet::with_capacity(parts.meanings.len());
        if !parts
            .meanings
            .iter()
            .all(|meaning| names.insert(&meaning.name))
        {
            return invalid("wait ticket", "a resource meaning given twice");
        }
        parts.constraints = parts.constraints.normalize()?;
        Ok(WaitTicket(parts))
    }

    /// The ticket's parts.
    pub fn parts(&self) -> &WaitTicketParts {
        &self.0
    }

    /// The ticket's parts, owned.
    pub fn into_parts(self) -> WaitTicketParts {
        self.0
    }

    /// Whether the request deadline has passed at `now`.
    pub fn is_late(&self, now: UnixMs) -> bool {
        now > self.0.not_after
    }
}

/// What a node does with a ticket for an operation, given the generation of the ticket it holds
/// for that operation (a node holds at most one ticket and one live offer per operation).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TicketArrival {
    /// The node holds no ticket for the operation: queue it.
    New,
    /// A lower generation than the one held: refused `stale_generation`.
    Stale,
    /// The same generation: answered as queued again.
    Requeued,
    /// A higher generation: once the node would admit it, it ends the old ticket and its live
    /// offer, gives the offer's room back, and tells the old ticket's sender
    /// `generation_superseded`.
    Supersedes,
}

impl TicketArrival {
    /// The arrival of a ticket of `incoming` generation where the node holds `held`.
    pub fn of(held: Option<AdmissionGeneration>, incoming: AdmissionGeneration) -> Self {
        match held {
            None => TicketArrival::New,
            Some(held) if incoming < held => TicketArrival::Stale,
            Some(held) if incoming == held => TicketArrival::Requeued,
            Some(_) => TicketArrival::Supersedes,
        }
    }
}

/// Why a node ended a ticket.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TicketTerminalReason {
    /// The scheduler cancelled it.
    Cancelled,
    /// Its deadline passed.
    TicketExpired,
    /// A ticket of a higher generation replaced it.
    GenerationSuperseded,
    /// The node is draining.
    NodeDraining,
}

impl TicketTerminalReason {
    /// The reason's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            TicketTerminalReason::Cancelled => "cancelled",
            TicketTerminalReason::TicketExpired => "ticket_expired",
            TicketTerminalReason::GenerationSuperseded => "generation_superseded",
            TicketTerminalReason::NodeDraining => "node_draining",
        }
    }
}

impl fmt::Display for TicketTerminalReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
#[path = "ticket.test.rs"]
mod tests;
