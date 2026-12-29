//! Typed refusals: the closed codes a node answers a create with, the phases where each is
//! legal, what a scheduler remembers of each, and the one function that classes an error met
//! before admission.
//!
//! A refusal travels as a reply, never as a transport status, so a scheduler can tell a refusal
//! from an unknown outcome.

use std::fmt;

/// A refusal's closed code. Its text is the code's spelling on the placement channel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RefusalCode {
    /// No room: the ledger, host memory, the restore gate or a full data filesystem.
    CapacityUnavailable,
    /// The node cannot take the create now; the refusal carries a retry after.
    NodeBusy,
    /// The node failed before admission.
    NodeFault,
    /// Warm stock would pass the warm ceiling.
    WarmCeiling,
    /// The admission fence is closed.
    NodeDraining,
    /// The shape can never fit this node.
    StaticInfeasible,
    /// The node's resource catalog gives a resource another meaning.
    CatalogIncompatible,
    /// A constraint or the launch plan refuses the create here.
    NodeInfeasible,
    /// The snapshot the create restores is not ready.
    SnapshotNotReady,
    /// The create was cancelled.
    CreateCancelled,
    /// The create's deadline passed.
    RequestDeadlineExceeded,
    /// The sender is not the scheduler the node attached.
    SenderMismatch,
    /// The create's generation is older than the node's.
    StaleGeneration,
    /// The operation is known with another request.
    DuplicateConflict,
    /// The request is malformed, or a code was illegal in its phase.
    InvalidRequest,
    /// The create names another incarnation of the node.
    NodeIncarnationMismatch,
    /// The offer the create redeems is unknown or expired.
    OfferInvalidOrExpired,
    /// The disk version the create starts a disk from is not on this node.
    DiskVersionNotFound,
}

/// The phase a refusal answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RefusalPhase {
    /// A direct create (`TryCreate`).
    DirectCreate,
    /// A wait ticket.
    TicketAdmission,
    /// A create that redeems a ready offer.
    CreateWithOffer,
}

impl From<agentrun_scheduling::RejectionCode> for RefusalCode {
    fn from(code: agentrun_scheduling::RejectionCode) -> Self {
        use agentrun_scheduling::RejectionCode as C;
        match code {
            C::CapacityUnavailable => RefusalCode::CapacityUnavailable,
            C::NodeBusy => RefusalCode::NodeBusy,
            C::NodeDraining => RefusalCode::NodeDraining,
            C::StaticInfeasible => RefusalCode::StaticInfeasible,
            C::StaleGeneration => RefusalCode::StaleGeneration,
            C::SenderMismatch => RefusalCode::SenderMismatch,
            C::CatalogIncompatible => RefusalCode::CatalogIncompatible,
            C::InvalidRequest => RefusalCode::InvalidRequest,
            C::OfferInvalidOrExpired => RefusalCode::OfferInvalidOrExpired,
            C::DuplicateConflict => RefusalCode::DuplicateConflict,
            C::NodeIncarnationMismatch => RefusalCode::NodeIncarnationMismatch,
            C::NodeInfeasible => RefusalCode::NodeInfeasible,
            C::RequestDeadlineExceeded => RefusalCode::RequestDeadlineExceeded,
            C::CreateCancelled => RefusalCode::CreateCancelled,
            C::WarmCeiling => RefusalCode::WarmCeiling,
            C::SnapshotNotReady => RefusalCode::SnapshotNotReady,
            C::NodeFault => RefusalCode::NodeFault,
            C::DiskVersionNotFound => RefusalCode::DiskVersionNotFound,
        }
    }
}

impl RefusalPhase {
    /// Every phase.
    pub const ALL: [RefusalPhase; 3] = [
        RefusalPhase::DirectCreate,
        RefusalPhase::TicketAdmission,
        RefusalPhase::CreateWithOffer,
    ];

    /// The phase's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            RefusalPhase::DirectCreate => "direct_create",
            RefusalPhase::TicketAdmission => "ticket_admission",
            RefusalPhase::CreateWithOffer => "create_with_offer",
        }
    }
}

/// What a scheduler remembers of a refusal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SchedulerMemory {
    /// The shape, until the node's capacity revision advances.
    ShapeUntilCapacityRevision,
    /// A busy answer in the node's fault score, or the named origin's, template's or artifact's.
    BusyScore,
    /// A fault in the same scores.
    FaultScore,
    /// The shape, for the node's inventory.
    ShapeForInventory,
    /// The named subject, or the workload when the refusal names none.
    SubjectOrWorkload,
    /// Nothing.
    Nothing,
}

