#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The present copies of an origin, as the API server reads them for a publishing node.

mod support;

use agentrun_artifact_format::ObjectName;
use agentrun_cp_store::backend::Clock;
use agentrun_cp_store::{StoreError, logic};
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

fn key_of(name: &str) -> String {
    format!("objects/{name}.{}", copy(name))
}

#[tokio::test]
async fn a_copy_the_origin_lost_is_answered_and_bound_no_more() {
    let h = Harness::new();
    let (owner, lost) = (TENANT, digest("startup-1"));
    let first = ready_startup(&h, owner, 1).await;
    let before = h.clock.now_ms();
    let present = json!({"names": [lost]});
    let ask = "/internal/v1/origins/o1/present-copies";
    let answer = h.post(ask, API, present.clone()).await;
    assert_eq!(answer.expect(200)["copies"][0]["copy"], copy(&lost));

    // Two nodes read it and find nothing: one change. A copy no record named changes nothing.
    let path = "/internal/v1/origins/o1/missing-copies";
    let never = key_of(&digest("never"));
    for (role, changed) in [(API, 1), (COLLECTOR, 0)] {
        let body = json!({"keys": [key_of(&lost), never]});
        let answer = h.post(path, role, body).await;
        assert_eq!(answer.expect(200), &json!({"lost": changed}));
    }
    let answer = h.post(ask, API, present.clone()).await;
    assert_eq!(answer.expect(200)["copies"][0]["copy"], json!(null));
    let reused = [agentrun_internal_api::models::ObjectCopyRef {
        name: lost.clone(),
        copy: copy(&lost),
        new: Some(false),
    }];
    let bind = |origin: &'static str, copies: &[agentrun_internal_api::models::ObjectCopyRef]| {
        h.write(|tx| logic::copies::bind(tx, origin, copies, None, "art"))
    };
    let refused = bind("o1", &reused).unwrap_err();
    assert!(
        matches!(refused, StoreError::StaleCopies { .. }),
        "{refused}"
    );

    // What was ready when the loss was found may name the lost copy.
    let list = "/internal/v1/origins/o1/lost-artifacts";
    let answer = h.get(list, ADMIN).await;
    let named = json!({"artifact_id": first, "tenant_id": owner, "objects": 1});
    assert_eq!(answer.expect(200)["artifacts"], json!([named]));
    // The next publication uploads the object again: its copy is answered, and what names it is
    // not among those that lack one.
    h.clock.set(before + 1_000);
    let again = agentrun_internal_api::models::ObjectCopyRef {
        name: lost.clone(),
        copy: minted(9).to_string(),
        new: Some(true),
    };
    bind("o1", &[again]).unwrap();
    let answer = h.post(ask, API, present).await;
    assert_eq!(
        answer.expect(200)["copies"][0]["copy"],
        minted(9).to_string()
    );
    assert_eq!(
        h.get(list, COLLECTOR).await.expect(200)["artifacts"],
        json!([named])
    );
    let elsewhere = "/internal/v1/origins/o2/lost-artifacts";
    assert_eq!(
        h.get(elsewhere, COLLECTOR).await.expect(200)["artifacts"],
        json!([])
    );

    for keys in [json!([]), json!(["objects/x"]), json!(["../objects/x.y"])] {
        h.post(path, API, json!({"keys": keys}))
            .await
            .refused(400, "invalid_request");
    }
    h.post(path, ADMIN, json!({"keys": [never]}))
        .await
        .refused(403, "forbidden");
}

#[tokio::test]
async fn the_copies_an_origin_must_hold_are_read_in_pages_in_the_order_of_their_keys() {
    let h = Harness::new();
    for n in 1..=3 {
        ready_startup(&h, TENANT, n).await;
    }
    let now = h.clock.now_ms();
    h.clock.set(now + 1_000);
    ready_startup(&h, TENANT, 4).await;
    let read = async |before: i64| {
        let (mut keys, mut after, mut pages) = (Vec::new(), String::new(), 0);
        loop {
            let path = format!("/internal/v1/origins/o1/copies?before={before}&limit=2{after}");
            let answer = h.get(&path, COLLECTOR).await;
            let page = answer.expect(200);
            for key in page["keys"].as_array().unwrap() {
                keys.push(key.as_str().unwrap().to_owned());
            }
            pages += 1;
            let Some(next) = page["next"].as_str() else {
                return (keys, pages);
            };
            after = format!("&after={next}");
        }
    };
    // Two objects and a root of each; the one that was committed later is not asked for.
    let (keys, pages) = read(now + 1).await;
    assert_eq!((keys.len(), pages), (9, 5));
    assert!(keys.is_sorted());
    assert!(keys.contains(&key_of(&digest("startup-3"))));
    assert!(!keys.contains(&key_of(&digest("startup-4"))));
    assert_eq!(read(now + 1_001).await.0.len(), 12);
    let missing = json!({"keys": [key_of(&digest("startup-1"))]});
    h.post("/internal/v1/origins/o1/missing-copies", COLLECTOR, missing)
        .await
        .expect(200);
    assert_eq!(read(now + 1).await.0.len(), 8);
    h.get("/internal/v1/origins/o1/copies?before=1", ADMIN)
        .await
        .refused(403, "forbidden");
}
