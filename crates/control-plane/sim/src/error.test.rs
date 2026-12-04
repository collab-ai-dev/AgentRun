use agentrun_error::{ErrorExt, PublicCode, StatusCode};

use super::*;

#[test]
fn a_configuration_refusal_is_an_invalid_request() {
    let error = config::<()>("nodes must be 1 to 10,000").unwrap_err();
    assert!(error.to_string().contains("nodes must be 1 to 10,000"));
    assert_eq!(
        error.status_code(),
        StatusCode::Public(PublicCode::InvalidRequest.answer())
    );
    assert!(error.as_any().downcast_ref::<SimError>().is_some());
}
