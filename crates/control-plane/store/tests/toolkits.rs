#![allow(clippy::unwrap_used, clippy::expect_used)]

//! The toolkit list as a feed: what a read of it costs, and the revision that tells a reader
//! whether its copy carries a write.

mod support;

use agentrun_cp_store::backend::{Select, Value as Cell};
use agentrun_cp_store::logic::{artifacts, toolkits};
use agentrun_cp_store::schema::Table;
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
    let id = template_artifact(TENANT, 1);
    h.post("/internal/v1/artifacts", ADMIN, staging(1))
        .await
        .expect(201);
    let list = moved("a stage", None).await;
    assert_eq!(list["toolkits"][0]["state"], "building");
    let kit = digest("kit");
    let settled = json!({
        "operation_id": op(1).to_string(), "digest": kit, "size_bytes": 1,
        "origin_id": "o1", "origin": format!("objects/{kit}.{}", copy(&kit))
    });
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

/// Two stages at once each count the toolkits their tenant holds: the bound holds all the same.
#[tokio::test(flavor = "multi_thread")]
async fn stages_at_once_do_not_pass_the_tenant_s_bound() {
    let h = Harness::new();
    let answers = h.race(12, |racer, tx| {
        let stage = serde_json::from_value(staging(racer as u128 + 1)).unwrap();
        artifacts::stage(tx, &stage).map(drop)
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
