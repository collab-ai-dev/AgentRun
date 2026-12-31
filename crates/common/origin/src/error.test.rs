use agentrun_error::{BoxError, ErrorExt, InternalCode, StackError, StatusCode};
use snafu::IntoError;

use super::*;

fn status(code: u16) -> OriginError {
    StatusSnafu {
        what: "a read",
        status: code,
        code: None::<String>,
        request: None::<String>,
    }
    .build()
}

#[test]
fn statuses_classify_as_the_retry_rules_say() {
    for code in [408, 425, 429, 500, 502, 503, 504, 599] {
        assert_eq!(status(code).fault(), Fault::NotNow, "{code}");
        assert!(status(code).is_retryable(), "{code}");
    }
    for code in [401, 403] {
        assert_eq!(status(code).fault(), Fault::CredentialRefused, "{code}");
        assert!(!status(code).is_retryable(), "{code}");
    }
    for code in [300, 400, 404, 409, 412, 416] {
        assert_eq!(status(code).fault(), Fault::NotHere, "{code}");
        assert!(!status(code).is_retryable(), "{code}");
    }
}

#[test]
fn a_pending_credential_is_not_ready_and_retryable() {
    let error = CredentialsPendingSnafu.build();
    assert_eq!(error.fault(), Fault::NotReady);
    assert!(error.is_retryable());
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::RemoteUnavailable)
    );
}

#[test]
fn a_stopped_upload_names_its_upload_and_delegates() {
    let error = UploadStoppedSnafu {
        upload: OpenUpload::new(16 << 20, "u-1"),
    }
    .into_error(BoxError::new(status(503)));
    assert_eq!(
        error.resumable_upload(),
        Some(&OpenUpload::new(16 << 20, "u-1"))
    );
    assert_eq!(error.fault(), Fault::NotNow);
    assert_eq!(error.status(), Some(503));
    assert_eq!(error.stack_lines().len(), 2, "{error:?}");
}

#[test]
fn not_here_is_an_unavailable_artifact() {
    let error = status(404);
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::ArtifactUnavailable)
    );
    let refusal: Result<()> = refused("a ranged read", "a 200 to a ranged read");
    assert_eq!(refusal.unwrap_err().fault(), Fault::NotHere);
}

#[test]
fn only_the_answer_that_names_the_key_says_that_the_object_is_not_there() {
    let answer = |status: u16, code: Option<&str>| {
        StatusSnafu {
            what: "a ranged read",
            status,
            code: code.map(str::to_owned),
            request: None::<String>,
        }
        .build()
    };
    assert!(answer(404, Some("NoSuchKey")).is_no_such_key());
    for (status, code) in [
        (404, None),
        (404, Some("NoSuchBucket")),
        (416, Some("InvalidRange")),
        (403, Some("AccessDenied")),
        (503, Some("NoSuchKey")),
    ] {
        assert!(
            !answer(status, code).is_no_such_key(),
            "{status} {code:?} says nothing of the object"
        );
    }
}