/// The longest a scheduler keeps shape and subject memory, in milliseconds.
pub const SCHEDULER_MEMORY_MAX_MS: u64 = 60_000;

/// How long past `not_after` a refusal that keeps a commit record keeps it, in milliseconds.
pub const COMMIT_REPLAY_TTL_MS: u64 = 15 * 60 * 1_000;

impl RefusalCode {
    /// Every code.
    pub const ALL: [RefusalCode; 18] = [
        RefusalCode::CapacityUnavailable,
        RefusalCode::NodeBusy,
        RefusalCode::NodeFault,
        RefusalCode::WarmCeiling,
        RefusalCode::NodeDraining,
        RefusalCode::StaticInfeasible,
        RefusalCode::CatalogIncompatible,
        RefusalCode::NodeInfeasible,
        RefusalCode::SnapshotNotReady,
        RefusalCode::CreateCancelled,
        RefusalCode::RequestDeadlineExceeded,
        RefusalCode::SenderMismatch,
        RefusalCode::StaleGeneration,
        RefusalCode::DuplicateConflict,
        RefusalCode::InvalidRequest,
        RefusalCode::NodeIncarnationMismatch,
        RefusalCode::OfferInvalidOrExpired,
        RefusalCode::DiskVersionNotFound,
    ];

    /// The code's text.
    pub const fn as_str(self) -> &'static str {
        match self {
            RefusalCode::CapacityUnavailable => "capacity_unavailable",
            RefusalCode::NodeBusy => "node_busy",
            RefusalCode::NodeFault => "node_fault",
            RefusalCode::WarmCeiling => "warm_ceiling",
            RefusalCode::NodeDraining => "node_draining",
            RefusalCode::StaticInfeasible => "static_infeasible",
            RefusalCode::CatalogIncompatible => "catalog_incompatible",
            RefusalCode::NodeInfeasible => "node_infeasible",
            RefusalCode::SnapshotNotReady => "snapshot_not_ready",
            RefusalCode::CreateCancelled => "create_cancelled",
            RefusalCode::RequestDeadlineExceeded => "request_deadline_exceeded",
            RefusalCode::SenderMismatch => "sender_mismatch",
            RefusalCode::StaleGeneration => "stale_generation",
            RefusalCode::DuplicateConflict => "duplicate_conflict",
            RefusalCode::InvalidRequest => "invalid_request",
            RefusalCode::NodeIncarnationMismatch => "node_incarnation_mismatch",
            RefusalCode::OfferInvalidOrExpired => "offer_invalid_or_expired",
            RefusalCode::DiskVersionNotFound => "disk_version_not_found",
        }
    }

    /// The code a text names.
    pub fn parse(text: &str) -> Option<Self> {
        RefusalCode::ALL
            .into_iter()
            .find(|code| code.as_str() == text)
    }

    /// Whether the node may answer this code in `phase`.
    pub const fn is_legal_in(self, phase: RefusalPhase) -> bool {
        use RefusalPhase::{CreateWithOffer, DirectCreate, TicketAdmission};
        match self {
            RefusalCode::CapacityUnavailable => matches!(phase, DirectCreate),
            RefusalCode::NodeFault
            | RefusalCode::WarmCeiling
            | RefusalCode::SnapshotNotReady
            | RefusalCode::CreateCancelled => matches!(phase, DirectCreate | CreateWithOffer),
            RefusalCode::StaticInfeasible => matches!(phase, DirectCreate | TicketAdmission),
            RefusalCode::OfferInvalidOrExpired => matches!(phase, CreateWithOffer),
            RefusalCode::NodeBusy
            | RefusalCode::DiskVersionNotFound
            | RefusalCode::NodeDraining
            | RefusalCode::CatalogIncompatible
            | RefusalCode::NodeInfeasible
            | RefusalCode::RequestDeadlineExceeded
            | RefusalCode::SenderMismatch
            | RefusalCode::StaleGeneration
            | RefusalCode::DuplicateConflict
            | RefusalCode::InvalidRequest
            | RefusalCode::NodeIncarnationMismatch => true,
        }
    }

    /// What a scheduler remembers of this code.
    pub const fn scheduler_memory(self) -> SchedulerMemory {
        match self {
            RefusalCode::CapacityUnavailable => SchedulerMemory::ShapeUntilCapacityRevision,
            RefusalCode::NodeBusy => SchedulerMemory::BusyScore,
            RefusalCode::NodeFault => SchedulerMemory::FaultScore,
            RefusalCode::StaticInfeasible | RefusalCode::CatalogIncompatible => {
                SchedulerMemory::ShapeForInventory
            }
            RefusalCode::NodeInfeasible => SchedulerMemory::SubjectOrWorkload,
            RefusalCode::WarmCeiling
            | RefusalCode::NodeDraining
            | RefusalCode::SnapshotNotReady
            | RefusalCode::CreateCancelled
            | RefusalCode::RequestDeadlineExceeded
            | RefusalCode::SenderMismatch
            | RefusalCode::StaleGeneration
            | RefusalCode::DuplicateConflict
            | RefusalCode::InvalidRequest
            | RefusalCode::NodeIncarnationMismatch
            | RefusalCode::OfferInvalidOrExpired
            | RefusalCode::DiskVersionNotFound => SchedulerMemory::Nothing,
        }
    }

    /// Whether a refusal of this code from the runtime adapter or the catalog check is kept as a
    /// commit record, so that a replay sees the same answer. Capacity, busy and warm-ceiling
    /// refusals keep none: a later delivery is judged again.
    pub const fn keeps_commit_record(self) -> bool {
        !matches!(
            self,
            RefusalCode::CapacityUnavailable | RefusalCode::NodeBusy | RefusalCode::WarmCeiling
        )
    }

    /// Whether the same create may succeed later on this node.
    pub const fn is_retryable(self) -> bool {
        matches!(
            self,
            RefusalCode::CapacityUnavailable
                | RefusalCode::NodeBusy
                | RefusalCode::NodeFault
                | RefusalCode::WarmCeiling
                | RefusalCode::SnapshotNotReady
        )
    }
}

