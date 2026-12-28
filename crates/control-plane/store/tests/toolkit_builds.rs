//! A tenant's toolkits: how many it holds, how a build settles, who may delete one, and which
//! images every node is told to hold.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_cp_store::backend::{Cond, Value as Stored};
use agentrun_cp_store::schema::Table;
use serde_json::{Value, json};
use support::cell::*;
use support::*;

const ARTIFACTS: &str = "/internal/v1/artifacts";
const OPERATIONS: &str = "/internal/v1/operations";
const TOOLKITS: &str = "/internal/v1/toolkits";

/// Starts the build `n` of `owner`; answers its toolkit.
async fn build(cell: &Cell, owner: &str, n: u128) -> Reply {
    let create = operation_of("toolkit_build", op(n), owner, &format!("kit-{n}"), "kit");
    cell.post(OPERATIONS, API, create).await
}

async fn built(cell: &Cell, owner: &str, n: u128) -> String {
    let made = build(cell, owner, n).await;
    let toolkit = &made.expect(201)["coordinator_plan"]["toolkit_build"]["request"]["toolkit"];
    let toolkit = toolkit.as_str().unwrap().to_owned();
    let lease = json!({"holder": "w1", "ttl_secs": 600});
    let path = format!("{OPERATIONS}/{}/lease", op(n));
    cell.post(&path, ADMIN, lease).await.expect(200);
    toolkit
}

/// Settles the build `n` with the image `seed`.
async fn settle(cell: &Cell, toolkit: &str, n: u128, seed: &str) -> Reply {
    let image = digest(seed);
    let body = toolkit_ready(n, &image, &copy(&image));
    cell.post(&format!("{TOOLKITS}/{toolkit}:ready"), ADMIN, body)
        .await
}

async fn delete(cell: &Cell, toolkit: &str, tenant: &str) -> Reply {
    cell.delete(&format!("{TOOLKITS}/{toolkit}?tenant_id={tenant}"), API)
        .await
}

async fn push(cell: &Cell, toolkit: &str, tenant: &str, pushed: bool) -> Reply {
    let path = format!("{TOOLKITS}/{toolkit}/distribution");
    let body = json!({"tenant_id": tenant, "pushed": pushed});
    cell.put(&path, API, body).await
}

/// The toolkit as every reader of the catalog sees it.
async fn listed(cell: &Cell, toolkit: &str) -> Value {
    let catalog = cell.get(TOOLKITS, API).await;
    let toolkits = catalog.expect(200)["toolkits"].as_array().unwrap().clone();
    let found = toolkits.into_iter().find(|t| t["id"] == toolkit);
    found.unwrap_or_default()
}

/// The images the nodes are told to hold.
async fn images(cell: &Cell) -> Vec<Value> {
    let pushed = cell.get(&format!("{TOOLKITS}/pushed"), ADMIN).await;
    let pushed = pushed.expect(200)["toolkits"].as_array().unwrap().iter();
    pushed.map(|t| t["digest"].clone()).collect()
}

async fn fail(cell: &Cell, n: u128, message: &str) {
    let error = json!({
        "code": "artifact_unavailable", "message": message, "retryable": false,
        "request_id": op(77).to_string()
    });
    let path = format!("{OPERATIONS}/{}/failure", op(n));
    let failed = cell.post(&path, ADMIN, json!({"error": error})).await;
    assert_eq!(failed.expect(200)["status"], "failed");
}

#[tokio::test]
async fn a_settled_toolkit_keeps_its_image_until_it_is_deleted() {
    let cell = Cell::new().await;
    let toolkit = built(&cell, TENANT, 1).await;
    let building = listed(&cell, &toolkit).await;
    assert_eq!(building["state"], "building");
    assert_eq!(building.get("digest"), None);
    let ready = settle(&cell, &toolkit, 1, "image").await;
    let ready = ready.expect(200).clone();
    assert_eq!(cell.operation_now(op(1)).await["status"], "completed");
    assert_eq!(
        settle(&cell, &toolkit, 1, "image").await.expect(200),
        &ready
    );
    let other = settle(&cell, &toolkit, 1, "another").await;
    other.refused(409, "lifecycle_conflict");
    let kept = listed(&cell, &toolkit).await;
    assert_eq!(kept["digest"], digest("image"));
    assert_eq!(kept["size_bytes"], 4096);

    let objects = [digest("image"), digest("another")];
    let reached = async || cell.reached("o1", &objects).await.len();
    assert_eq!(reached().await, 1);
    let deleted = delete(&cell, &toolkit, TENANT).await.expect(200).clone();
    assert_eq!(deleted["state"], "deleted");
    assert_eq!(listed(&cell, &toolkit).await, Value::Null);
    // A start that began before may mount it for an hour more.
    cell.clock.advance(3_600_001);
    assert_eq!(reached().await, 0);
    assert_eq!(delete(&cell, &toolkit, TENANT).await.expect(200), &deleted);
}

