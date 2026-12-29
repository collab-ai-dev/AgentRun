//! Node refusals: the typed rejection codes and their phases, the node error codes, the subjects
//! a refusal names, and the refusal memory a replica keeps per node.
//!
//! Each node in the view keeps three maps, cleared whole by every inventory the view applies for
//! the node: refusals of a shape (`capacity_unavailable`, `static_infeasible`,
//! `catalog_incompatible`), `node_infeasible` refusals by subject, and `node_infeasible` refusals
//! of a workload with no subject. An entry expires [`REFUSAL_MEMORY_MS`] after it was made, and
//! applies only while the incarnation is the same, a template subject's holdings revision has
//! not advanced, a mount provider's capacity revision has not advanced, and, for
//! `capacity_unavailable`, the node's capacity revision has not advanced.

use std::collections::BTreeMap;
use std::fmt;

use agentrun_identity::InstanceId;

use crate::value::UnixMs;

/// How long a refusal is remembered.
pub const REFUSAL_MEMORY_MS: u64 = 60_000;

/// How long a node that refused a stock build at its warm ceiling comes last in the stock spread.
pub const WARM_CEILING_MS: u64 = 5_000;

/// The phase a rejection was made in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RejectionPhase {
    /// A `TryCreate`.
    DirectCreate,
    /// A wait ticket's admission.
    TicketAdmission,
    /// A `CreateWithOffer`.
    CreateWithOffer,
}

impl RejectionPhase {
    /// The phase's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            RejectionPhase::DirectCreate => "direct_create",
            RejectionPhase::TicketAdmission => "ticket_admission",
            RejectionPhase::CreateWithOffer => "create_with_offer",
        }
    }
}

impl fmt::Display for RejectionPhase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Why a node refused a create or a ticket. A refusal travels as a reply, never as a transport
/// status, so a scheduler tells it from an unknown outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RejectionCode {
    /// The node has no room now.
    CapacityUnavailable,
    /// The node is busy; retry after its advice.
    NodeBusy,
    /// The node drains.
    NodeDraining,
    /// The node can never hold the shape.
    StaticInfeasible,
    /// A lower generation than the node holds.
    StaleGeneration,
    /// The sender is not the one the node expects.
    SenderMismatch,
    /// The node's catalog gives a resource another meaning.
    CatalogIncompatible,
    /// A request no node runs.
    InvalidRequest,
    /// The offer is not the live one, or ended.
    OfferInvalidOrExpired,
    /// The same operation with other content.
    DuplicateConflict,
    /// The request names another incarnation.
    NodeIncarnationMismatch,
    /// The node cannot run the workload, or the named subject.
    NodeInfeasible,
    /// The request's deadline passed.
    RequestDeadlineExceeded,
    /// The create was cancelled.
    CreateCancelled,
    /// The node is at its warm ceiling.
    WarmCeiling,
    /// The snapshot is not ready.
    SnapshotNotReady,
    /// The node failed before admission.
    NodeFault,
    /// The disk version the create starts a disk from is not on the node.
    DiskVersionNotFound,
}

impl RejectionCode {
    /// Every code.
    pub const ALL: [RejectionCode; 18] = [
        RejectionCode::CapacityUnavailable,
        RejectionCode::NodeBusy,
        RejectionCode::NodeDraining,
        RejectionCode::StaticInfeasible,
        RejectionCode::StaleGeneration,
        RejectionCode::SenderMismatch,
        RejectionCode::CatalogIncompatible,
        RejectionCode::InvalidRequest,
        RejectionCode::OfferInvalidOrExpired,
        RejectionCode::DuplicateConflict,
        RejectionCode::NodeIncarnationMismatch,
        RejectionCode::NodeInfeasible,
        RejectionCode::RequestDeadlineExceeded,
        RejectionCode::CreateCancelled,
        RejectionCode::WarmCeiling,
        RejectionCode::SnapshotNotReady,
        RejectionCode::NodeFault,
        RejectionCode::DiskVersionNotFound,
    ];

