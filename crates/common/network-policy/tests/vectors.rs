//! The policy documents of `network-policy/documents.{valid,invalid}.json`: canonical bytes,
//! digests and refusals.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use agentrun_error::{ErrorExt, PublicCode, StatusCode};
use agentrun_network_policy::{CanonicalPolicy, PolicyDigest, PolicyDocument};
use serde_json::Value;

fn vectors() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../fixtures/vectors")
}

fn load(name: &str) -> Vec<Value> {
    let path = vectors().join("network-policy").join(name);
    let text = std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_slice(&text).unwrap()
}

#[test]
fn every_valid_document_has_its_canonical_bytes_and_digest() {
    let items = load("documents.valid.json");
    assert!(!items.is_empty());
    for item in &items {
        let json = serde_json::to_vec(&item["document"]).unwrap();
        let expected_hex = item["canonical_hex"].as_str().unwrap();
        let expected_digest: PolicyDigest = item["digest"].as_str().unwrap().parse().unwrap();

        let document = PolicyDocument::from_json(&json).unwrap();
        let bytes = document.canonical_bytes();
        assert_eq!(hex::encode(bytes.as_bytes()), expected_hex, "{item}");
        assert_eq!(bytes.digest(), expected_digest, "{item}");
        assert_eq!(
            document.digest().to_string(),
            item["digest"].as_str().unwrap()
        );
        assert_eq!(document.encoded_len(), bytes.len());

        // The canonical bytes decode to the same document, checked against the digest.
        let raw = hex::decode(expected_hex).unwrap();
        let decoded =
            CanonicalPolicy::from_canonical_bytes_checked(&raw, &expected_digest).unwrap();
        assert_eq!(decoded.document(), &document);
        assert_eq!(decoded.digest(), &expected_digest);

        // The normalized document, serialized again, normalizes to itself.
        let normalized = serde_json::to_vec(&document).unwrap();
        let again = PolicyDocument::from_json(&normalized).unwrap();
        assert_eq!(again, document);
        assert_eq!(again.canonical_bytes(), bytes);
    }
}

#[test]
fn every_invalid_document_is_refused() {
    let items = load("documents.invalid.json");
    assert!(!items.is_empty());
    for item in &items {
        assert_eq!(item["expect"], "refused");
        let json = serde_json::to_vec(&item["document"]).unwrap();
        let Err(error) = PolicyDocument::from_json(&json) else {
            panic!("accepted an invalid document: {item}");
        };
        assert_eq!(
            error.status_code(),
            StatusCode::Public(PublicCode::InvalidRequest.answer()),
            "{error:?}"
        );
    }
}

#[test]
fn a_digest_other_than_the_contents_is_refused() {
    let items = load("documents.valid.json");
    let first = hex::decode(items[0]["canonical_hex"].as_str().unwrap()).unwrap();
    let other: PolicyDigest = items[1]["digest"].as_str().unwrap().parse().unwrap();
    assert!(CanonicalPolicy::from_canonical_bytes_checked(&first, &other).is_err());
}
