//! Internal codes and the one table that maps each to its public answer.
//!
//! The match in [`InternalCode::public_answer`] is exhaustive, so a code with no row fails the
//! build. No internal code has a public spelling: the public contract never names one.

use std::fmt;
use std::str::FromStr;

use crate::public::{PublicAnswer, PublicCode, UnknownCode};

/// The operation an internal code met, which decides its public answer where the table says
/// "a create: ...; another operation: ...".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OperationKind {
    /// A create (boot, restore or take).
    Create,
    /// A read of a create attempt.
    ReadOfAttempt,
    /// Any other operation.
    Other,
}

/// Who acts on an internal code that never reaches a client.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Handler {
    /// The scheduler places a create instead (`no_warm`, `stock_held`).
    SchedulerPlacesCreate,
    /// The warm controller only (`warm_ceiling`).
    WarmController,
    /// The API server writes the tombstone (`archive_in_flight`).
    ApiServerWritesTombstone,
    /// Owner resolution reads the row or the anchor (`not_held`).
    ResolutionReadsRecord,
}

macro_rules! internal_codes {
    ($($variant:ident => $text:literal;)*) => {
        /// A closed internal error code. It travels only on internal routes.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum InternalCode {
            $($variant,)*
        }

        impl InternalCode {
            /// Every internal code.
            pub const ALL: &'static [InternalCode] = &[$(InternalCode::$variant,)*];

            /// The code's text on an internal route.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(InternalCode::$variant => $text,)*
                }
            }
        }

        impl FromStr for InternalCode {
            type Err = UnknownCode;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                match text {
                    $($text => Ok(InternalCode::$variant),)*
                    _ => Err(UnknownCode),
                }
            }
        }
    };
}

internal_codes! {
    StaleInstance => "stale_instance";
    StaleRun => "stale_run";
    AnchorSuperseded => "anchor_superseded";
    NotHere => "not_here";
    AttemptExpired => "attempt_expired";
    AttemptCancelled => "attempt_cancelled";
    RequestDeadlineExceeded => "request_deadline_exceeded";
    NoWarm => "no_warm";
    StockHeld => "stock_held";
    WarmCeiling => "warm_ceiling";
    WarmNotReady => "warm_not_ready";
    NotRestorable => "not_restorable";
    Infeasible => "infeasible";
    DiskFull => "disk_full";
    RootFull => "root_full";
    MountsUnreconciled => "mounts_unreconciled";
    ChainFull => "chain_full";
    ArchiveInFlight => "archive_in_flight";
    NodeRegistrationRequired => "node_registration_required";
    NodeTagConflict => "node_tag_conflict";
    NodeTagTaken => "node_tag_taken";
    AuthEpochConflict => "auth_epoch_conflict";
    InvalidRequest => "invalid_request";
    Unsupported => "unsupported";
    NodeInfeasible => "node_infeasible";
    CapacityUnavailable => "capacity_unavailable";
    ArtifactUnavailable => "artifact_unavailable";
    RemoteUnavailable => "remote_unavailable";
    NetworkUnavailable => "network_unavailable";
    BackingFailed => "backing_failed";
    StoreFailed => "store_failed";
    VmmFailed => "vmm_failed";
    BudgetExhausted => "budget_exhausted";
    StartFailed => "start_failed";
    GuestNotReady => "guest_not_ready";
    BuildSpoiled => "build_spoiled";
    Cancelled => "cancelled";
    Conflict => "conflict";
    IdempotencyConflict => "idempotency_conflict";
    Ambiguous => "ambiguous";
    WireMismatch => "wire_mismatch";
    ArchiveSettling => "archive_settling";
    NotHeld => "not_held";
    DiskVersionNotFound => "disk_version_not_found";
}

