use agentrun_error::{HttpStatus, StackError};

use super::*;
use crate::capture::{NotCapturable, NotCapturableReason};

#[test]
fn each_refusal_answers_its_code() {
    let invalid = invalid::<()>("a mount", "bad").unwrap_err();
    assert_eq!(invalid.http_status(), HttpStatus::BAD_REQUEST);
    assert!(!invalid.is_retryable());

    let unsupported = unsupported::<()>("a mount", "no").unwrap_err();
    assert!(matches!(
        unsupported.status_code(),
        StatusCode::Public(answer) if answer.code == PublicCode::UnsupportedCombination
    ));

    let unreconciled = UnreconciledSnafu.build();
    assert_eq!(
        unreconciled.status_code(),
        StatusCode::Internal(InternalCode::MountsUnreconciled)
    );
    assert!(unreconciled.is_retryable());
    assert_eq!(unreconciled.retry_after(), Some(UNRECONCILED_RETRY_AFTER));

    let full = NoRoomSnafu {
        provider: "s3".to_string(),
        reason: "full",
    }
    .build();
    assert_eq!(
        full.status_code(),
        StatusCode::Internal(InternalCode::CapacityUnavailable)
    );
    assert!(full.to_string().contains("s3"));
    let unknown = UnregisteredSnafu {
        provider: "gcs".to_string(),
    }
    .build();
    assert_eq!(
        unknown.status_code(),
        StatusCode::Internal(InternalCode::NodeInfeasible)
    );

    let clash = conflict::<()>("a mount", "another one").unwrap_err();
    assert_eq!(
        clash.status_code(),
        StatusCode::Internal(InternalCode::Conflict)
    );
    let lost = misplaced::<()>("a row", "lost").unwrap_err();
    assert_eq!(
        lost.status_code(),
        StatusCode::Internal(InternalCode::BackingFailed)
    );
}

#[test]
fn a_busy_refusal_is_retryable_and_another_is_not() {
    let busy: MountError = NotCapturable::busy(vec!["pid 7 (make)".to_string()]).into();
    assert_eq!(busy.http_status(), HttpStatus::CONFLICT);
    assert!(busy.is_retryable());
    assert_eq!(busy.not_capturable().unwrap().holders(), ["pid 7 (make)"]);

    let refused: MountError = NotCapturable::new(NotCapturableReason::LiveFsTemplate).into();
    assert_eq!(refused.http_status(), HttpStatus::CONFLICT);
    assert!(!refused.is_retryable());
    assert!(refused.to_string().contains("live_fs_template"));
}

#[test]
fn a_provider_failure_keeps_its_retryability_and_whose_it_is() {
    let failure = |fault| {
        ProviderSnafu {
            provider: "s3".to_string(),
            verb: "acquire",
            message: "timeout".to_string(),
            fault,
            retryable: true,
        }
        .build()
    };
    assert!(failure(ProviderFault::Host).is_retryable());
    assert_eq!(
        failure(ProviderFault::Host).status_code(),
        StatusCode::Internal(InternalCode::BackingFailed)
    );
    assert_eq!(
        failure(ProviderFault::Node).status_code(),
        StatusCode::Internal(InternalCode::NodeInfeasible)
    );
    assert_eq!(
        failure(ProviderFault::Request).http_status(),
        HttpStatus::BAD_REQUEST
    );
}

/// The code of the provider's error decides, and its text does not.
#[test]
fn whose_a_provider_failure_is_comes_from_its_code() {
    let of = |error: MountError| ProviderFault::of(&BoxError::new(error));
    assert_eq!(
        of(invalid::<()>("a bucket", "the host is down").unwrap_err()),
        ProviderFault::Request
    );
    assert_eq!(
        of(node_infeasible::<()>("an exporter", "invalid request").unwrap_err()),
        ProviderFault::Node
    );
    assert_eq!(
        of(misplaced::<()>("a session", "invalid request").unwrap_err()),
        ProviderFault::Host
    );
}

#[test]
fn a_missing_credential_is_the_requests_and_a_bad_file_the_hosts() {
    let missing = CredentialSnafu {
        secret_ref: "key".to_string(),
        fault: CredentialFault::Missing,
    }
    .build();
    assert_eq!(missing.http_status(), HttpStatus::BAD_REQUEST);
    let open = CredentialSnafu {
        secret_ref: "key".to_string(),
        fault: CredentialFault::OpenToOthers,
    }
    .build();
    assert_eq!(
        open.status_code(),
        StatusCode::Internal(InternalCode::BackingFailed)
    );
    assert!(open.to_string().contains("group or the world"));
}

#[test]
fn a_wrapper_delegates_to_its_source() {
    let error = agentrun_domain::GuestPath::parse("relative")
        .context(DomainSnafu { what: "a path" })
        .unwrap_err();
    assert_eq!(error.http_status(), HttpStatus::BAD_REQUEST);
    assert_eq!(error.stack_lines().len(), 2);
    let driver = Err::<(), _>(agentrun_vmm_driver::DriverError::unsupported(
        "attach_fs",
        "no",
    ))
    .context(DriverSnafu { verb: "attach" })
    .unwrap_err();
    assert_eq!(
        driver.status_code(),
        StatusCode::Internal(InternalCode::Unsupported)
    );
}

use snafu::ResultExt;
