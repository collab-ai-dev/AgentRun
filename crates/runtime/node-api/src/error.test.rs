#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_error::{OperationKind, PublicCode};

use super::*;

#[test]
fn each_refusal_carries_its_closed_code() {
    assert_eq!(
        NodeApiError::invalid("x").status_code(),
        StatusCode::Internal(InternalCode::InvalidRequest)
    );
    assert_eq!(
        NodeApiError::unsupported("x").status_code(),
        StatusCode::Internal(InternalCode::Unsupported)
    );
    assert_eq!(
        NodeApiError::not_found("x").status_code(),
        StatusCode::Public(PublicCode::NotFound.answer())
    );
    assert_eq!(
        StaleInstanceSnafu.build().status_code(),
        StatusCode::Internal(InternalCode::StaleInstance)
    );
    let unauthenticated = UnauthenticatedSnafu { why: "x" }.build();
    assert_eq!(
        unauthenticated.status_code(),
        StatusCode::Public(PublicCode::Unauthenticated.answer())
    );
    assert!(!unauthenticated.is_retryable());
}

#[test]
fn a_node_that_is_not_serving_asks_for_a_retry() {
    let error = NotServingSnafu { phase: "inventory" }.build();
    assert!(error.is_retryable());
    assert_eq!(error.retry_after(), Some(NOT_SERVING_RETRY_AFTER));
    assert_eq!(
        error
            .status_code()
            .public_answer(OperationKind::Other)
            .unwrap()
            .code,
        PublicCode::OwnerUnavailable
    );
}

#[test]
fn a_wrapper_delegates_to_its_source() {
    let lane: NodeApiError = agentrun_node::LaneError::Closed {
        lane: "starts",
        location: snafu::location!(),
    }
    .into();
    assert_eq!(
        lane.status_code(),
        StatusCode::Public(PublicCode::OwnerUnavailable.answer())
    );
    assert!(lane.engine().is_none());
}
