#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Template registrations through a replica into a store: what each brings, and what it is asked
//! to show.

mod support;

use agentrun_artifact_format::{ArtifactKind, Blob, Manifest};
use agentrun_identity::{ArtifactId, ContentDigest, ObjectDigest, TenantId, Uuid};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use support::*;

/// The files every conversion of one public image makes.
const LAYER: &[u8] = b"the layer of a public image";
const CHAIN: &[u8] = b"the disk chain document over it";

/// One tenant's conversion: its objects at the origin, each under a copy of its own.
struct Conversion {
    body: Value,
    objects: Vec<(String, Vec<u8>)>,
}

fn conversion(tenant: TenantId, n: u128, layer: &[u8]) -> Conversion {
    let blob = |name: &str, bytes: &[u8]| Blob {
        name: name.to_owned(),
        digest: ObjectDigest::of_bytes(bytes),
        size: bytes.len() as u64,
        media_type: "application/octet-stream".to_owned(),
    };
    let manifest = Manifest {
        artifact_id: ArtifactId::new_v7(false, tenant),
        kind: ArtifactKind::Rootfs,
        parent: None,
        blobs: vec![blob("chain", CHAIN), blob("layer", LAYER)],
    }
    .freeze()
    .unwrap();
    let copy = |k: u128| {
        Uuid::from_bytes(u128::to_be_bytes(
            0x0190_f000_aaaa_7bbb_8ccc_0000_0000_0000 + n * 16 + k,
        ))
    };
    let [chain, own] = [(CHAIN, copy(1)), (LAYER, copy(2))].map(|(bytes, copy)| {
        let name = ContentDigest::of_bytes(bytes).to_string();
        json!({"name": name, "copy": copy.to_string().replace('-', "")})
    });
    let key = |object: &Value| {
        let text = |field: &str| object[field].as_str().unwrap().to_owned();
        format!("{}.{}", text("name"), text("copy"))
    };
    let objects = vec![(key(&chain), CHAIN.to_vec()), (key(&own), layer.to_vec())];
    let body = json!({
        "backend": "simulated",
        "manifest_digest": manifest.digest().to_string(),
        "manifest": serde_json::from_slice::<Value>(manifest.bytes()).unwrap(),
        "origin": "origin-a",
        "root": chain.clone(),
        "copies": [chain, own],
        "tools_release": "r2"
    });
    Conversion { body, objects }
}

async fn cell() -> (Cell, axum::Router) {
    let store = store_router();
    let release = json!({"images": [{
        "system": "linux", "architecture": "x86_64", "flavor": "plain", "digest": TOOLS_DIGEST,
        "size_bytes": 1, "format": "tools-erofs", "agent_wire": "1.2"
    }]});
    let path = "/internal/v1/tools-releases/r2";
    store_admin(&store, Method::PUT, path, release).await;
    (Cell::with(store.clone(), "").await, store)
}

/// Every node reads the origin, which holds `conversions`.
fn stored(cell: &Cell, conversions: &[&Conversion]) {
    for node in &cell.nodes {
        let objects = conversions.iter().flat_map(|c| c.objects.iter().cloned());
        *node.origin_objects.lock() = Some(objects.collect());
        node.objects_read.lock().clear();
    }
}

fn read(cell: &Cell) -> Vec<String> {
    let nodes = cell.nodes.iter();
    nodes.flat_map(|n| n.objects_read.lock().clone()).collect()
}

#[tokio::test]
async fn two_tenants_register_private_templates_of_one_public_image() {
    let (cell, _) = cell().await;
    let (acme, globex) = (cell.tenant(), cell.server.tenants()["globex"]);
    let (first, second) = (conversion(acme, 1, LAYER), conversion(globex, 2, LAYER));
    stored(&cell, &[&first, &second]);
    let made = register(&cell, acme, TENANT_TOKEN, &first).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    assert!(read(&cell).is_empty(), "nobody else holds what it names");
    let made = register(&cell, globex, OTHER_TOKEN, &second).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let mut asked = read(&cell);
    asked.sort();
    let mut shared = [CHAIN, LAYER].map(|b| ContentDigest::of_bytes(b).to_string());
    shared.sort();
    assert_eq!(asked, shared, "one read of each object both name");
    // The same registration again answers the version, and reads nothing.
    let again = register(&cell, globex, OTHER_TOKEN, &second).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.body);
    assert_eq!(read(&cell).len(), 2);
}

#[tokio::test]
async fn an_object_of_another_tenant_is_not_named_without_its_bytes() {
    let (cell, _) = cell().await;
    let (acme, globex) = (cell.tenant(), cell.server.tenants()["globex"]);
    let held = conversion(acme, 1, LAYER);
    let mut other = LAYER.to_vec();
    other[0] ^= 1;
    let false_bytes = conversion(globex, 2, &other);
    stored(&cell, &[&held, &false_bytes]);
    let made = register(&cell, acme, TENANT_TOKEN, &held).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    let refused = register(&cell, globex, OTHER_TOKEN, &false_bytes).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
    let message = refused.body["message"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    for word in ["tenant", "artifact", "belongs"] {
        assert!(!message.contains(word), "{message}");
    }
    // The copy that the other tenant's version binds is no copy the registration brings.
    let mut borrowed = conversion(globex, 3, LAYER);
    borrowed.body["copies"] = held.body["copies"].clone();
    borrowed.body["root"] = held.body["root"].clone();
    let refused = register(&cell, globex, OTHER_TOKEN, &borrowed).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.body);
    // No node answers: nothing is written, and the repeat works.
    let own = conversion(globex, 4, LAYER);
    for node in &cell.nodes {
        *node.origin_objects.lock() = None;
    }
    let later = register(&cell, globex, OTHER_TOKEN, &own).await;
    assert_eq!(
        later.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{}",
        later.body
    );
    stored(&cell, &[&own]);
    let made = register(&cell, globex, OTHER_TOKEN, &own).await;
    assert_eq!(made.status, StatusCode::CREATED, "{}", made.body);
    assert_eq!(made.body["version"], 1);
}

async fn register(cell: &Cell, owner: TenantId, token: &str, what: &Conversion) -> Reply {
    let path = format!("/v1/templates/{owner}/python");
    cell.call(Method::PUT, &path, Some(token), Some(what.body.clone()))
        .await
}