/// The guest in the archive mounts it, and its resume on a node that does not hold the image
/// reads it from the origin.
#[tokio::test]
async fn an_image_an_archive_names_outlives_its_toolkit() {
    let cell = Cell::new().await;
    let toolkit = built(&cell, TENANT, 1).await;
    settle(&cell, &toolkit, 1, "image").await.expect(200);
    let image = digest("image");
    let sb = sandbox(TAG_A, 1);
    let mut body = Commit::new(&sb, 0, 2).body(&cell.a);
    let artifact = &mut body["commit"]["artifact"];
    let list = |value: &mut Value, item: Value| value.as_array_mut().unwrap().push(item);
    list(&mut artifact["object_digests"], json!(image));
    let bound = json!({"name": image, "copy": copy(&image), "new": false});
    list(&mut artifact["copies"], bound);
    artifact["object_count"] = json!(3);
    assert_eq!(cell.commit(body).await, "committed");
    let checkpoint = Commit::new(&sb, 0, 2).artifact_id();

    delete(&cell, &toolkit, TENANT).await.expect(200);
    cell.clock.advance(3_600_001);
    let reached = async || cell.reached("o1", std::slice::from_ref(&image)).await.len();
    assert_eq!(reached().await, 1);
    let expect = json!({"kind": "archived", "artifact_id": checkpoint, "tenancy": "0"});
    cell.command(&sb, killed(expect, 3)).await.expect(200);
    cell.clock.advance(3_600_001);
    assert_eq!(reached().await, 0, "nobody mounts it any more");
}

#[tokio::test]
async fn a_failed_toolkit_gives_its_place_back_and_says_why() {
    let cell = Cell::new().await;
    let other = tenant(&cell, "globex").await;
    let mut kits = Vec::new();
    for n in 1..=5 {
        kits.push(built(&cell, TENANT, n).await);
    }
    build(&cell, TENANT, 6).await.refused(429, "quota_exceeded");
    built(&cell, &other, 7).await;
    fail(&cell, 1, "the source answered 404").await;
    let failed = listed(&cell, &kits[0]).await;
    assert_eq!(failed["state"], "failed");
    assert_eq!(failed["error"], "the source answered 404");
    built(&cell, TENANT, 8).await;
    build(&cell, TENANT, 9).await.refused(429, "quota_exceeded");
    delete(&cell, &kits[0], TENANT).await.expect(200);
    assert_eq!(listed(&cell, &kits[0]).await, Value::Null);
}

#[tokio::test]
async fn a_toolkit_is_deleted_by_its_owner_as_a_toolkit() {
    let cell = Cell::new().await;
    let other = tenant(&cell, "globex").await;
    let toolkit = built(&cell, TENANT, 1).await;
    let building = delete(&cell, &toolkit, TENANT).await;
    building.refused(409, "lifecycle_conflict");
    settle(&cell, &toolkit, 1, "image").await.expect(200);
    let before = listed(&cell, &toolkit).await;
    let theirs = delete(&cell, &toolkit, &other).await;
    theirs.refused(404, "not_found");
    let path = format!("{ARTIFACTS}/{toolkit}?tenant_id={TENANT}");
    let as_a_snapshot = cell.delete(&path, API).await;
    as_a_snapshot.refused(404, "not_found");
    assert_eq!(listed(&cell, &toolkit).await, before);
}