    /// The code's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            RejectionCode::CapacityUnavailable => "capacity_unavailable",
            RejectionCode::NodeBusy => "node_busy",
            RejectionCode::NodeDraining => "node_draining",
            RejectionCode::StaticInfeasible => "static_infeasible",
            RejectionCode::StaleGeneration => "stale_generation",
            RejectionCode::SenderMismatch => "sender_mismatch",
            RejectionCode::CatalogIncompatible => "catalog_incompatible",
            RejectionCode::InvalidRequest => "invalid_request",
            RejectionCode::OfferInvalidOrExpired => "offer_invalid_or_expired",
            RejectionCode::DuplicateConflict => "duplicate_conflict",
            RejectionCode::NodeIncarnationMismatch => "node_incarnation_mismatch",
            RejectionCode::NodeInfeasible => "node_infeasible",
            RejectionCode::RequestDeadlineExceeded => "request_deadline_exceeded",
            RejectionCode::CreateCancelled => "create_cancelled",
            RejectionCode::WarmCeiling => "warm_ceiling",
            RejectionCode::SnapshotNotReady => "snapshot_not_ready",
            RejectionCode::NodeFault => "node_fault",
            RejectionCode::DiskVersionNotFound => "disk_version_not_found",
        }
    }

    /// Whether the code is legal in `phase`.
    pub const fn legal_in(self, phase: RejectionPhase) -> bool {
        use RejectionCode as C;
        use RejectionPhase as P;
        match self {
            C::CapacityUnavailable => matches!(phase, P::DirectCreate),
            C::NodeFault | C::WarmCeiling | C::SnapshotNotReady | C::CreateCancelled => {
                matches!(phase, P::DirectCreate | P::CreateWithOffer)
            }
            C::StaticInfeasible => matches!(phase, P::DirectCreate | P::TicketAdmission),
            C::OfferInvalidOrExpired => matches!(phase, P::CreateWithOffer),
            C::NodeBusy
            | C::DiskVersionNotFound
            | C::NodeDraining
            | C::CatalogIncompatible
            | C::NodeInfeasible
            | C::RequestDeadlineExceeded
            | C::SenderMismatch
            | C::StaleGeneration
            | C::DuplicateConflict
            | C::InvalidRequest
            | C::NodeIncarnationMismatch => true,
        }
    }

    /// The code as read in `phase`: a code illegal in its phase is read as `invalid_request`,
    /// which fails the create.
    pub const fn in_phase(self, phase: RejectionPhase) -> RejectionCode {
        if self.legal_in(phase) {
            self
        } else {
            RejectionCode::InvalidRequest
        }
    }

    /// Whether a refusal of this code, as read in its phase, ends the create: no other node is
    /// tried. A request that no node runs is one; so is a disk version that is not where the
    /// create was sent for it.
    pub const fn ends_create(self) -> bool {
        matches!(
            self,
            RejectionCode::InvalidRequest | RejectionCode::DiskVersionNotFound
        )
    }

    /// What the refusal memory keeps of this code, if anything.
    pub const fn remembered(self) -> Option<RememberedCode> {
        match self {
            RejectionCode::CapacityUnavailable => Some(RememberedCode::CapacityUnavailable),
            RejectionCode::StaticInfeasible => Some(RememberedCode::StaticInfeasible),
            RejectionCode::CatalogIncompatible => Some(RememberedCode::CatalogIncompatible),
            RejectionCode::NodeInfeasible => Some(RememberedCode::NodeInfeasible),
            _ => None,
        }
    }
}

