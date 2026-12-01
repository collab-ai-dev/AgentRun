use agentrun_error::{ErrorExt, InternalCode, StatusCode};

use super::{DecodeError, from_slice};
use crate::models::{NodeWarmKillRequest, NodeWarmListResponse};

const SANDBOX: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";

#[test]
fn a_valid_body_decodes() {
    let body = format!(r#"{{"tenant_id":"t0a1b2c3","sandbox_id":"{SANDBOX}"}}"#);
    let request: NodeWarmKillRequest = from_slice(body.as_bytes()).unwrap();
    assert_eq!(request.tenant_id, "t0a1b2c3");
    assert_eq!(request.sandbox_id, SANDBOX);
}

#[test]
fn text_that_is_not_json_is_refused() {
    let error = from_slice::<NodeWarmKillRequest>(b"{").unwrap_err();
    assert!(matches!(error, DecodeError::Json { .. }), "{error:?}");
    assert!(error.violation().is_none());
}

#[test]
fn a_schema_refusal_names_the_path_and_the_rule() {
    let body = format!(r#"{{"tenant_id":"T0A1B2C3","sandbox_id":"{SANDBOX}"}}"#);
    let error = from_slice::<NodeWarmKillRequest>(body.as_bytes()).unwrap_err();
    let violation = error.violation().unwrap();
    assert_eq!(violation.at, "$.tenant_id");
    assert!(violation.rule.starts_with("does not match"), "{violation}");
    assert_eq!(
        error.status_code(),
        StatusCode::Internal(InternalCode::InvalidRequest)
    );
    assert!(!error.is_retryable());
    assert!(error.to_string().contains("NodeWarmKillRequest"), "{error}");
}

#[test]
fn a_path_names_the_item_below_a_list() {
    let body = br#"{"sandboxes":[{"sandbox_id":"x","ready_age_secs":1,"held_for_offer":false}],"truncated":false}"#;
    let error = from_slice::<NodeWarmListResponse>(body).unwrap_err();
    assert_eq!(error.violation().unwrap().at, "$.sandboxes[0].sandbox_id");
}

#[test]
fn an_unknown_field_is_refused_at_its_path() {
    let body = format!(r#"{{"tenant_id":"t0a1b2c3","sandbox_id":"{SANDBOX}","force":true}}"#);
    let error = from_slice::<NodeWarmKillRequest>(body.as_bytes()).unwrap_err();
    let violation = error.violation().unwrap();
    assert_eq!(violation.at, "$.force");
    assert_eq!(violation.rule, "unknown field");
}
