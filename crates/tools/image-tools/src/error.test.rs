use agentrun_error::{ErrorExt, InternalCode, PublicCode, StatusCode};

use super::{StatusSnafu, ToolError, bad_layout, invalid};

#[test]
fn registry_answers_map_to_retryable_or_not() {
    let busy: ToolError = StatusSnafu {
        what: "manifest latest",
        status: 503u16,
    }
    .build();
    assert_eq!(
        busy.status_code(),
        StatusCode::Internal(InternalCode::RemoteUnavailable)
    );
    let missing: ToolError = StatusSnafu {
        what: "manifest latest",
        status: 404u16,
    }
    .build();
    assert_eq!(
        missing.status_code(),
        StatusCode::Public(PublicCode::NotFound.answer())
    );
    assert!(missing.to_string().contains("404"));
}

#[test]
fn bad_input_is_the_callers() {
    let error = invalid::<()>("a size", "nope").unwrap_err();
    assert_eq!(
        error.status_code(),
        StatusCode::Public(PublicCode::InvalidRequest.answer())
    );
    let error = bad_layout::<()>("no image").unwrap_err();
    assert!(format!("{error:?}").contains("no image"));
}