impl fmt::Display for RejectionCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A node's code for a failed create; each maps to a public code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NodeErrorCode {
    /// A request no node runs.
    InvalidRequest,
    /// Not supported here.
    Unsupported,
    /// The node cannot run it.
    NodeInfeasible,
    /// No room.
    CapacityUnavailable,
    /// An artifact could not be read.
    ArtifactUnavailable,
    /// The remote process is down.
    RemoteUnavailable,
    /// The network is down.
    NetworkUnavailable,
    /// A backing failed.
    BackingFailed,
    /// The node's store failed.
    StoreFailed,
    /// The VMM failed.
    VmmFailed,
    /// The guest did not become ready.
    GuestNotReady,
    /// The start failed.
    StartFailed,
    /// The budget ran out.
    BudgetExhausted,
    /// Cancelled.
    Cancelled,
    /// A conflicting create.
    Conflict,
    /// The node cannot tell whether the sandbox exists.
    Ambiguous,
}

impl NodeErrorCode {
    /// The code's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            NodeErrorCode::InvalidRequest => "invalid_request",
            NodeErrorCode::Unsupported => "unsupported",
            NodeErrorCode::NodeInfeasible => "node_infeasible",
            NodeErrorCode::CapacityUnavailable => "capacity_unavailable",
            NodeErrorCode::ArtifactUnavailable => "artifact_unavailable",
            NodeErrorCode::RemoteUnavailable => "remote_unavailable",
            NodeErrorCode::NetworkUnavailable => "network_unavailable",
            NodeErrorCode::BackingFailed => "backing_failed",
            NodeErrorCode::StoreFailed => "store_failed",
            NodeErrorCode::VmmFailed => "vmm_failed",
            NodeErrorCode::GuestNotReady => "guest_not_ready",
            NodeErrorCode::StartFailed => "start_failed",
            NodeErrorCode::BudgetExhausted => "budget_exhausted",
            NodeErrorCode::Cancelled => "cancelled",
            NodeErrorCode::Conflict => "conflict",
            NodeErrorCode::Ambiguous => "ambiguous",
        }
    }
}

impl fmt::Display for NodeErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// What a refusal names as the cause at the node.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Subject {
    /// A template reference (`owner/name@N`).
    Template(String),
    /// A template's identity digest.
    TemplateIdentity(String),
    /// An artifact.
    Artifact(String),
    /// A durable origin.
    Origin(String),
    /// A CPU template.
    CpuTemplate(String),
    /// A restore format family.
    RestoreFormat(String),
    /// A required capability or another constraint.
    Constraint(String),
    /// A remote memory backend.
    MemoryBackend(String),
    /// A root realization.
    RootRealization(String),
    /// A live-mount provider.
    MountProvider(String),
    /// The network policies of a tenant, which a node reads of the cell.
    NetworkPolicy(String),
}

impl Subject {
    /// Whether the subject keeps a fault score of its own; an answer about another subject
    /// weighs against the node.
    pub const fn keeps_fault_score(&self) -> bool {
        matches!(
            self,
            Subject::Origin(_)
                | Subject::Template(_)
                | Subject::TemplateIdentity(_)
                | Subject::Artifact(_)
                | Subject::NetworkPolicy(_)
        )
    }

    /// Whether a start reads the subject or works through it, so that the node can be busy with
    /// it or fail over it. The others are what the node is: it has them or not.
    pub const fn is_used_by_a_start(&self) -> bool {
        self.keeps_fault_score()
            || matches!(self, Subject::MemoryBackend(_) | Subject::MountProvider(_))
    }

    /// Whether newer holdings make an answer about the subject stale.
    pub const fn follows_holdings(&self) -> bool {
        matches!(
            self,
            Subject::Template(_) | Subject::TemplateIdentity(_) | Subject::Artifact(_)
        )
    }

    /// Whether a create carries it as one of several that do for it: a node that refuses one
    /// serves none of them, and a create that any other of its kind does for may still go there.
    const fn is_alternative(&self) -> bool {
        matches!(
            self,
            Subject::MemoryBackend(_) | Subject::RootRealization(_)
        )
    }

    fn is_like(&self, other: &Subject) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

/// The codes the refusal memory keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RememberedCode {
    /// No room now: the node is not immediate for the shape until its capacity revision moves.
    CapacityUnavailable,
    /// The node can never hold the shape.
    StaticInfeasible,
    /// The node's catalog disagrees with the shape's meanings.
    CatalogIncompatible,
    /// The node cannot run the workload or a subject.
    NodeInfeasible,
}

