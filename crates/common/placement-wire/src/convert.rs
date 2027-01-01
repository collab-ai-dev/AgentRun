//! Checked conversions between the placement protocol's messages and scheduling values.
//!
//! Every value that crosses the wire is checked on the way in: identities parse, names are
//! sorted and unique, enums name a known value, and a rejection code illegal in its phase is
//! read as `invalid_request`.

use agentrun_fact_wire::convert::{
    memory_backend_name, root_realization_name, wire_memory_backend, wire_resource_vector,
    wire_root_realization,
};
use agentrun_fact_wire::limits;
use agentrun_fact_wire::node::v1 as facts;
use agentrun_identity::{
    ArtifactId, InstanceId, NodeId, OfferId, OperationId, SandboxId, TemplateVersion, TenantId,
};
use agentrun_scheduling::{
    AdmissionGeneration, FailureClass, MountDemand, NodeErrorCode, NodeKey, PlacementConstraints,
    RejectionCode, RejectionPhase, ResourceMeaning, ResourceName, RestoreFormat, Subject,
    TicketTerminalReason, VirtRequirement, WaitTicket,
};
use snafu::ResultExt;

use crate::error::{FactsSnafu, IdentitySnafu, Result, SchedulingSnafu, malformed};
use crate::placement::v1 as wire;

/// The largest record a ready answer carries. It repeats what its create named of the sandbox: at
/// most 16 KiB of labels, its mounts and its network.
pub const RECORD_BYTES_MAX: usize = 128 << 10;

/// A resource meaning from the wire.
pub fn meaning(wire: &wire::ResourceMeaning) -> Result<ResourceMeaning> {
    let Ok(digest) = <[u8; 32]>::try_from(wire.descriptor_digest.as_slice()) else {
        return malformed(
            "resource meaning",
            "a descriptor digest that is not 32 bytes",
        );
    };
    Ok(ResourceMeaning {
        name: ResourceName::parse(&wire.name).context(SchedulingSnafu)?,
        descriptor_digest: digest,
    })
}

/// A resource meaning for the wire.
pub fn wire_meaning(meaning: &ResourceMeaning) -> wire::ResourceMeaning {
    wire::ResourceMeaning {
        name: meaning.name.as_str().to_owned(),
        descriptor_digest: meaning.descriptor_digest.to_vec(),
    }
}