impl InternalCode {
    /// The public answer of this code for an operation of `kind`, or `None` when the code never
    /// reaches a client (see [`InternalCode::handler`]).
    pub fn public_answer(self, kind: OperationKind) -> Option<PublicAnswer> {
        use InternalCode as I;
        use PublicCode as P;
        let answer = match self {
            // The scheduler places again; with no node before the deadline the create answers
            // capacity_unavailable.
            I::StaleInstance
            | I::NotRestorable
            | I::Infeasible
            | I::NodeInfeasible
            | I::RequestDeadlineExceeded
            | I::DiskFull
            | I::RootFull
            | I::MountsUnreconciled
            | I::CapacityUnavailable => P::CapacityUnavailable.answer(),
            I::AttemptExpired => P::CapacityUnavailable.answer(),
            I::AttemptCancelled => match kind {
                OperationKind::ReadOfAttempt => P::NotFound.answer(),
                OperationKind::Create | OperationKind::Other => P::CapacityUnavailable.answer(),
            },
            I::StaleRun | I::AnchorSuperseded | I::ChainFull | I::Conflict => {
                P::LifecycleConflict.answer()
            }
            // A hint: owner resolution runs, and an owner that stays unreachable answers this.
            I::NotHere | I::ArchiveSettling => P::OwnerUnavailable.answer(),
            I::WarmNotReady | I::GuestNotReady => P::SandboxNotReady.answer(),
            I::NodeRegistrationRequired
            | I::NodeTagConflict
            | I::NodeTagTaken
            | I::AuthEpochConflict => P::Internal.answer(),
            // The application's own failure: a create fails and is never retried.
            I::InvalidRequest | I::StartFailed => P::InvalidRequest.answer(),
            I::Unsupported | I::WireMismatch => P::UnsupportedCombination.answer(),
            I::ArtifactUnavailable => P::ArtifactUnavailable.answer(),
            // A host fault with a known outcome: a create is retried on another node, then
            // answers capacity_unavailable; another operation answers the same at once.
            // The next build boots another guest.
            I::BuildSpoiled => P::CapacityUnavailable.answer(),
            I::RemoteUnavailable
            | I::NetworkUnavailable
            | I::BackingFailed
            | I::StoreFailed
            | I::VmmFailed
            | I::BudgetExhausted => match kind {
                OperationKind::Create => P::CapacityUnavailable.answer(),
                OperationKind::ReadOfAttempt | OperationKind::Other => {
                    PublicAnswer::DEPENDENCY_AWAY
                }
            },
            // The version is not here; "the sandbox is not here" is another code, which makes
            // the API server look for another owner.
            I::Cancelled | I::DiskVersionNotFound => P::NotFound.answer(),
            I::IdempotencyConflict => P::IdempotencyConflict.answer(),
            I::Ambiguous => match kind {
                OperationKind::Create => P::CreateOutcomeAmbiguous.answer(),
                OperationKind::ReadOfAttempt | OperationKind::Other => {
                    P::OperationOutcomeAmbiguous.answer()
                }
            },
            I::NoWarm | I::StockHeld | I::WarmCeiling | I::ArchiveInFlight | I::NotHeld => {
                return None;
            }
        };
        Some(answer)
    }

    /// Who acts on a code that never reaches a client; `None` for a code with a public answer.
    pub fn handler(self) -> Option<Handler> {
        match self {
            InternalCode::NoWarm | InternalCode::StockHeld => Some(Handler::SchedulerPlacesCreate),
            InternalCode::WarmCeiling => Some(Handler::WarmController),
            InternalCode::ArchiveInFlight => Some(Handler::ApiServerWritesTombstone),
            InternalCode::NotHeld => Some(Handler::ResolutionReadsRecord),
            _ => None,
        }
    }

    /// Whether a create that met this code may be retried on another node.
    pub fn create_retried_elsewhere(self) -> bool {
        matches!(
            self,
            InternalCode::StaleInstance
                | InternalCode::NotRestorable
                | InternalCode::Infeasible
                | InternalCode::NodeInfeasible
                | InternalCode::DiskFull
                | InternalCode::RootFull
                | InternalCode::MountsUnreconciled
                | InternalCode::CapacityUnavailable
                | InternalCode::RemoteUnavailable
                | InternalCode::NetworkUnavailable
                | InternalCode::BackingFailed
                | InternalCode::StoreFailed
                | InternalCode::VmmFailed
                | InternalCode::BudgetExhausted
        )
    }
}

impl fmt::Display for InternalCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl serde::Serialize for InternalCode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for InternalCode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        text.parse()
            .map_err(|_| serde::de::Error::custom(format!("unknown internal code {text:?}")))
    }
}

#[cfg(test)]
#[path = "internal.test.rs"]
mod tests;