/// A digest of a create's shape: its request, meanings and constraints.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ShapeDigest(pub [u8; 16]);

/// A digest of a create's encoded workload.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WorkloadDigest(pub [u8; 16]);

/// What a node's counters were when a refusal was made, or are now.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NodeRevisions {
    /// The node's incarnation.
    pub incarnation: InstanceId,
    /// Its capacity revision.
    pub capacity_revision: u64,
    /// Its holdings revision.
    pub holdings_revision: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Record {
    code: RememberedCode,
    at: NodeRevisions,
    made: UnixMs,
}

impl Record {
    fn is_live(&self, now: UnixMs) -> bool {
        now.since(self.made) < REFUSAL_MEMORY_MS
    }

    fn applies(
        &self,
        subject: Option<&Subject>,
        now_revisions: &NodeRevisions,
        now: UnixMs,
    ) -> bool {
        if now.since(self.made) >= REFUSAL_MEMORY_MS {
            return false;
        }
        if self.at.incarnation != now_revisions.incarnation {
            return false;
        }
        let holdings_moved = now_revisions.holdings_revision > self.at.holdings_revision;
        let capacity_moved = now_revisions.capacity_revision > self.at.capacity_revision;
        let subject_moved = match subject {
            Some(subject) if subject.follows_holdings() => holdings_moved,
            Some(Subject::MountProvider(_)) => capacity_moved,
            _ => false,
        };
        if subject_moved {
            return false;
        }
        if self.code == RememberedCode::CapacityUnavailable
            && now_revisions.capacity_revision > self.at.capacity_revision
        {
            return false;
        }
        true
    }
}

/// A refusal to remember.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Refusal {
    /// The code, as read in its phase.
    pub code: RejectionCode,
    /// The subject it names, if any.
    pub subject: Option<Subject>,
    /// The holdings revision it names; 0 when it names none.
    pub holdings_revision: u64,
}

impl Refusal {
    /// Whether [`RefusalMemory::remember`] keeps anything of it.
    pub const fn is_remembered(&self) -> bool {
        matches!(self.code, RejectionCode::WarmCeiling) || self.code.remembered().is_some()
    }
}

/// What a create carries that refusals may name.
#[derive(Clone, Copy, Debug)]
pub struct RefusalQuery<'a> {
    /// The create's shape.
    pub shape: ShapeDigest,
    /// The create's workload.
    pub workload: WorkloadDigest,
    /// Every subject the create carries.
    pub subjects: &'a [Subject],
    /// Whether the node holds the restored memory image decoded: a memory backend refusal no
    /// longer takes it out.
    pub holds_image: bool,
}

/// The refusals a replica remembers of one node.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RefusalMemory {
    shapes: BTreeMap<ShapeDigest, Record>,
    subjects: BTreeMap<Subject, Record>,
    workloads: BTreeMap<WorkloadDigest, Record>,
    /// When the node last refused a stock build at its warm ceiling: a mark that ranks and never
    /// excludes.
    warm_ceiling: Option<UnixMs>,
}

impl RefusalMemory {
    /// An empty memory.
    pub fn new() -> Self {
        RefusalMemory::default()
    }

    /// Forgets everything: every inventory the view applies for the node does this.
    pub fn clear(&mut self) {
        self.shapes.clear();
        self.subjects.clear();
        self.workloads.clear();
        self.warm_ceiling = None;
    }

    /// Whether the node refused a stock build at its warm ceiling within the last
    /// [`WARM_CEILING_MS`], and has sent no inventory since.
    pub fn at_warm_ceiling(&self, now: UnixMs) -> bool {
        self.warm_ceiling
            .is_some_and(|made| now.since(made) < WARM_CEILING_MS)
    }

    /// How many entries the memory holds.
    pub fn len(&self) -> usize {
        self.shapes.len() + self.subjects.len() + self.workloads.len()
    }