fn optional(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

fn parse_virt(text: &str) -> Result<VirtRequirement> {
    match text {
        "" | "any" => Ok(VirtRequirement::Any),
        "hardware" => Ok(VirtRequirement::Hardware),
        "pvm" => Ok(VirtRequirement::Pvm),
        _ => malformed("placement constraints", "an unknown virt"),
    }
}

fn parse_artifact(text: &str, what: &'static str) -> Result<Option<ArtifactId>> {
    if text.is_empty() {
        return Ok(None);
    }
    ArtifactId::parse(text)
        .map(Some)
        .context(IdentitySnafu { what })
}

/// Placement constraints from the wire, normalized.
pub fn constraints(wire: Option<&wire::PlacementConstraints>) -> Result<PlacementConstraints> {
    let Some(wire) = wire else {
        return Ok(PlacementConstraints::default());
    };
    if wire.required_capabilities.len() > limits::CAPABILITIES
        || wire.mounts.len() > limits::MOUNT_PROVIDERS
    {
        return malformed("placement constraints", "more than a create may ask for");
    }
    let pinned_node = if wire.pinned_node_id.is_empty() {
        None
    } else {
        Some(NodeId::parse(&wire.pinned_node_id).context(IdentitySnafu {
            what: "pinned node",
        })?)
    };
    let template = if wire.template.is_empty() {
        None
    } else {
        Some(TemplateVersion::parse(&wire.template).context(IdentitySnafu { what: "template" })?)
    };
    let agent_wire_major = if wire.agent_wire_major.is_empty() {
        None
    } else {
        match wire.agent_wire_major.parse::<u32>() {
            Ok(major) => Some(major),
            Err(_) => {
                return malformed(
                    "placement constraints",
                    "an agent wire major that is not a number",
                );
            }
        }
    };
    let constraints = PlacementConstraints {
        required_capabilities: wire.required_capabilities.clone(),
        pinned_node,
        cpu_template: optional(&wire.cpu_template),
        restore_format: wire.restore_format.as_ref().and_then(|format| {
            optional(&format.family).map(|family| RestoreFormat {
                family,
                revision: format.revision,
            })
        }),
        template,
        origin: optional(&wire.origin),
        memory_backends: wire
            .memory_backends
            .iter()
            .map(|value| memory_backend_name(*value).map(str::to_owned))
            .collect::<agentrun_fact_wire::Result<_>>()
            .context(FactsSnafu)?,
        root_realizations: wire
            .root_realizations
            .iter()
            .map(|value| root_realization_name(*value).map(str::to_owned))
            .collect::<agentrun_fact_wire::Result<_>>()
            .context(FactsSnafu)?,
        memory_image: parse_artifact(&wire.memory_image, "memory image")?,
        agent_wire_major,
        virt: parse_virt(&wire.virt)?,
        mounts: wire
            .mounts
            .iter()
            .map(|mount| MountDemand {
                provider: mount.provider.clone(),
                count: mount.count,
            })
            .collect(),
        registered_template: parse_artifact(&wire.registered_template, "registered template")?,
        memory_base: parse_artifact(&wire.memory_base, "memory base")?,
    };
    constraints.normalize().context(SchedulingSnafu)
}

/// Placement constraints for the wire. A restore format names its family and the revision a
/// node must read at least.
pub fn wire_constraints(constraints: &PlacementConstraints) -> Result<wire::PlacementConstraints> {
    Ok(wire::PlacementConstraints {
        required_capabilities: constraints.required_capabilities.clone(),
        pinned_node_id: constraints
            .pinned_node
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default(),
        cpu_template: constraints.cpu_template.clone().unwrap_or_default(),
        restore_format: constraints
            .restore_format
            .as_ref()
            .map(|format| facts::RestoreFormat {
                family: format.family.clone(),
                revision: format.revision,
            }),
        template: constraints
            .template
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default(),
        origin: constraints.origin.clone().unwrap_or_default(),
        memory_backends: constraints
            .memory_backends
            .iter()
            .map(|name| wire_memory_backend(name))
            .collect::<agentrun_fact_wire::Result<_>>()
            .context(FactsSnafu)?,
        root_realizations: constraints
            .root_realizations
            .iter()
            .map(|name| wire_root_realization(name))
            .collect::<agentrun_fact_wire::Result<_>>()
            .context(FactsSnafu)?,
        memory_image: constraints
            .memory_image
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default(),
        agent_wire_major: constraints
            .agent_wire_major
            .map(|major| major.to_string())
            .unwrap_or_default(),
        virt: constraints.virt.as_str().to_owned(),
        mounts: constraints
            .mounts
            .iter()
            .map(|mount| wire::MountDemand {
                provider: mount.provider.clone(),
                count: mount.count,
            })
            .collect(),
        registered_template: constraints
            .registered_template
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default(),
        memory_base: constraints
            .memory_base
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default(),
    })
}

/// A wait ticket for the wire.
pub fn wire_ticket(ticket: &WaitTicket) -> Result<wire::WaitTicket> {
    let parts = ticket.parts();
    Ok(wire::WaitTicket {
        ticket_id: parts.ticket_id.to_string(),
        operation_id: parts.operation.to_string(),
        node_id: parts.node.node_id.to_string(),
        instance_uid: parts.node.incarnation.to_string(),
        scheduler_instance_id: parts.scheduler.to_string(),
        resource_request: Some(wire_resource_vector(&parts.request)),
        meanings: parts.meanings.iter().map(wire_meaning).collect(),
        constraints: Some(wire_constraints(&parts.constraints)?),
        warm_key: parts
            .warm_key
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_default(),
        generation: parts.generation.get(),
        not_after_unix_ms: parts.not_after.0,
        domain_id: parts.domain.to_string(),
        tenant_id: parts.tenant.to_string(),
        arrival_unix_ms: parts.arrival.0,
    })
}

/// The wait of a busy answer that advises none: the node is not asked again in the same round.
const UNSTATED_RETRY_MS: u64 = 100;

/// What a refusal said against itself and is read without. The refusal itself is still true.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Repair {
    /// Busy, with no wait: read with one of 100 ms.
    BusyWithoutWait,
    /// A wait beside a code that is not busy.
    WaitOfAnotherCode,
    /// Busy with, or failing over, something the node is and no start works through.
    FixedSubject,
}

/// A node's typed refusal. Only a busy one advises a wait, and always one above zero; a busy one
/// and a fault name nothing but what a start works through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeRejection {
    code: RejectionCode,
    phase: RejectionPhase,
    detail: String,
    subject: Option<Subject>,
    holdings_revision: u64,
    retry_after_ms: u64,
    repairs: Vec<Repair>,
}