impl fmt::Display for RefusalCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The subject a refusal names, which the scheduler remembers instead of the workload.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RefusalSubject {
    /// A template reference.
    Template(String),
    /// A template's identity digest.
    TemplateIdentity(String),
    /// An artifact.
    Artifact(String),
    /// An origin.
    Origin(String),
    /// A CPU template.
    CpuTemplate(String),
    /// A restore format.
    RestoreFormat(String),
    /// A placement constraint.
    Constraint(String),
    /// The request's memory backends, sorted and joined by `,`.
    MemoryBackend(String),
    /// A root realization.
    RootRealization(String),
    /// A live mount provider.
    MountProvider(String),
    /// The tenant whose network policies the node could not read.
    NetworkPolicy(String),
}

impl RefusalSubject {
    /// The subject's kind, as the channel names it.
    pub const fn kind(&self) -> &'static str {
        match self {
            RefusalSubject::Template(_) => "template",
            RefusalSubject::TemplateIdentity(_) => "template_identity",
            RefusalSubject::Artifact(_) => "artifact",
            RefusalSubject::Origin(_) => "origin",
            RefusalSubject::CpuTemplate(_) => "cpu_template",
            RefusalSubject::RestoreFormat(_) => "restore_format",
            RefusalSubject::Constraint(_) => "constraint",
            RefusalSubject::MemoryBackend(_) => "memory_backend",
            RefusalSubject::RootRealization(_) => "root_realization",
            RefusalSubject::MountProvider(_) => "mount_provider",
            RefusalSubject::NetworkPolicy(_) => "network_policy",
        }
    }

    /// The subject's value.
    pub fn value(&self) -> &str {
        match self {
            RefusalSubject::Template(value)
            | RefusalSubject::TemplateIdentity(value)
            | RefusalSubject::Artifact(value)
            | RefusalSubject::Origin(value)
            | RefusalSubject::CpuTemplate(value)
            | RefusalSubject::RestoreFormat(value)
            | RefusalSubject::Constraint(value)
            | RefusalSubject::MemoryBackend(value)
            | RefusalSubject::RootRealization(value)
            | RefusalSubject::MountProvider(value)
            | RefusalSubject::NetworkPolicy(value) => value,
        }
    }
}

/// A typed refusal: a code, a detail for logs and the scheduler's summary, an optional subject,
/// and a retry after for `node_busy`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Refusal {
    code: RefusalCode,
    detail: String,
    subject: Option<RefusalSubject>,
    retry_after_ms: Option<u64>,
}