    /// Whether the memory holds nothing.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Remembers `refusal` of the create `refused`, made at `now` while the node stood at
    /// `revisions`. A code the memory does not keep changes nothing; answers whether the refusal
    /// was kept.
    pub fn remember(
        &mut self,
        refusal: &Refusal,
        refused: &RefusalQuery<'_>,
        revisions: NodeRevisions,
        now: UnixMs,
    ) -> bool {
        if refusal.code == RejectionCode::WarmCeiling {
            self.warm_ceiling = Some(now);
            return true;
        }
        let Some(code) = refusal.code.remembered() else {
            return false;
        };
        let mut at = revisions;
        if refusal.holdings_revision != 0 {
            at.holdings_revision = refusal.holdings_revision;
        }
        let record = Record {
            code,
            at,
            made: now,
        };
        match (code, &refusal.subject) {
            (RememberedCode::NodeInfeasible, Some(subject)) => {
                // The node names one of the alternatives, and serves none.
                if subject.is_alternative() {
                    let others = refused
                        .subjects
                        .iter()
                        .filter(|other| other.is_like(subject));
                    self.subjects
                        .extend(others.map(|other| (other.clone(), record)));
                }
                self.subjects.insert(subject.clone(), record);
            }
            (RememberedCode::NodeInfeasible, None) => {
                self.workloads.insert(refused.workload, record);
            }
            _ => {
                self.shapes.insert(refused.shape, record);
            }
        }
        true
    }

    /// Whether anything it holds has expired at `now`.
    pub fn has_expired(&self, now: UnixMs) -> bool {
        self.shapes
            .values()
            .chain(self.subjects.values())
            .chain(self.workloads.values())
            .any(|record| !record.is_live(now))
    }

    /// Drops what has expired at `now`.
    pub fn prune(&mut self, now: UnixMs) {
        self.shapes.retain(|_, record| record.is_live(now));
        self.subjects.retain(|_, record| record.is_live(now));
        self.workloads.retain(|_, record| record.is_live(now));
    }

    /// Whether a live refusal takes the node out for the create: a `static_infeasible` or
    /// `catalog_incompatible` of its shape, or a `node_infeasible` of its workload, of any
    /// subject it carries, or of every one of its memory backends or root realizations.
    pub fn excludes(
        &self,
        query: &RefusalQuery<'_>,
        revisions: &NodeRevisions,
        now: UnixMs,
    ) -> bool {
        if let Some(record) = self.shapes.get(&query.shape)
            && matches!(
                record.code,
                RememberedCode::StaticInfeasible | RememberedCode::CatalogIncompatible
            )
            && record.applies(None, revisions, now)
        {
            return true;
        }
        if let Some(record) = self.workloads.get(&query.workload)
            && record.applies(None, revisions, now)
        {
            return true;
        }
        if self.subjects.is_empty() {
            return false;
        }
        let refused = |subject: &Subject| {
            self.subjects
                .get(subject)
                .is_some_and(|record| record.applies(Some(subject), revisions, now))
        };
        query.subjects.iter().any(|subject| {
            if query.holds_image && matches!(subject, Subject::MemoryBackend(_)) {
                return false;
            }
            refused(subject)
                && (!subject.is_alternative()
                    || query
                        .subjects
                        .iter()
                        .filter(|other| other.is_like(subject))
                        .all(refused))
        })
    }

    /// Whether a live `capacity_unavailable` of the shape makes the node not immediate. The node
    /// stays feasible and a ticket candidate.
    pub fn capacity_refused(
        &self,
        shape: ShapeDigest,
        revisions: &NodeRevisions,
        now: UnixMs,
    ) -> bool {
        self.shapes.get(&shape).is_some_and(|record| {
            record.code == RememberedCode::CapacityUnavailable
                && record.applies(None, revisions, now)
        })
    }
}

#[cfg(test)]
#[path = "refusal.test.rs"]
mod tests;
