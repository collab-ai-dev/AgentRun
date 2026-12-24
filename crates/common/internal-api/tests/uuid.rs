#![allow(clippy::unwrap_used, clippy::expect_used)]

//! A UUID field reads and writes UUID text, 32 lower-case hexadecimal digits, and nothing else:
//! the model alone refuses another spelling, and so does the boundary's schema check.

use agentrun_internal_api::boundary::{self, DecodeError};
use agentrun_internal_api::models::{InternalError, InternalErrorCode, NodeMutationRequest};
use serde_json::json;

const TEXT: &str = "0190f1e2d3c47a5b8c6d7e8f90a1b2c3";

const OTHER_SPELLINGS: &[&str] = &[
    "0190f1e2-d3c4-7a5b-8c6d-7e8f90a1b2c3",
    "0190F1E2D3C47A5B8C6D7E8F90A1B2C3",
    "{0190f1e2d3c47a5b8c6d7e8f90a1b2c3}",
    "urn:uuid:0190f1e2-d3c4-7a5b-8c6d-7e8f90a1b2c3",
];

#[test]
fn a_uuid_field_writes_its_text() {
    let id = agentrun_identity::Uuid::parse(TEXT).unwrap();
    let error = InternalError {
        code: InternalErrorCode::NotFound,
        message: "no".to_owned(),
        public_detail: None,
        retryable: false,
        request_id: id,
    };
    let value = serde_json::to_value(&error).unwrap();
    assert_eq!(value["request_id"], TEXT);
    let back: InternalError = boundary::from_value(value).unwrap();
    assert_eq!(back, error);
}

#[test]
fn a_uuid_field_refuses_every_other_spelling() {
    let body = |request_id: &str| {
        json!({
            "request_id": request_id,
            "operation_id": TEXT,
            "operation_digest": format!("sha256:{}", "a".repeat(64)),
            "tenant_id": "t0a1b2c3",
        })
    };
    assert!(boundary::from_value::<NodeMutationRequest>(body(TEXT)).is_ok());
    for other in OTHER_SPELLINGS {
        let refused = boundary::from_value::<NodeMutationRequest>(body(other));
        assert!(
            matches!(refused, Err(DecodeError::Schema { .. })),
            "{other}: the boundary took it"
        );
        assert!(
            serde_json::from_value::<NodeMutationRequest>(body(other)).is_err(),
            "{other}: the model alone took it"
        );
    }
}
