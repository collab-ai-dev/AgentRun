//! The owner claim against the `node/owner-lease.valid.json` vector.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;

use agentrun_vmm_ir::{OwnerClaim, OwnerKey};
use serde_json::Value;

#[test]
fn every_claim_verifies_or_is_refused_as_its_vector_says() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../fixtures/vectors/node/owner-lease.valid.json");
    let vector: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let mut key = [0u8; 32];
    hex::decode_to_slice(vector["key_hex"].as_str().unwrap(), &mut key).unwrap();
    let key = OwnerKey::from_bytes(key);
    let claims = vector["claims"].as_array().unwrap();
    assert_eq!(claims.len(), 3);
    for item in claims {
        let claim: OwnerClaim = serde_json::from_value(item["claim"].clone()).unwrap();
        let got = if claim.verify(&key).is_ok() {
            "verifies"
        } else {
            "refused"
        };
        assert_eq!(got, item["expect"].as_str().unwrap(), "{item}");
        // A claim re-serializes to the same object.
        assert_eq!(serde_json::to_value(&claim).unwrap(), item["claim"]);
    }
}