impl NodeRejection {
    /// A refusal with `code` in `phase`; `detail` is for logs only. One of busy advises the wait
    /// of an answer that states none: see [`NodeRejection::advising`].
    pub fn new(code: RejectionCode, phase: RejectionPhase, detail: impl Into<String>) -> Self {
        NodeRejection {
            code,
            phase,
            detail: detail.into(),
            subject: None,
            holdings_revision: 0,
            retry_after_ms: if code == RejectionCode::NodeBusy {
                UNSTATED_RETRY_MS
            } else {
                0
            },
            repairs: Vec::new(),
        }
    }

    /// The refusal, of a node whose holdings stood at `revision`.
    #[must_use]
    pub fn at_holdings(mut self, revision: u64) -> Self {
        self.holdings_revision = revision;
        self
    }

    /// The refusal, advising `wait_ms`, where it is busy.
    #[must_use]
    pub fn advising(mut self, wait_ms: u64) -> Self {
        match (self.code, wait_ms) {
            (RejectionCode::NodeBusy, 0) => self.repairs.push(Repair::BusyWithoutWait),
            (RejectionCode::NodeBusy, _) => self.retry_after_ms = wait_ms,
            (_, 0) => {}
            _ => self.repairs.push(Repair::WaitOfAnotherCode),
        }
        self
    }

    /// The refusal, naming `subject`, where one of its code may.
    #[must_use]
    pub fn naming(mut self, subject: Subject) -> Self {
        let of_a_start = matches!(
            self.code,
            RejectionCode::NodeBusy | RejectionCode::NodeFault
        );
        if of_a_start && !subject.is_used_by_a_start() {
            self.repairs.push(Repair::FixedSubject);
        } else {
            self.subject = Some(subject);
        }
        self
    }

    /// The code, as read in its phase.
    pub fn code(&self) -> RejectionCode {
        self.code
    }

    /// The phase.
    pub fn phase(&self) -> RejectionPhase {
        self.phase
    }

    /// For logs only.
    pub fn detail(&self) -> &str {
        &self.detail
    }

    /// The subject it names.
    pub fn subject(&self) -> Option<&Subject> {
        self.subject.as_ref()
    }

    /// The holdings revision it names.
    pub fn holdings_revision(&self) -> u64 {
        self.holdings_revision
    }

    /// The advised wait of a busy answer; 0 for any other.
    pub fn retry_after_ms(&self) -> u64 {
        self.retry_after_ms
    }

    /// What it was read without.
    pub fn repairs(&self) -> &[Repair] {
        &self.repairs
    }
}

fn rejection_code(value: i32) -> Option<RejectionCode> {
    use wire::RejectionCode as W;
    Some(match W::try_from(value).ok()? {
        W::Unspecified => return None,
        W::CapacityUnavailable => RejectionCode::CapacityUnavailable,
        W::NodeBusy => RejectionCode::NodeBusy,
        W::NodeDraining => RejectionCode::NodeDraining,
        W::StaticInfeasible => RejectionCode::StaticInfeasible,
        W::StaleGeneration => RejectionCode::StaleGeneration,
        W::SenderMismatch => RejectionCode::SenderMismatch,
        W::CatalogIncompatible => RejectionCode::CatalogIncompatible,
        W::InvalidRequest => RejectionCode::InvalidRequest,
        W::OfferInvalidOrExpired => RejectionCode::OfferInvalidOrExpired,
        W::DuplicateConflict => RejectionCode::DuplicateConflict,
        W::NodeIncarnationMismatch => RejectionCode::NodeIncarnationMismatch,
        W::NodeInfeasible => RejectionCode::NodeInfeasible,
        W::RequestDeadlineExceeded => RejectionCode::RequestDeadlineExceeded,
        W::CreateCancelled => RejectionCode::CreateCancelled,
        W::WarmCeiling => RejectionCode::WarmCeiling,
        W::SnapshotNotReady => RejectionCode::SnapshotNotReady,
        W::NodeFault => RejectionCode::NodeFault,
        W::DiskVersionNotFound => RejectionCode::DiskVersionNotFound,
    })
}

