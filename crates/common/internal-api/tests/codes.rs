#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The internal error code enumeration of the document against the error model's tables: each code is a
//! public code or an internal code, and the internal-only ones decode into the generated model.

use std::str::FromStr;

use agentrun_error::{InternalCode, PublicCode};
use agentrun_internal_api::models::InternalErrorCode;
use agentrun_internal_api::validate;

fn is_public(text: &str) -> bool {
    PublicCode::from_str(text).is_ok()
}

#[test]
fn every_code_of_the_enumeration_is_a_known_code() {
    let codes = validate::enumeration("InternalErrorCode").unwrap();
    for code in codes {
        assert!(
            is_public(code) || InternalCode::from_str(code).is_ok(),
            "{code} is neither a public nor an internal code"
        );
        let decoded: InternalErrorCode = serde_json::from_value(serde_json::json!(code)).unwrap();
        assert_eq!(
            serde_json::to_value(decoded).unwrap(),
            serde_json::json!(code)
        );
    }
}

#[test]
fn the_internal_only_codes_are_internal_codes_without_a_public_text() {
    let codes = validate::enumeration("InternalErrorCode").unwrap();
    let internal_only: Vec<_> = codes.iter().filter(|c| !is_public(c)).collect();
    assert!(!internal_only.is_empty());
    for code in internal_only {
        assert!(InternalCode::from_str(code).is_ok(), "{code}");
    }
}

#[test]
fn a_code_outside_the_enumeration_is_refused() {
    let refused = serde_json::from_value::<InternalErrorCode>(serde_json::json!("maybe"));
    assert!(refused.is_err());
    let checked = validate::validate("InternalErrorCode", &serde_json::json!("maybe")).unwrap();
    assert!(checked.is_err());
}
