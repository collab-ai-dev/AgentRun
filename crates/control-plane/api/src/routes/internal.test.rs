use agentrun_internal_api::models as internal;

use super::archive_failure_error;

fn failure(failure: internal::ArchiveFailure) -> internal::ArchiveFailRequest {
    internal::ArchiveFailRequest {
        operation_id: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(1)),
        sandbox_id: "ar1-t0a1b2c3-0000000000000000000000000-node0001".to_owned(),
        failure,
        outcome: None,
        message: "a closure changed since its seal".to_owned(),
    }
}

#[test]
fn a_failed_publication_ends_an_archived_pause_not_retryable() {
    let error = archive_failure_error(&failure(internal::ArchiveFailure::PublicationFailed));
    assert_eq!(error.code, internal::InternalErrorCode::PublicationFailed);
    assert!(!error.retryable);
    assert_eq!(error.message, "a closure changed since its seal");
    let expired = archive_failure_error(&failure(internal::ArchiveFailure::Expired));
    assert_eq!(expired.code, internal::InternalErrorCode::AttemptExpired);
    assert!(expired.retryable);
}
