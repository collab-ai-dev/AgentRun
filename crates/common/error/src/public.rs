//! The public codes: the one table of code, HTTP status and retryability.

use std::fmt;
use std::str::FromStr;

/// An HTTP status code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HttpStatus(pub u16);

impl HttpStatus {
    pub const BAD_REQUEST: HttpStatus = HttpStatus(400);
    pub const UNAUTHORIZED: HttpStatus = HttpStatus(401);
    pub const FORBIDDEN: HttpStatus = HttpStatus(403);
    pub const NOT_FOUND: HttpStatus = HttpStatus(404);
    pub const CONFLICT: HttpStatus = HttpStatus(409);
    pub const GONE: HttpStatus = HttpStatus(410);
    pub const MISDIRECTED_REQUEST: HttpStatus = HttpStatus(421);
    pub const UNPROCESSABLE_ENTITY: HttpStatus = HttpStatus(422);
    pub const TOO_MANY_REQUESTS: HttpStatus = HttpStatus(429);
    pub const INTERNAL_SERVER_ERROR: HttpStatus = HttpStatus(500);
    pub const SERVICE_UNAVAILABLE: HttpStatus = HttpStatus(503);
}

impl fmt::Display for HttpStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// A public code with the status and retryability it answers with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PublicAnswer {
    pub code: PublicCode,
    pub status: HttpStatus,
    pub retryable: bool,
}

impl PublicAnswer {
    /// The answer where something the request needs does not answer now, or failed in a way that
    /// is known to pass: `capacity_unavailable`, 503, retryable. `internal` always means a defect,
    /// and is never worth asking again.
    pub const DEPENDENCY_AWAY: PublicAnswer = PublicCode::CapacityUnavailable.answer();
}

/// A condition under which a public code answers another status or retryability than its
/// default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Condition {
    /// `lifecycle_conflict` on a transient state (a sandbox in a handoff): retryable.
    TransientState,
    /// `snapshot_not_ready` while the checkpoint is being prepared: 503, retryable.
    BeingPrepared,
    /// `not_capturable` whose reason is a busy holder: retryable.
    BusyHolder,
    /// `capacity_unavailable` when the tenant's own create queue is full: 429.
    TenantQueueFull,
}

macro_rules! public_codes {
    ($($variant:ident => $text:literal, $status:literal, $retryable:literal;)*) => {
        /// A closed public error code.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum PublicCode {
            $($variant,)*
        }

        impl PublicCode {
            /// Every public code, in the order of the table.
            pub const ALL: &'static [PublicCode] = &[$(PublicCode::$variant,)*];

            /// The code's text on the wire.
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(PublicCode::$variant => $text,)*
                }
            }

            /// The status and retryability the code answers with when no condition of its row
            /// applies.
            pub const fn answer(self) -> PublicAnswer {
                match self {
                    $(PublicCode::$variant => PublicAnswer {
                        code: self,
                        status: HttpStatus($status),
                        retryable: $retryable,
                    },)*
                }
            }
        }

        impl FromStr for PublicCode {
            type Err = UnknownCode;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                match text {
                    $($text => Ok(PublicCode::$variant),)*
                    _ => Err(UnknownCode),
                }
            }
        }
    };
}

public_codes! {
    InvalidRequest => "invalid_request", 400, false;
    UnsupportedCombination => "unsupported_combination", 400, false;
    Unauthenticated => "unauthenticated", 401, false;
    Forbidden => "forbidden", 403, false;
    NotFound => "not_found", 404, false;
    LifecycleConflict => "lifecycle_conflict", 409, false;
    IdempotencyConflict => "idempotency_conflict", 409, false;
    OperationSuperseded => "operation_superseded", 409, false;
    ExplicitResumeRequired => "explicit_resume_required", 409, false;
    RevisionGap => "revision_gap", 409, false;
    SnapshotNotReady => "snapshot_not_ready", 409, false;
    NotCapturable => "not_capturable", 409, false;
    Gone => "gone", 410, false;
    SandboxNotReady => "sandbox_not_ready", 422, false;
    QuotaExceeded => "quota_exceeded", 429, true;
    RateLimited => "rate_limited", 429, true;
    CapacityUnavailable => "capacity_unavailable", 503, true;
    OwnerUnavailable => "owner_unavailable", 503, true;
    Restoring => "restoring", 503, true;
    ArtifactUnavailable => "artifact_unavailable", 503, true;
    SnapshotNotRestorable => "snapshot_not_restorable", 503, true;
    PublicationFailed => "publication_failed", 409, false;
    CreateOutcomeAmbiguous => "create_outcome_ambiguous", 500, false;
    OperationOutcomeAmbiguous => "operation_outcome_ambiguous", 500, false;
    Internal => "internal", 500, false;
}

impl PublicCode {
    /// The conditions of this code's row, each with the answer it gives.
    pub fn conditions(self) -> &'static [Condition] {
        match self {
            PublicCode::LifecycleConflict => &[Condition::TransientState],
            PublicCode::SnapshotNotReady => &[Condition::BeingPrepared],
            PublicCode::NotCapturable => &[Condition::BusyHolder],
            PublicCode::CapacityUnavailable => &[Condition::TenantQueueFull],
            _ => &[],
        }
    }

    /// The answer under `condition`, or the default answer when the condition is not one of
    /// this code's row.
    pub fn answer_when(self, condition: Condition) -> PublicAnswer {
        let base = self.answer();
        match (self, condition) {
            (PublicCode::LifecycleConflict, Condition::TransientState)
            | (PublicCode::NotCapturable, Condition::BusyHolder) => PublicAnswer {
                retryable: true,
                ..base
            },
            (PublicCode::SnapshotNotReady, Condition::BeingPrepared) => PublicAnswer {
                status: HttpStatus::SERVICE_UNAVAILABLE,
                retryable: true,
                ..base
            },
            (PublicCode::CapacityUnavailable, Condition::TenantQueueFull) => PublicAnswer {
                status: HttpStatus::TOO_MANY_REQUESTS,
                ..base
            },
            _ => base,
        }
    }
}

impl fmt::Display for PublicCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl serde::Serialize for PublicCode {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for PublicCode {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = <std::borrow::Cow<'de, str>>::deserialize(deserializer)?;
        text.parse()
            .map_err(|_| serde::de::Error::custom(format!("unknown public code {text:?}")))
    }
}

/// A code text that names no code of its table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnknownCode;

impl fmt::Display for UnknownCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("unknown code")
    }
}

impl std::error::Error for UnknownCode {}

#[cfg(test)]
#[path = "public.test.rs"]
mod tests;
