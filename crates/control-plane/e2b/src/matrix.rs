//! The error matrix: the E2B status of each native public answer.
//!
//! The E2B body carries only the status and a message, and the E2B SDK decides by status alone: it reads a
//! `409` on pause as success, a `404` on kill as "already gone", and raises on every other status of 300 or
//! more. So a native code maps to the status whose SDK behavior matches what the code means, which is not
//! always its native status: `not_capturable` answers `400` so a refused pause raises, and
//! `snapshot_not_restorable` answers `409`.

use agentrun_error::{HttpStatus, PublicAnswer, PublicCode};

/// The E2B status of a native answer.
///
/// The match names every public code without a wildcard, so a code added later fails the build here until
/// it has a row.
pub const fn e2b_status(answer: PublicAnswer) -> u16 {
    match answer.code {
        PublicCode::InvalidRequest | PublicCode::UnsupportedCombination => 400,
        // A pause the sandbox's mounts or devices do not allow must raise in the SDK, which reads a 409 on
        // pause as success.
        PublicCode::NotCapturable => 400,
        PublicCode::Unauthenticated => 401,
        PublicCode::Forbidden => 403,
        PublicCode::NotFound | PublicCode::Gone => 404,
        PublicCode::LifecycleConflict
        | PublicCode::IdempotencyConflict
        | PublicCode::OperationSuperseded
        | PublicCode::ExplicitResumeRequired
        | PublicCode::RevisionGap
        | PublicCode::SnapshotNotReady
        | PublicCode::SnapshotNotRestorable => 409,
        PublicCode::QuotaExceeded | PublicCode::RateLimited => 429,
        // Answered 429 natively only when the tenant's own create queue is full.
        PublicCode::CapacityUnavailable => {
            if answer.status.0 == HttpStatus::TOO_MANY_REQUESTS.0 {
                429
            } else {
                503
            }
        }
        PublicCode::OwnerUnavailable | PublicCode::ArtifactUnavailable | PublicCode::Restoring => {
            503
        }
        PublicCode::CreateOutcomeAmbiguous
        | PublicCode::OperationOutcomeAmbiguous
        | PublicCode::SandboxNotReady
        | PublicCode::PublicationFailed
        | PublicCode::Internal => 500,
    }
}

#[cfg(test)]
#[path = "matrix.test.rs"]
mod tests;