impl Refusal {
    /// A refusal of `code` with `detail`.
    pub fn new(code: RefusalCode, detail: impl Into<String>) -> Self {
        Refusal {
            code,
            detail: detail.into(),
            subject: None,
            retry_after_ms: None,
        }
    }

    /// The same refusal naming `subject`.
    pub fn with_subject(mut self, subject: RefusalSubject) -> Self {
        self.subject = Some(subject);
        self
    }

    /// A `node_busy` refusal that advises a retry after `retry_after_ms`.
    pub fn busy(detail: impl Into<String>, retry_after_ms: u64) -> Self {
        Refusal {
            code: RefusalCode::NodeBusy,
            detail: detail.into(),
            subject: None,
            retry_after_ms: Some(retry_after_ms),
        }
    }

    /// A retryable `capacity_unavailable` refusal.
    pub fn capacity(detail: impl Into<String>) -> Self {
        Refusal::new(RefusalCode::CapacityUnavailable, detail)
    }

    /// The code.
    pub const fn code(&self) -> RefusalCode {
        self.code
    }

    /// The detail.
    pub fn detail(&self) -> &str {
        &self.detail
    }

    /// The subject, if the refusal names one.
    pub const fn subject(&self) -> Option<&RefusalSubject> {
        self.subject.as_ref()
    }

    /// The advised wait before a retry, for `node_busy` only.
    pub const fn retry_after_ms(&self) -> Option<u64> {
        match self.code {
            RefusalCode::NodeBusy => self.retry_after_ms,
            _ => None,
        }
    }

    /// The refusal as it answers `phase`: a code illegal in the phase becomes `invalid_request`,
    /// which fails the create, and keeps the original code in its detail.
    pub fn in_phase(self, phase: RefusalPhase) -> Refusal {
        if self.code.is_legal_in(phase) {
            return self;
        }
        Refusal {
            code: RefusalCode::InvalidRequest,
            detail: format!(
                "{} is not legal in {}: {}",
                self.code,
                phase.as_str(),
                self.detail
            ),
            subject: None,
            retry_after_ms: None,
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.detail)?;
        if let Some(subject) = &self.subject {
            write!(f, " ({} {})", subject.kind(), subject.value())?;
        }
        Ok(())
    }
}

/// The class of an error met before admission. One function ([`Refusal::classify`]) turns each
/// into the refusal it answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PreAdmissionClass {
    /// A definitive verdict about the request, which carries its own code.
    Verdict(RefusalCode),
    /// A fault of the node.
    Fault,
    /// The node, or an origin it reads, is busy; retry after this many milliseconds.
    Busy {
        /// The advised wait.
        retry_after_ms: u64,
    },
    /// No room.
    Capacity,
    /// The request is at fault.
    RequestAtFault,
    /// The create was cancelled.
    Cancelled,
    /// The create's deadline passed.
    Expired,
    /// Warm stock would pass the warm ceiling.
    WarmCeiling,
    /// The snapshot is not ready.
    SnapshotNotReady,
}

impl Refusal {
    /// The refusal an error of `class` answers.
    pub fn classify(class: PreAdmissionClass, detail: impl Into<String>) -> Refusal {
        match class {
            PreAdmissionClass::Verdict(code) => Refusal::new(code, detail),
            PreAdmissionClass::Fault => Refusal::new(RefusalCode::NodeFault, detail),
            PreAdmissionClass::Busy { retry_after_ms } => Refusal::busy(detail, retry_after_ms),
            PreAdmissionClass::Capacity => Refusal::capacity(detail),
            PreAdmissionClass::RequestAtFault => Refusal::new(RefusalCode::InvalidRequest, detail),
            PreAdmissionClass::Cancelled => Refusal::new(RefusalCode::CreateCancelled, detail),
            PreAdmissionClass::Expired => {
                Refusal::new(RefusalCode::RequestDeadlineExceeded, detail)
            }
            PreAdmissionClass::WarmCeiling => Refusal::new(RefusalCode::WarmCeiling, detail),
            PreAdmissionClass::SnapshotNotReady => {
                Refusal::new(RefusalCode::SnapshotNotReady, detail)
            }
        }
    }
}

#[cfg(test)]
#[path = "refusal.test.rs"]
mod tests;