/// The wire value of a rejection code.
pub fn wire_rejection_code(code: RejectionCode) -> i32 {
    use wire::RejectionCode as W;
    (match code {
        RejectionCode::CapacityUnavailable => W::CapacityUnavailable,
        RejectionCode::NodeBusy => W::NodeBusy,
        RejectionCode::NodeDraining => W::NodeDraining,
        RejectionCode::StaticInfeasible => W::StaticInfeasible,
        RejectionCode::StaleGeneration => W::StaleGeneration,
        RejectionCode::SenderMismatch => W::SenderMismatch,
        RejectionCode::CatalogIncompatible => W::CatalogIncompatible,
        RejectionCode::InvalidRequest => W::InvalidRequest,
        RejectionCode::OfferInvalidOrExpired => W::OfferInvalidOrExpired,
        RejectionCode::DuplicateConflict => W::DuplicateConflict,
        RejectionCode::NodeIncarnationMismatch => W::NodeIncarnationMismatch,
        RejectionCode::NodeInfeasible => W::NodeInfeasible,
        RejectionCode::RequestDeadlineExceeded => W::RequestDeadlineExceeded,
        RejectionCode::CreateCancelled => W::CreateCancelled,
        RejectionCode::WarmCeiling => W::WarmCeiling,
        RejectionCode::SnapshotNotReady => W::SnapshotNotReady,
        RejectionCode::NodeFault => W::NodeFault,
        RejectionCode::DiskVersionNotFound => W::DiskVersionNotFound,
    }) as i32
}

/// The wire value of a phase.
pub fn wire_phase(phase: RejectionPhase) -> i32 {
    (match phase {
        RejectionPhase::DirectCreate => wire::RejectionPhase::DirectCreate,
        RejectionPhase::TicketAdmission => wire::RejectionPhase::TicketAdmission,
        RejectionPhase::CreateWithOffer => wire::RejectionPhase::CreateWithOffer,
    }) as i32
}

fn subject(wire: Option<&wire::RejectionSubject>) -> Option<Subject> {
    use wire::rejection_subject::Kind;
    let kind = wire?.kind.as_ref()?;
    Some(match kind {
        Kind::Template(text) => Subject::Template(text.clone()),
        Kind::TemplateIdentity(text) => Subject::TemplateIdentity(text.clone()),
        Kind::Artifact(text) => Subject::Artifact(text.clone()),
        Kind::Origin(text) => Subject::Origin(text.clone()),
        Kind::CpuTemplate(text) => Subject::CpuTemplate(text.clone()),
        Kind::RestoreFormat(text) => Subject::RestoreFormat(text.clone()),
        Kind::Constraint(text) => Subject::Constraint(text.clone()),
        Kind::MemoryBackend(text) => Subject::MemoryBackend(text.clone()),
        Kind::RootRealization(text) => Subject::RootRealization(text.clone()),
        Kind::MountProvider(text) => Subject::MountProvider(text.clone()),
        Kind::NetworkPolicy(text) => Subject::NetworkPolicy(text.clone()),
    })
}

/// A rejection as read where it arrived: in `phase`. A code that is unknown, unspecified, or
/// illegal in its phase is read as `invalid_request`, and its detail then names the code it was;
/// a rejection that names another phase than the one it arrived in is read in the phase it
/// arrived in. What contradicts the code is left out and named in the refusal's repairs.
pub fn rejection(wire: &wire::Rejection, phase: RejectionPhase) -> NodeRejection {
    let (code, detail) = match rejection_code(wire.code) {
        Some(code) if code.legal_in(phase) => (code, wire.detail.clone()),
        Some(code) => (
            RejectionCode::InvalidRequest,
            format!("{code} is not legal in {phase}: {}", wire.detail),
        ),
        None => (
            RejectionCode::InvalidRequest,
            format!("an unknown code {}: {}", wire.code, wire.detail),
        ),
    };
    let refusal = NodeRejection::new(code, phase, detail)
        .at_holdings(wire.holdings_revision)
        .advising(wire.retry_after_ms);
    match subject(wire.subject.as_ref()) {
        Some(subject) => refusal.naming(subject),
        None => refusal,
    }
}

/// A node's sandbox, accepted for a create.
#[derive(Clone, PartialEq, Eq)]
pub struct Accepted {
    /// The node's operation.
    pub node_operation: String,
    /// The capacity revision the commit reached.
    pub capacity_revision: u64,
    /// The sandbox.
    pub sandbox: SandboxId,
    /// The node's sandbox record as JSON; present when ready.
    pub record: Vec<u8>,
}

/// The record holds what the tenant wrote, its labels among it: only its length is printed.
impl std::fmt::Debug for Accepted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Accepted")
            .field("node_operation", &self.node_operation)
            .field("capacity_revision", &self.capacity_revision)
            .field("sandbox", &self.sandbox)
            .field("record_bytes", &self.record.len())
            .finish()
    }
}

