#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The public document's models against the vectors and the error model: the error codes, the sandbox ID
//! grammar, and the split between requests (closed) and answers (open to added fields).

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::str::FromStr;

use agentrun_api::models;
use agentrun_api::validate::{self, Validated};
use agentrun_error::{InternalCode, PublicCode};
use serde_json::{Value, json};

fn vectors() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/vectors")
}

fn read(file: &str) -> Vec<Value> {
    let path = vectors().join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let items: Vec<Value> = serde_json::from_str(&text).unwrap();
    assert!(!items.is_empty(), "{file} holds no vector");
    items
}

#[test]
fn the_error_code_enumeration_is_the_public_code_table() {
    let vector: BTreeSet<String> = read("errors/codes.valid.json")
        .iter()
        .map(|row| row["code"].as_str().unwrap().to_owned())
        .collect();
    let document: BTreeSet<String> = validate::enumeration("ErrorCode")
        .unwrap()
        .iter()
        .map(|c| (*c).to_owned())
        .collect();
    let model: BTreeSet<String> = PublicCode::ALL
        .iter()
        .map(|c| c.as_str().to_owned())
        .collect();
    assert_eq!(document, vector);
    assert_eq!(document, model);
    for code in &vector {
        let decoded: models::ErrorCode = serde_json::from_value(json!(code)).unwrap();
        assert_eq!(serde_json::to_value(decoded).unwrap(), json!(code));
    }
}

#[test]
fn no_internal_only_code_is_a_public_code() {
    for code in InternalCode::ALL {
        let text = code.as_str();
        if PublicCode::from_str(text).is_ok() {
            continue;
        }
        assert!(
            serde_json::from_value::<models::ErrorCode>(json!(text)).is_err(),
            "{text}"
        );
        assert!(
            validate::validate("ErrorCode", &json!(text))
                .unwrap()
                .is_err(),
            "{text}"
        );
    }
}

#[test]
fn the_sandbox_id_schema_takes_the_identity_grammar() {
    for item in read("identity/sandbox-id.valid.json") {
        let text = &item["text"];
        assert_eq!(
            validate::validate("SandboxId", text),
            Some(Ok(())),
            "{text}"
        );
    }
    for item in read("identity/sandbox-id.invalid.json") {
        let text = &item["text"];
        let checked = validate::validate("SandboxId", text).unwrap();
        // A value past 128 bits has the grammar's shape; the identity decoder refuses it.
        if item["expect"]["refused"] == "out_of_range" {
            assert!(checked.is_ok(), "{text}");
        } else {
            assert!(checked.is_err(), "{text}");
        }
    }
}

#[test]
fn every_pattern_of_the_document_compiles() {
    assert!(validate::patterns_compile());
}

fn boot_create() -> Value {
    json!({
        "source": {"kind": "boot", "template": "t0a1b2c3/python@3", "vcpus": 2},
        "labels": {"team": "a"},
        "lifecycle": {"ttl_secs": 600, "on_expiry": "pause"},
    })
}

#[test]
fn a_create_request_decodes_and_encodes_back_unchanged() {
    let body = boot_create();
    assert_eq!(models::CreateSandboxRequest::validate(&body), Ok(()));
    let request: models::CreateSandboxRequest = serde_json::from_value(body.clone()).unwrap();
    assert_eq!(serde_json::to_value(request).unwrap(), body);
}

#[test]
fn a_restore_source_names_where_it_restores_from() {
    let body = json!({
        "source": {
            "kind": "restore",
            "from": {"kind": "snapshot", "snapshot": "art1-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3"},
            "template": "t0a1b2c3/python@3",
        },
    });
    assert_eq!(models::CreateSandboxRequest::validate(&body), Ok(()));
    let request: models::CreateSandboxRequest = serde_json::from_value(body.clone()).unwrap();
    assert!(matches!(
        request.source,
        models::CreateSource::RestoreSource(_)
    ));
    assert_eq!(serde_json::to_value(request).unwrap(), body);
}

