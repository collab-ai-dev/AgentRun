use agentrun_error::{ErrorExt, InternalCode, PublicCode, StatusCode};

use super::{BuildError, bad_erofs, bad_input, refuse};

#[test]
fn a_refused_image_is_the_callers_request() {
    let error: BuildError = refuse::<()>("a layer", "a `..` component").unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Public(PublicCode::InvalidRequest.answer())
    );
    assert!(error.to_string().contains("a `..` component"), "{error}");
    assert!(!error.is_retryable());
}

#[test]
fn a_damaged_image_is_an_unavailable_artifact() {
    let error: BuildError = bad_erofs::<()>("bad magic").unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::ArtifactUnavailable)
    );
    let debug = format!("{error:?}");
    assert!(debug.contains("bad magic"), "{debug}");
}

#[test]
fn bad_input_names_what_was_given() {
    let error: BuildError = bad_input::<()>("a size of 5 bytes").unwrap_err();
    assert!(error.to_string().contains("a size of 5 bytes"));
}