/// A node's answer to a create.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeReply {
    /// The node took the create; a `create_settled` push ends it.
    Creating(Accepted),
    /// The sandbox is ready.
    Ready(Accepted),
    /// A definitive refusal.
    Rejected(NodeRejection),
    /// The node cannot say yet.
    Indeterminate,
    /// The create failed after admission.
    Failed {
        /// The failure's class.
        class: FailureClass,
        /// The node's code.
        code: NodeErrorCode,
        /// For logs only.
        detail: String,
        /// What the sandbox's own guest said, for the caller; empty where it said nothing.
        told: String,
        /// The idle sandbox a failed take had picked, which no other take gets.
        stock: Option<LostStock>,
    },
    /// A take found no idle stock.
    NoWarm {
        /// Idle stock exists, but a probe holds all of it.
        stock_held: bool,
    },
}

/// The idle sandbox that a take picked and failed with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LostStock {
    /// The sandbox.
    pub sandbox: SandboxId,
    /// Its end is proven. One that may still run holds its node's memory.
    pub ended: bool,
}

/// The lost stock a node names. A name that does not parse is none: the failure stands without
/// it, and the next count of the tenant's sandboxes finds what it cost.
fn lost_stock(wire: &wire::LostStock) -> Option<LostStock> {
    Some(LostStock {
        sandbox: SandboxId::parse(&wire.sandbox_id).ok()?,
        ended: wire.ended,
    })
}

fn failure_class(value: i32) -> FailureClass {
    use wire::FailureClass as W;
    match W::try_from(value) {
        Ok(W::Refused) => FailureClass::Refused,
        Ok(W::HostFault) => FailureClass::HostFault,
        Ok(W::GuestFault) => FailureClass::GuestFault,
        Ok(W::Invalid) => FailureClass::Invalid,
        // A class this end does not know may hide a sandbox: never place it twice.
        Ok(W::Ambiguous | W::Unspecified) | Err(_) => FailureClass::Ambiguous,
    }
}

fn node_error_code(value: i32) -> NodeErrorCode {
    use wire::NodeErrorCode as W;
    match W::try_from(value) {
        Ok(W::InvalidRequest) => NodeErrorCode::InvalidRequest,
        Ok(W::Unsupported) => NodeErrorCode::Unsupported,
        Ok(W::NodeInfeasible) => NodeErrorCode::NodeInfeasible,
        Ok(W::CapacityUnavailable) => NodeErrorCode::CapacityUnavailable,
        Ok(W::ArtifactUnavailable) => NodeErrorCode::ArtifactUnavailable,
        Ok(W::RemoteUnavailable) => NodeErrorCode::RemoteUnavailable,
        Ok(W::NetworkUnavailable) => NodeErrorCode::NetworkUnavailable,
        Ok(W::BackingFailed) => NodeErrorCode::BackingFailed,
        Ok(W::StoreFailed) => NodeErrorCode::StoreFailed,
        Ok(W::VmmFailed) => NodeErrorCode::VmmFailed,
        Ok(W::GuestNotReady) => NodeErrorCode::GuestNotReady,
        Ok(W::StartFailed) => NodeErrorCode::StartFailed,
        Ok(W::BudgetExhausted) => NodeErrorCode::BudgetExhausted,
        Ok(W::Cancelled) => NodeErrorCode::Cancelled,
        Ok(W::Conflict) => NodeErrorCode::Conflict,
        Ok(W::Ambiguous | W::Unspecified) | Err(_) => NodeErrorCode::Ambiguous,
    }
}

fn accepted(wire: &wire::CreateAccepted, ready: bool) -> Result<Accepted> {
    let sandbox = SandboxId::parse(&wire.sandbox_id).context(IdentitySnafu { what: "sandbox" })?;
    if ready && (wire.record.is_empty() || wire.record.len() > RECORD_BYTES_MAX) {
        return malformed("ready reply", "a record that is not 1 byte to 128 KiB");
    }
    Ok(Accepted {
        node_operation: wire.node_operation_id.clone(),
        capacity_revision: wire.capacity_revision,
        sandbox,
        record: wire.record.clone(),
    })
}

