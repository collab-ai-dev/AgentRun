#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The node control body vectors: every valid body decodes into its generated model through the boundary
//! and encodes back unchanged; every invalid body is refused.

use std::path::PathBuf;

use agentrun_internal_api::boundary::{self, DecodeError};
use agentrun_internal_api::models;
use agentrun_internal_api::validate::{self, Validated};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

fn vectors() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/vectors")
}

struct Body {
    name: String,
    model: String,
    body: Value,
}

fn read(file: &str) -> Vec<Body> {
    let path = vectors().join(file);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let items: Vec<Value> = serde_json::from_str(&text).unwrap();
    assert!(!items.is_empty(), "{file} holds no vector");
    items
        .into_iter()
        .map(|item| Body {
            name: item["name"].as_str().unwrap().to_owned(),
            model: item["type"].as_str().unwrap().to_owned(),
            body: item["body"].clone(),
        })
        .collect()
}

fn through<T: Validated + DeserializeOwned + Serialize>(body: Value) -> Result<Value, DecodeError> {
    let model: T = boundary::from_value(body)?;
    Ok(serde_json::to_value(model).unwrap())
}

/// Decodes `body` as the model `name` through the boundary and encodes the model back.
fn decode(name: &str, body: Value) -> Result<Value, DecodeError> {
    match name {
        "NodeWarmKillRequest" => through::<models::NodeWarmKillRequest>(body),
        "NodeWarmListRequest" => through::<models::NodeWarmListRequest>(body),
        "NodeWarmListResponse" => through::<models::NodeWarmListResponse>(body),
        "ArchiveCommitAnswer" => through::<models::ArchiveCommitAnswer>(body),
        "ReplicaCommitAnswer" => through::<models::ReplicaCommitAnswer>(body),
        "OriginCopiesRequest" => through::<models::OriginCopiesRequest>(body),
        other => panic!("no generated model is wired for the vector type {other}"),
    }
}

/// Decodes `body` as the model `name` with serde alone, without the schema check.
fn decode_model_only(name: &str, body: Value) -> Result<(), serde_json::Error> {
    match name {
        "NodeWarmKillRequest" => {
            serde_json::from_value::<models::NodeWarmKillRequest>(body).map(drop)
        }
        "NodeWarmListRequest" => {
            serde_json::from_value::<models::NodeWarmListRequest>(body).map(drop)
        }
        "ArchiveCommitAnswer" => {
            serde_json::from_value::<models::ArchiveCommitAnswer>(body).map(drop)
        }
        "OriginCopiesRequest" => {
            serde_json::from_value::<models::OriginCopiesRequest>(body).map(drop)
        }
        other => panic!("no generated model is wired for the vector type {other}"),
    }
}

#[test]
fn every_valid_body_decodes_and_encodes_back_unchanged() {
    for item in read("node-control/bodies.valid.json") {
        let checked = validate::validate(&item.model, &item.body)
            .unwrap_or_else(|| panic!("{}: the document has no schema {}", item.name, item.model));
        assert_eq!(checked, Ok(()), "{}", item.name);
        let back = decode(&item.model, item.body.clone())
            .unwrap_or_else(|e| panic!("{}: refused: {e:?}", item.name));
        assert_eq!(
            back, item.body,
            "{}: the model does not encode back",
            item.name
        );
    }
}

#[test]
fn every_invalid_body_is_refused() {
    for item in read("node-control/bodies.invalid.json") {
        let checked = validate::validate(&item.model, &item.body)
            .unwrap_or_else(|| panic!("{}: the document has no schema {}", item.name, item.model));
        assert!(checked.is_err(), "{}: the schema accepted it", item.name);
        let refused = decode(&item.model, item.body.clone());
        assert!(
            matches!(refused, Err(DecodeError::Schema { .. })),
            "{}: the boundary accepted it",
            item.name
        );
    }
}

#[test]
fn the_models_alone_refuse_an_unknown_field_and_an_unknown_value() {
    let invalid = read("node-control/bodies.invalid.json");
    for name in ["an unknown field", "an unknown outcome"] {
        let item = invalid.iter().find(|i| i.name == name).unwrap();
        assert!(
            decode_model_only(&item.model, item.body.clone()).is_err(),
            "{name}: the model accepted it"
        );
    }
    // Patterns, lengths and counts are the schema check's: the model alone takes these.
    for name in [
        "a sandbox ID of another format",
        "a tenant of 9 characters",
        "no names",
    ] {
        let item = invalid.iter().find(|i| i.name == name).unwrap();
        assert!(
            decode_model_only(&item.model, item.body.clone()).is_ok(),
            "{name}"
        );
    }
}

#[test]
fn every_pattern_of_the_document_compiles() {
    assert!(validate::patterns_compile());
}

#[test]
fn every_vector_type_is_a_schema_of_the_document() {
    for file in [
        "node-control/bodies.valid.json",
        "node-control/bodies.invalid.json",
    ] {
        for item in read(file) {
            assert!(
                validate::NAMES.contains(&item.model.as_str()),
                "{}",
                item.model
            );
        }
    }
}
