#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The present copies of an origin, as the API server reads them for a publishing node.

mod support;

use agentrun_artifact_format::ObjectName;
use agentrun_cp_store::logic;
use agentrun_identity::{CopyId, ObjectDigest, Uuid};
use serde_json::json;
use support::*;

fn name(seed: u8) -> ObjectName {
    ObjectName::Content(ObjectDigest::from_bytes([seed; 32]))
}

fn minted(seed: u8) -> CopyId {
    let mut bytes = [seed; 16];
    bytes[6] = 0x70;
    bytes[8] = 0x80;
    CopyId::from_uuid(Uuid::from_bytes(bytes))
}

#[tokio::test]
async fn the_api_server_reads_each_name_s_present_copy() {
    let h = Harness::new();
    let (a, b) = (name(1), name(2));
    let held = minted(3);
    let bound = [agentrun_internal_api::models::ObjectCopyRef {
        name: a.to_string(),
        copy: held.to_string(),
        new: Some(true),
    }];
    h.write(|tx| logic::copies::bind(tx, "o1", &bound, None, "art"))
        .unwrap();
    let path = "/internal/v1/origins/o1/present-copies";
    let body = json!({"names": [b.to_string(), a.to_string()]});
    let answer = h.post(path, API, body.clone()).await;
    assert_eq!(
        answer.expect(200),
        &json!({"copies": [
            {"name": b.to_string(), "copy": null},
            {"name": a.to_string(), "copy": held.to_string()},
        ]})
    );
    // Another origin holds no copy of it.
    let other = h
        .post("/internal/v1/origins/o2/present-copies", API, body.clone())
        .await;
    assert_eq!(other.expect(200)["copies"][1]["copy"], json!(null));
    for role in [COLLECTOR, ADMIN, SCRAPER] {
        h.post(path, role, body.clone())
            .await
            .refused(403, "forbidden");
    }
    h.post(path, API, json!({"names": []}))
        .await
        .refused(400, "invalid_request");
    h.post(path, API, json!({"names": ["sha256:00"]}))
        .await
        .refused(400, "invalid_request");
}