/// A node's answer to a create of `operation`, read in `phase`.
pub fn reply(
    wire: &wire::CreateReply,
    operation: OperationId,
    phase: RejectionPhase,
) -> Result<NodeReply> {
    use wire::create_reply::Outcome;
    let named = OperationId::parse(&wire.operation_id).context(IdentitySnafu {
        what: "reply operation",
    })?;
    if named != operation {
        return malformed("create reply", "it names another operation");
    }
    let Some(outcome) = wire.outcome.as_ref() else {
        return malformed("create reply", "no outcome");
    };
    Ok(match outcome {
        Outcome::Creating(accept) => NodeReply::Creating(accepted(accept, false)?),
        Outcome::Ready(accept) => NodeReply::Ready(accepted(accept, true)?),
        Outcome::Rejected(refusal) => NodeReply::Rejected(rejection(refusal, phase)),
        Outcome::Indeterminate(_) => NodeReply::Indeterminate,
        Outcome::Failed(failed) => NodeReply::Failed {
            class: failure_class(failed.class),
            code: node_error_code(failed.code),
            detail: failed.detail.clone(),
            told: agentrun_error::bounded(&failed.public_detail, agentrun_error::PUBLIC_DETAIL_MAX)
                .to_owned(),
            stock: failed.lost_stock.as_ref().and_then(lost_stock),
        },
        Outcome::NoWarm(no_warm) => NodeReply::NoWarm {
            stock_held: no_warm.stock_held,
        },
    })
}

/// The operation a create reply names.
pub fn reply_operation(wire: &wire::CreateReply) -> Result<OperationId> {
    OperationId::parse(&wire.operation_id).context(IdentitySnafu {
        what: "reply operation",
    })
}

/// A ready offer: room a node holds for an operation until it is redeemed, declined or expired.
#[derive(Clone, Debug, PartialEq)]
pub struct Offer {
    /// The offer.
    pub offer_id: OfferId,
    /// Its fence.
    pub fence: u64,
    /// The operation.
    pub operation: OperationId,
    /// The node and incarnation that made it.
    pub node: NodeKey,
    /// The generation of the ticket it answers.
    pub generation: AdmissionGeneration,
    /// Its time left, in milliseconds, when it was sent.
    pub remaining_ttl_ms: u64,
    /// The warm sandbox of an offer of warm stock.
    pub warm_sandbox: Option<SandboxId>,
    /// The offer as the node sent it: a redeem names it exactly.
    pub wire: wire::ReadyOffer,
}

/// A ready offer from the wire.
pub fn offer(wire: &wire::ReadyOffer) -> Result<Offer> {
    let node = NodeKey::new(
        NodeId::parse(&wire.node_id).context(IdentitySnafu { what: "offer node" })?,
        InstanceId::parse(&wire.instance_uid).context(IdentitySnafu {
            what: "offer incarnation",
        })?,
    );
    if wire.resource_digest.len() != 32 {
        return malformed("ready offer", "a resource digest that is not 32 bytes");
    }
    let warm_sandbox = if wire.warm_sandbox_id.is_empty() {
        None
    } else {
        Some(
            SandboxId::parse(&wire.warm_sandbox_id).context(IdentitySnafu {
                what: "offered warm sandbox",
            })?,
        )
    };
    Ok(Offer {
        offer_id: OfferId::parse(&wire.offer_id).context(IdentitySnafu { what: "offer" })?,
        fence: wire.offer_fence,
        operation: OperationId::parse(&wire.operation_id).context(IdentitySnafu {
            what: "offer operation",
        })?,
        node,
        generation: AdmissionGeneration::new(wire.generation).context(SchedulingSnafu)?,
        remaining_ttl_ms: wire.remaining_ttl_ms,
        warm_sandbox,
        wire: wire.clone(),
    })
}

/// Why a node ended a ticket.
pub fn ticket_terminal_reason(value: i32) -> Result<TicketTerminalReason> {
    use wire::TicketTerminalReason as W;
    match W::try_from(value) {
        Ok(W::Cancelled) => Ok(TicketTerminalReason::Cancelled),
        Ok(W::TicketExpired) => Ok(TicketTerminalReason::TicketExpired),
        Ok(W::GenerationSuperseded) => Ok(TicketTerminalReason::GenerationSuperseded),
        Ok(W::NodeDraining) => Ok(TicketTerminalReason::NodeDraining),
        _ => malformed("ticket terminated", "an unknown reason"),
    }
}

/// A tenant from the wire.
pub fn tenant(text: &str) -> Result<TenantId> {
    TenantId::parse(text).context(IdentitySnafu { what: "tenant" })
}

#[cfg(test)]
#[path = "convert.test.rs"]
mod tests;
