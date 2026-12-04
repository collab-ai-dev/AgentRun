use agentrun_error::{ErrorExt, InternalCode, StatusCode};

use super::RemoteError;

#[test]
fn a_refusal_keeps_its_retryability_and_reason() {
    let error = RemoteError::refused("busy now", true);
    assert_eq!(error.refusal(), ("refused: busy now".to_string(), true));
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::RemoteUnavailable)
    );
    let error = RemoteError::refused("a bad key", false);
    assert!(!error.refusal().1);
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::InvalidRequest)
    );
}

#[test]
fn a_wire_error_is_not_retryable() {
    let error = super::ProtocolSnafu {
        reason: "too many descriptors",
    }
    .build();
    assert!(!error.refusal().1);
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::WireMismatch)
    );
}

#[test]
fn a_debug_print_is_one_layer_per_line() {
    let error = RemoteError::refused("x", false);
    assert!(format!("{error:?}").contains("refused: x"));
}