/// Every node of the cell holds what is pushed, so the cell bounds it and no tenant takes it all.
#[tokio::test]
async fn the_cell_pushes_a_bounded_number_of_toolkits() {
    let cell = Cell::new().await;
    let mut of_tenants = Vec::new();
    let mut n = 0;
    for t in 0..13 {
        let owner = tenant(&cell, &format!("t{t}")).await;
        for _ in 0..5 {
            n += 1;
            let toolkit = built(&cell, &owner, n).await;
            settle(&cell, &toolkit, n, &format!("image-{n}"))
                .await
                .expect(200);
            of_tenants.push((owner.clone(), toolkit));
        }
    }
    let (late, first) = (of_tenants[64].clone(), of_tenants[0].clone());
    for (owner, toolkit) in &of_tenants[..64] {
        push(&cell, toolkit, owner, true).await.expect(200);
    }
    let full = push(&cell, &late.1, &late.0, true).await;
    full.refused(429, "quota_exceeded");
    assert_eq!(images(&cell).await.len(), 64);
    let again = push(&cell, &first.1, &first.0, true).await;
    assert_eq!(again.expect(200)["pushed"], true);
    push(&cell, &first.1, &first.0, false).await.expect(200);
    let left = images(&cell).await;
    assert_eq!(left.len(), 63);
    assert!(!left.contains(&json!(digest("image-1"))));
    push(&cell, &late.1, &late.0, true).await.expect(200);
    assert_eq!(images(&cell).await.len(), 64);
}

#[tokio::test]
async fn a_toolkit_is_pushed_from_the_moment_its_image_is_there() {
    let cell = Cell::new().await;
    let toolkit = built(&cell, TENANT, 1).await;
    let asked = push(&cell, &toolkit, TENANT, true).await;
    assert_eq!(asked.expect(200)["pushed"], true);
    assert!(images(&cell).await.is_empty());
    settle(&cell, &toolkit, 1, "image").await.expect(200);
    assert_eq!(images(&cell).await, [json!(digest("image"))]);
    let failing = built(&cell, TENANT, 2).await;
    push(&cell, &failing, TENANT, true).await.expect(200);
    fail(&cell, 2, "no source").await;
    assert_eq!(listed(&cell, &failing).await["pushed"], false);
    let failed = push(&cell, &failing, TENANT, true).await;
    failed.refused(409, "lifecycle_conflict");
    assert_eq!(images(&cell).await.len(), 1);
}

#[tokio::test]
async fn a_stage_names_a_toolkit_s_fields_for_a_toolkit_and_for_nothing_else() {
    let cell = Cell::new().await;
    let fields = json!({"owner": {"uid": 0, "gid": 0}, "pushed": false});
    let bare = stage(&template_artifact(TENANT, 1), op(1), "toolkit");
    let mut dressed = stage(&template_artifact(TENANT, 2), op(2), "snapshot");
    dressed["toolkit"] = fields;
    for body in [bare, dressed] {
        let answer = cell.post(ARTIFACTS, ADMIN, body.clone()).await;
        answer.refused(400, "invalid_request");
        let id = body["artifact_id"].as_str().unwrap();
        assert_eq!(cell.record(id).await, Value::Null);
    }
    // A build that nobody ends would hold one of its tenant's places for ever.
    let mut endless = operation_of("toolkit_build", op(3), TENANT, "kit-3", "kit");
    endless["deadline"] = Value::Null;
    let answer = cell.post(OPERATIONS, API, endless).await;
    answer.refused(400, "invalid_request");
    let kits = [Cond::Eq("kind", Stored::text("toolkit"))];
    assert_eq!(
        cell.read(|tx| tx.count(Table::Artifacts, &kits)).unwrap(),
        0
    );
}

/// What a source's name may be is what a node's resolver is asked for: a DNS name, and no more.
#[tokio::test]
async fn a_toolkit_s_source_is_a_dns_name() {
    let cell = Cell::new().await;
    let hosts = format!("{TOOLKITS}/hosts");
    let install = async |names: Value| {
        let body = json!({"hosts": names});
        cell.put(&hosts, ADMIN, body).await
    };
    let kept = async || {
        let catalog = cell.get(TOOLKITS, API).await;
        catalog.expect(200)["hosts"].clone()
    };
    install(json!(["tools.example.com"])).await.expect(200);
    for name in [
        "*.example.com",
        "10.0.0.1:8080",
        "Tools.example.com",
        "https://tools.example.com",
        "",
    ] {
        let answer = install(json!(["good.example.com", name])).await;
        answer.refused(400, "invalid_request");
        assert_eq!(kept().await, json!(["tools.example.com"]), "{name:?}");
    }
    let one = install(json!(["b.example.com", "a.example.com"])).await;
    let sorted = json!(["a.example.com", "b.example.com"]);
    assert_eq!(one.expect(200)["hosts"], sorted);
    assert_eq!(kept().await, sorted);
}
