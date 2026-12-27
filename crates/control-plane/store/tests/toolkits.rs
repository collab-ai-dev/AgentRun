#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The toolkit list as a feed: what a read of it costs, and the revision that tells a reader
//! whether its copy carries a write.

mod support;

use agentrun_cp_store::backend::{Lock, Select, Value as Cell};
use agentrun_cp_store::error::Refusal;
use agentrun_cp_store::logic::{Pushed, artifacts, toolkits};
use agentrun_cp_store::schema::Table;
use agentrun_internal_api::models::{StoreToolkitState, ToolkitPushRequest};
use axum::http::Method;
use serde_json::{Value, json};
use support::*;

const LIST: &str = "/internal/v1/toolkits";

fn staging(n: u128) -> Value {
    json!({
        "artifact_id": template_artifact(TENANT, n), "tenant_id": TENANT, "created_by": "api",
        "kind": "toolkit", "parent_id": null, "operation_id": op(n).to_string(),
        "toolkit": {"owner": {"uid": 0, "gid": 0}, "pushed": false}
    })
}

/// The epoch and the revision a list's tag names.
fn mark(text: &str) -> (String, u64) {
    let (epoch, revision) = text.trim_matches('"').split_once('.').unwrap();
    (epoch.to_owned(), revision.parse().unwrap())
}

fn revision(reply: &Reply) -> u64 {
    let header = &reply.headers["agentrun-toolkit-revision"];
    header.to_str().unwrap().parse().unwrap()
}

#[tokio::test]
async fn a_list_that_has_not_changed_answers_no_list() {
    let h = Harness::new();
    let read = async |tag: &str| {
        let held = [("if-none-match", tag)];
        h.call_with(Method::GET, LIST, Some(API), None, &held).await
    };
    // The next list's revision, once it is seen that the one held is answered no more.
    let empty = h.get(LIST, API).await;
    assert_eq!(empty.expect(200)["revision"], 0);
    let epoch = mark(empty.headers["etag"].to_str().unwrap()).0;
    let mut held = 0;
    let mut moved = async |what: &str, by: Option<u64>| {
        let list = read(&format!("\"{epoch}.{held}\"")).await;
        let next = list.expect(200)["revision"].as_u64().unwrap();
        assert!(next > held, "{what}: {next}");
        if let Some(by) = by {
            assert_eq!(next, by, "{what} names the list that carries it");
        }
        let tag = list.headers["etag"].to_str().unwrap().to_owned();
        assert_eq!(tag, format!("\"{epoch}.{next}\""));
        // The same revision of another history of the database is another list.
        read(&format!("\"other.{next}\"")).await.expect(200);
        let again = read(&tag).await;
        assert_eq!(*again.expect(304), Value::Null);
        held = next;
        list.body
    };
    let hosts = json!({"hosts": ["registry.example"]});
    let put = h.put("/internal/v1/toolkits/hosts", ADMIN, hosts).await;
    moved("the hosts", Some(revision(&put))).await;
    let id = toolkit_build(&h, 1).await;
    let list = moved("a stage", None).await;
    assert_eq!(list["toolkits"][0]["state"], "building");
    let kit = digest("kit");
    let settled = toolkit_ready(1, &kit, &copy(&kit));
    let path = format!("{LIST}/{id}:ready");
    let ready = h.post(&path, ADMIN, settled.clone()).await;
    moved("a build's end", Some(revision(&ready))).await;
    // The same call again changes nothing, and names the list that holds what it answers.
    let again = h.post(&path, ADMIN, settled).await;
    assert_eq!(revision(&again), revision(&ready));
    let push = json!({"tenant_id": TENANT, "pushed": true});
    let path = format!("{LIST}/{id}/distribution");
    let pushed = h.put(&path, API, push).await;
    let list = moved("a push", Some(revision(&pushed))).await;
    assert_eq!(list["toolkits"][0]["pushed"], true);
    let deleted = h
        .delete(&format!("{LIST}/{id}?tenant_id={TENANT}"), API)
        .await;
    let list = moved("a delete", Some(revision(&deleted))).await;
    assert_eq!(list["toolkits"], json!([]));
}

#[tokio::test]
async fn the_list_reads_the_toolkits_it_answers_and_no_other_artifact() {
    let h = Harness::new();
    h.post("/internal/v1/artifacts", ADMIN, staging(1))
        .await
        .expect(201);
    ready_startup(&h, TENANT, 9).await;
    h.write(|tx| {
        let rows = tx.select(&Select::from(Table::Artifacts))?;
        let of = |kind: &str| {
            let row = rows.iter().find(|row| row.text("kind").unwrap() == kind);
            row.unwrap().clone()
        };
        let (kit, other) = (of("toolkit"), of("snapshot"));
        let mut more = Vec::new();
        for n in 0..3_000 {
            let mut row = if n < 1_000 { &kit } else { &other }.clone();
            row.set("artifact_id", format!("art1-{TENANT}-{n:04}"))?;
            // Half of the toolkits are deleted ones an origin still holds.
            if n < 500 {
                row.set("state", "deleting")?;
            }
            more.push(row);
        }
        tx.insert_all(Table::Artifacts, &more)
    })
    .unwrap();
    let (list, reads) = counted(&h, toolkits::catalog);
    assert_eq!(list.toolkits.len(), 501);
    assert_eq!(reads.rows["artifacts"], 501);
    let what = "the epoch, the revision, the toolkits, the hosts";
    assert_eq!(reads.statements, 4, "{what}");
}