#[test]
fn a_request_refuses_an_unknown_field_at_every_depth() {
    let mut top = boot_create();
    top["effective_network"] = json!({});
    let violation = models::CreateSandboxRequest::validate(&top).unwrap_err();
    assert_eq!(violation.at, "$.effective_network");
    assert!(serde_json::from_value::<models::CreateSandboxRequest>(top).is_err());

    let mut nested = boot_create();
    nested["source"]["extra"] = json!(1);
    assert!(models::CreateSandboxRequest::validate(&nested).is_err());
    assert!(serde_json::from_value::<models::CreateSandboxRequest>(nested).is_err());
}

#[test]
fn a_request_bound_is_the_schema_check_s() {
    let mut body = boot_create();
    body["lifecycle"]["ttl_secs"] = json!(604_801);
    let violation = models::CreateSandboxRequest::validate(&body).unwrap_err();
    assert_eq!(violation.at, "$.lifecycle.ttl_secs");
    // The model alone takes it: the schema check is what holds the bound.
    assert!(serde_json::from_value::<models::CreateSandboxRequest>(body).is_ok());
}

#[test]
fn an_answer_takes_a_field_a_later_minor_version_adds() {
    let answer = json!({
        "sandbox_id": "ar1-t0a1b2c3-0000000000000000000000001-n9x8y7w6",
        "ticket": "atk1.x",
        "expires_at_ms": 1_767_225_600_000_u64,
        "added_later": true,
    });
    assert_eq!(models::ConnectTicket::validate(&answer), Ok(()));
    assert!(serde_json::from_value::<models::ConnectTicket>(answer).is_ok());
}

#[test]
fn an_error_body_decodes() {
    let body = json!({
        "code": "create_outcome_ambiguous",
        "message": "an attempt is still unknown",
        "retryable": false,
        "request_id": "0190f1e2d3c47a5b8c6d7e8f90a1b2c3",
        "sandbox_ids": ["ar1-t0a1b2c3-0000000000000000000000001-n9x8y7w6"],
    });
    assert_eq!(models::ErrorBody::validate(&body), Ok(()));
    let decoded: models::ErrorBody = serde_json::from_value(body.clone()).unwrap();
    assert_eq!(decoded.code, models::ErrorCode::CreateOutcomeAmbiguous);
    assert_eq!(serde_json::to_value(decoded).unwrap(), body);
}

#[test]
fn a_uuid_is_32_lower_case_hex_digits_both_ways() {
    let text = "0190f1e2d3c47a5b8c6d7e8f90a1b2c3";
    let operation = models::Operation {
        operation_id: text.to_owned(),
        kind: models::OperationKind::Pause,
        state: models::OperationState::Running,
        revision: 1,
        resource: models::OperationResource {
            kind: models::operation_resource::Kind::Sandbox,
            id: "ar1-t0a1b2c3-0000000000000000000000001-n9x8y7w6".to_owned(),
        },
        ..models::Operation::default()
    };
    let value = serde_json::to_value(&operation).unwrap();
    assert_eq!(
        value["operation_id"], text,
        "the model writes the text it holds"
    );
    assert_eq!(models::Operation::validate(&value), Ok(()));
    let back: models::Operation = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(back, operation);
    for other in [
        "0190f1e2-d3c4-7a5b-8c6d-7e8f90a1b2c3",
        "0190F1E2D3C47A5B8C6D7E8F90A1B2C3",
        "{0190f1e2d3c47a5b8c6d7e8f90a1b2c3}",
        "urn:uuid:0190f1e2-d3c4-7a5b-8c6d-7e8f90a1b2c3",
        "0190f1e2d3c47a5b8c6d7e8f90a1b2c",
    ] {
        let mut value = value.clone();
        value["operation_id"] = json!(other);
        assert!(
            models::Operation::validate(&value).is_err(),
            "{other}: the schema takes another spelling"
        );
    }
    let mut body = json!({
        "code": "not_found",
        "message": "no",
        "retryable": false,
        "request_id": "0190f1e2-d3c4-7a5b-8c6d-7e8f90a1b2c3",
    });
    assert!(models::ErrorBody::validate(&body).is_err());
    body["request_id"] = json!(text);
    assert_eq!(models::ErrorBody::validate(&body), Ok(()));
}