/// What a stage of `tenant`'s toolkit `n` answers under the budgets `limits`, the flag `pushed` of
/// its publication.
fn publish(h: &Harness, tenant: &str, n: u128, pushed: bool, limits: Pushed) -> Option<Refusal> {
    let mut body = staging(n);
    body["artifact_id"] = json!(template_artifact(tenant, n));
    body["tenant_id"] = json!(tenant);
    body["toolkit"]["pushed"] = json!(pushed);
    let stage = serde_json::from_value(body).unwrap();
    let staged = h.write(|tx| artifacts::stage(tx, &stage, limits).map(drop));
    staged.err().map(|error| error.refusal().unwrap())
}

/// Settles `tenant`'s toolkit `n` as built, with the image `digest` of `size` bytes.
fn built(h: &Harness, tenant: &str, n: u128, digest: &str, size: u64) {
    h.write(|tx| {
        let id = template_artifact(tenant, n);
        let mut kit = artifacts::load(tx, &id, Lock::Update, false)?.unwrap();
        let body = kit.record.toolkit.as_mut().unwrap();
        (body.digest, body.size_bytes) = (Some(digest.to_owned()), Some(size));
        kit.toolkit_state = Some(StoreToolkitState::Ready);
        artifacts::save(tx, &mut kit, false)
    })
    .unwrap();
}

/// A publication that asks for its image on every node is held to the budgets that hold the flag
/// of a toolkit that is there.
#[tokio::test]
async fn a_publication_that_is_pushed_has_room_in_the_cell_s_budgets_or_is_refused() {
    const FULL: Option<Refusal> = Some(Refusal::QuotaExceeded);
    const MIB: u64 = 1 << 20;
    let h = Harness::new();
    let tenants = ["t0a1b2c3", "t0a1b2c4", "t0a1b2c5", "t0a1b2c6"];
    let limits = Pushed {
        per_tenant: 2,
        total: 4,
        total_bytes: 100 * MIB,
    };
    let publish = |tenant: usize, n, pushed| publish(&h, tenants[tenant], n, pushed, limits);
    // Of one tenant: two that are still built take its room, and one that is not pushed needs none.
    assert_eq!(publish(0, 1, true), None);
    assert_eq!(publish(0, 2, true), None);
    assert_eq!(publish(0, 3, true), FULL);
    assert_eq!(publish(0, 3, false), None);
    // The flag of that one, set later, has the same answer.
    let push = |tenant: usize, n, limits| {
        let request = ToolkitPushRequest {
            tenant_id: tenants[tenant].to_owned(),
            pushed: true,
        };
        let id = template_artifact(tenants[tenant], n);
        let answer = h.write(|tx| toolkits::distribute(tx, &id, &request, limits).map(drop));
        answer.err().map(|error| error.refusal().unwrap())
    };
    assert_eq!(push(0, 3, limits), FULL);
    // Of the cell.
    assert_eq!(publish(1, 4, true), None);
    assert_eq!(publish(1, 5, true), None);
    assert_eq!(publish(2, 6, true), FULL);
    assert_eq!(publish(2, 6, false), None);
    // One image counts once, whoever names it: a toolkit with a digest that is pushed already
    // fits, and what it does not take is room for another.
    let shared = digest("shared");
    built(&h, tenants[0], 1, &shared, 4 * MIB);
    built(&h, tenants[2], 6, &shared, 4 * MIB);
    assert_eq!(push(2, 6, limits), None);
    assert_eq!(publish(3, 7, true), FULL);
    built(&h, tenants[1], 4, &shared, 4 * MIB);
    assert_eq!(publish(3, 7, true), None);
    // A build that failed gives its room back, and so does a delete.
    assert_eq!(publish(3, 8, true), FULL);
    h.write(|tx| {
        let id = template_artifact(tenants[3], 7);
        let mut kit = artifacts::load(tx, &id, Lock::Update, false)?.unwrap();
        toolkits::settle_failed(tx, &mut kit, "mkfs failed")
    })
    .unwrap();
    assert_eq!(publish(3, 8, true), None);
    assert_eq!(publish(3, 9, true), FULL);
    built(&h, tenants[3], 8, &digest("other"), 4 * MIB);
    h.write(|tx| toolkits::delete(tx, &template_artifact(tenants[3], 8), tenants[3]))
        .unwrap();
    assert_eq!(publish(3, 9, true), None);

    // By bytes: one that is still built counts at the largest size, and at its own once built.
    let h = Harness::new();
    let limits = Pushed {
        per_tenant: 8,
        total: 64,
        total_bytes: 45 * MIB,
    };
    let publish = |tenant: usize, n| self::publish(&h, tenants[tenant], n, true, limits);
    assert_eq!(publish(0, 1), None);
    assert_eq!(publish(0, 2), None);
    assert_eq!(publish(1, 3), FULL);
    built(&h, tenants[0], 1, &digest("small"), 5 * MIB);
    assert_eq!(publish(1, 3), None);
    assert_eq!(publish(1, 4), FULL);
}

/// Two stages at once each count the toolkits their tenant holds: the bound holds all the same.
#[tokio::test(flavor = "multi_thread")]
async fn stages_at_once_do_not_pass_the_tenant_s_bound() {
    let h = Harness::new();
    let answers = h.race(12, |racer, tx| {
        let stage = serde_json::from_value(staging(racer as u128 + 1)).unwrap();
        artifacts::stage(tx, &stage, Pushed::default()).map(drop)
    });
    let staged = answers.iter().filter(|answer| answer.is_ok()).count() as i64;
    assert_eq!(staged, artifacts::TOOLKITS_PER_TENANT);
    let rows = h
        .read(|tx| {
            let mut all = Select::from(Table::Artifacts);
            all.filter = vec![agentrun_cp_store::backend::Cond::Eq(
                "kind",
                Cell::text("toolkit"),
            )];
            tx.select(&all)
        })
        .unwrap();
    assert_eq!(rows.len() as i64, staged);
}
