//! An artifact's record: who may read it, what a transition to ready must bring, and what the
//! record keeps when its row is written.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use agentrun_cp_store::backend::{Lock, Value as Stored};
use agentrun_cp_store::logic::artifacts;
use agentrun_cp_store::schema::Table;
use serde_json::{Value, json};
use support::cell::*;
use support::*;

const ARTIFACTS: &str = "/internal/v1/artifacts";
const TEMPLATES: &str = "/internal/v1/templates";

/// Stages and seals the snapshot `n` of `owner`.
async fn sealed(cell: &Cell, owner: &str, n: u128) -> String {
    let id = template_artifact(owner, n);
    let mut staged = stage(&id, op(n), "snapshot");
    staged["tenant_id"] = json!(owner);
    cell.post(ARTIFACTS, ADMIN, staged).await.expect(201);
    cell.post(
        &format!("{ARTIFACTS}/{id}:seal"),
        ADMIN,
        seal(op(n), &cell.a),
    )
    .await
    .expect(200);
    id
}

async fn make_ready(cell: &Cell, id: &str, body: Value) -> Reply {
    cell.post(&format!("{ARTIFACTS}/{id}:ready"), ADMIN, body)
        .await
}

/// A sealed artifact that no transition made ready.
async fn is_still_sealed(cell: &Cell, id: &str) {
    let record = cell.record(id).await;
    assert_eq!(record["state"], "sealed");
    for field in ["manifest", "manifest_digest", "vcpus", "memory_chain"] {
        assert_eq!(record[field], Value::Null, "{field}");
    }
    assert_eq!(record["object_digests"], json!([]));
    assert_eq!(record["durable_locations"], json!([]));
}

/// The ready transition of a checkpoint with a memory and a disk chain.
fn chained(id: &str, n: u128) -> Value {
    let mut body = ready(id, op(n), &format!("chained-{n}"));
    for field in ["memory_chain", "rootfs_chain"] {
        let document = digest(field);
        body[field] = json!({"document_digest": document});
        push(&mut body, &document);
    }
    body["object_count"] = json!(4);
    body
}

/// Adds an object of its own to a transition.
fn push(body: &mut Value, name: &str) {
    let entry = json!({"name": name, "copy": copy(name), "new": true});
    body["copies"].as_array_mut().unwrap().push(entry);
    let objects = body["object_digests"].as_array_mut().unwrap();
    objects.push(json!(name));
}

/// Two answers to which memory, disk or shape a checkpoint has would be two different guests.
#[tokio::test]
async fn a_ready_checkpoint_is_ready_with_one_memory_one_disk_and_one_shape() {
    let cell = Cell::new().await;
    let id = sealed(&cell, TENANT, 1).await;
    let body = chained(&id, 1);
    let made = make_ready(&cell, &id, body.clone()).await;
    let made = made.expect(200)["record"].clone();
    for field in [
        "memory_chain",
        "rootfs_chain",
        "vcpus",
        "mem_mib",
        "disk_mib",
    ] {
        assert_eq!(made[field], body[field], "{field}");
    }
    let again = make_ready(&cell, &id, body.clone()).await;
    assert_eq!(again.expect(200)["record"], made);
    let other = json!({"document_digest": digest("another")});
    for (field, value) in [
        ("memory_chain", other.clone()),
        ("memory_chain", Value::Null),
        ("rootfs_chain", other),
        ("rootfs_chain", Value::Null),
        ("vcpus", json!(4)),
        ("mem_mib", json!(2048)),
        ("disk_mib", json!(8192)),
        ("vcpus", Value::Null),
    ] {
        let mut told_otherwise = body.clone();
        told_otherwise[field] = value;
        let answer = make_ready(&cell, &id, told_otherwise).await;
        assert_eq!(answer.status.as_u16(), 409, "{field}: {:#}", answer.body);
        assert_eq!(cell.record(&id).await, made, "{field}");
    }
}

#[tokio::test]
async fn a_snapshot_is_ready_only_with_its_whole_shape() {
    let cell = Cell::new().await;
    let id = sealed(&cell, TENANT, 1).await;
    let shaped = |vcpus: Value, memory: Value, disk: Value| {
        let mut body = ready(&id, op(1), "shape");
        body["vcpus"] = vcpus;
        body["mem_mib"] = memory;
        body["disk_mib"] = disk;
        body
    };
    let none = Value::Null;
    for (vcpus, memory, disk) in [
        (none.clone(), none.clone(), none.clone()),
        (json!(2), none.clone(), json!(4096)),
        (none.clone(), json!(1024), json!(4096)),
        (json!(2), json!(1024), none),
        (json!(0), json!(1024), json!(4096)),
        (json!(2), json!(0), json!(4096)),
        (json!(2), json!(1024), json!(0)),
    ] {
        let answer = make_ready(&cell, &id, shaped(vcpus, memory, disk)).await;
        answer.refused(400, "invalid_request");
        is_still_sealed(&cell, &id).await;
    }
    let whole = shaped(json!(2), json!(1024), json!(4096));
    let made = make_ready(&cell, &id, whole).await;
    let made = &made.expect(200)["record"];
    assert_eq!(made["vcpus"], 2);
    assert_eq!(made["mem_mib"], 1024);
    assert_eq!(made["disk_mib"], 4096);
}

#[tokio::test]
async fn a_sealed_artifact_takes_the_manifest_that_is_its_own() {
    let cell = Cell::new().await;
    let id = sealed(&cell, TENANT, 1).await;
    is_still_sealed(&cell, &id).await;
    let other = template_artifact(TENANT, 2);
    for (what, artifact, kind) in [
        ("another artifact's", other.as_str(), "snapshot"),
        ("another kind's", id.as_str(), "rootfs"),
    ] {
        let mut body = ready(&id, op(1), "own");
        let (theirs, digest) = manifest(artifact, kind, "own");
        body["manifest"] = theirs;
        body["manifest_digest"] = json!(digest);
        let answer = make_ready(&cell, &id, body).await;
        assert_eq!(answer.status.as_u16(), 400, "{what}: {:#}", answer.body);
        is_still_sealed(&cell, &id).await;
    }
    let mut forged = ready(&id, op(1), "own");
    forged["manifest_digest"] = json!(digest("another"));
    let answer = make_ready(&cell, &id, forged).await;
    answer.refused(400, "invalid_request");
    is_still_sealed(&cell, &id).await;
    let own = ready(&id, op(1), "own");
    let made = make_ready(&cell, &id, own.clone()).await;
    let made = &made.expect(200)["record"];
    assert_eq!(made["manifest_digest"], own["manifest_digest"]);
    assert_eq!(made["manifest"]["blobs"], own["manifest"]["blobs"]);
}

/// What no record names is collected, and the checkpoint would restore no more.
#[tokio::test]
async fn a_ready_checkpoint_names_every_object_that_its_restore_reads() {
    let cell = Cell::new().await;
    let id = sealed(&cell, TENANT, 1).await;
    let whole = chained(&id, 1);
    let without = |i: usize| {
        let mut body = whole.clone();
        body["object_digests"].as_array_mut().unwrap().remove(i);
        body["copies"].as_array_mut().unwrap().remove(i);
        body["object_count"] = json!(3);
        body
    };
    let mut empty = whole.clone();
    empty["object_digests"] = json!([]);
    empty["copies"] = json!([]);
    empty["object_count"] = json!(0);
    for (body, named) in [
        (without(0), "blob \"state\""),
        (without(2), "its memory chain"),
        (without(3), "its rootfs chain"),
        (empty, "invalid"),
    ] {
        let answer = make_ready(&cell, &id, body).await;
        answer.refused(400, "invalid_request");
        let said = answer.body["message"].as_str().unwrap();
        assert!(said.contains(named), "{said}");
        is_still_sealed(&cell, &id).await;
    }
    let mut misspelt = whole.clone();
    misspelt["object_digests"][1] = json!("sha256:abc");
    let answer = make_ready(&cell, &id, misspelt).await;
    answer.refused(400, "invalid_request");
    is_still_sealed(&cell, &id).await;
    let made = make_ready(&cell, &id, whole.clone()).await;
    let kept = &made.expect(200)["record"]["object_digests"];
    let sorted = |list: &Value| {
        let mut names: Vec<String> = serde_json::from_value(list.clone()).unwrap();
        names.sort();
        names
    };
    assert_eq!(sorted(kept), sorted(&whole["object_digests"]));
}

/// Whoever names a digest of another tenant's data would be given the data.
#[tokio::test]
async fn an_artifact_names_no_object_that_its_owner_may_not_read() {
    let cell = Cell::new().await;
    let (a, b) = (tenant(&cell, "a").await, tenant(&cell, "b").await);
    let policy = tenant_policy(&a, "grants");
    cell.post("/internal/v1/tenants/policies", API, policy)
        .await
        .expect(200);
    let register = async |n: u128, grants: Value| {
        let mut body = registration(&a, &format!("t{n}"), &template_artifact(&a, n), "o1");
        body["grants"] = grants;
        // Every version holds the one object.
        let shared = digest("the shared object");
        push(&mut body, &shared);
        body["copies"][2]["new"] = json!(n == 1);
        cell.post(TEMPLATES, API, body).await.expect(201);
        shared
    };
    let theirs = register(1, json!([])).await;
    let id = sealed(&cell, &b, 1).await;
    let naming = |id: &str, n: u128| {
        let mut body = ready(id, op(n), "b");
        push(&mut body, &theirs);
        body["copies"][2]["new"] = json!(false);
        body["object_count"] = json!(3);
        body
    };
    let answer = make_ready(&cell, &id, naming(&id, 1)).await;
    // It is told that no copy of that name can be reused, which is what a name that nobody holds
    // would be told.
    assert_eq!(answer.expect(200)["outcome"], "stale_copies");
    assert_eq!(answer.body["record"], Value::Null);
    is_still_sealed(&cell, &id).await;
    // Its own content is its own.
    let own = sealed(&cell, &b, 2).await;
    let made = make_ready(&cell, &own, ready(&own, op(2), "of b alone")).await;
    made.expect(200);
    register(2, json!([b])).await;
    let made = make_ready(&cell, &id, naming(&id, 1)).await;
    assert_eq!(made.expect(200)["outcome"], "ready");
}

#[tokio::test]
async fn an_artifact_is_read_by_its_owner_its_grantees_and_anyone_once_published() {
    let cell = Cell::new().await;
    let mut tenants = Vec::new();
    for name in ["v", "a", "b", "c"] {
        tenants.push(tenant(&cell, name).await);
    }
    let [v, a, b, c] = <[String; 4]>::try_from(tenants).unwrap();
    for (owner, sharing) in [(&v, "publish"), (&a, "grants")] {
        let policy = tenant_policy(owner, sharing);
        cell.post("/internal/v1/tenants/policies", API, policy)
            .await
            .expect(200);
    }
    let register = async |owner: &str, id: &str, name: &str, grants: Value| {
        let mut body = registration(owner, name, id, "o1");
        body["grants"] = grants;
        cell.post(TEMPLATES, API, body).await.expect(201);
        id.to_owned()
    };
    let public = template_artifact(&v, 1).replacen("art1-", "art1-pub-", 1);
    let public = register(&v, &public, "public", json!([])).await;
    let granted = register(&a, &template_artifact(&a, 2), "granted", json!([b])).await;
    let private = register(&a, &template_artifact(&a, 3), "private", json!([])).await;
    let of_b = register(&b, &template_artifact(&b, 4), "own", json!([])).await;
    let read = async |id: &str, reader: &str| {
        cell.get(&format!("{ARTIFACTS}/{id}?reader={reader}"), API)
            .await
    };
    for reader in [&v, &a, &b, &c] {
        read(&public, reader).await.expect(200);
    }
    for (id, readers, others) in [
        (&granted, vec![&a, &b], vec![&c, &v]),
        (&private, vec![&a], vec![&b, &c]),
    ] {
        for reader in readers {
            read(id, reader).await.expect(200);
        }
        for other in others {
            let denied = read(id, other).await;
            denied.refused(404, "not_found");
            // The answer is that of an artifact that is not there.
            let nobody_s = template_artifact(&a, 99);
            let absent = read(&nobody_s, other).await;
            let said = denied.body["message"].as_str().unwrap();
            assert_eq!(said.replace(id, &nobody_s), absent.body["message"]);
        }
    }
    // The mark of a published artifact is of its ID: put on another's, it names nothing.
    let forged = private.replacen("art1-", "art1-pub-", 1);
    for reader in [&a, &b] {
        read(&forged, reader).await.refused(404, "not_found");
    }
    let list = async |of: &str| {
        let body = json!({"tenant_id": of, "kind": null, "limit": 10});
        let list = cell.post(&format!("{ARTIFACTS}/query"), API, body).await;
        let list = list.expect(200)["artifacts"].as_array().unwrap().iter();
        let mut ids: Vec<String> = list
            .map(|a| a["artifact_id"].as_str().unwrap().to_owned())
            .collect();
        ids.sort();
        ids
    };
    let sorted = |ids: &[&String]| {
        let mut ids: Vec<String> = ids.iter().map(|id| (*id).clone()).collect();
        ids.sort();
        ids
    };
    // What a tenant lists is what it owns and what it was given; the rest of the cell's published
    // artifacts it reads by their names.
    assert_eq!(list(&b).await, sorted(&[&granted, &of_b]));
    assert_eq!(list(&a).await, sorted(&[&granted, &private]));
    assert!(list(&c).await.is_empty());
}

#[tokio::test]
async fn a_published_artifact_is_staged_where_its_owner_s_policy_allows_one() {
    let cell = Cell::new().await;
    let t = tenant(&cell, "acme").await;
    let public = template_artifact(&t, 1).replacen("art1-", "art1-pub-", 1);
    let staged = async |id: &str, n: u128| {
        let mut body = stage(id, op(n), "snapshot");
        body["tenant_id"] = json!(t);
        cell.post(ARTIFACTS, ADMIN, body).await
    };
    for sharing in [None, Some("none"), Some("grants")] {
        if let Some(sharing) = sharing {
            let policy = tenant_policy(&t, sharing);
            let set = cell.post("/internal/v1/tenants/policies", API, policy);
            set.await.expect(200);
        }
        staged(&public, 1).await.refused(403, "forbidden");
        assert_eq!(cell.record(&public).await, Value::Null, "{sharing:?}");
    }
    staged(&template_artifact(&t, 2), 2).await.expect(201);
    let policy = tenant_policy(&t, "publish");
    cell.post("/internal/v1/tenants/policies", API, policy)
        .await
        .expect(200);
    staged(&public, 1).await.expect(201);
}

// ---- the row

/// What the row's body holds could be written back with an old count over a new one.
#[tokio::test]
async fn a_record_s_body_holds_neither_its_count_nor_its_contents() {
    let cell = Cell::new().await;
    let id = ready_startup(&cell, TENANT, 1).await;
    let hold = |holder: &'static str| {
        cell.write(|tx| artifacts::add_ref(tx, &id, holder, artifacts::refs::PARENT))
            .unwrap()
    };
    assert!(hold("one"));
    let row = cell
        .read(|tx| tx.get(Table::Artifacts, &[Stored::text(&id)], Lock::None))
        .unwrap()
        .unwrap();
    let body: Value = serde_json::from_str(row.text("body").unwrap()).unwrap();
    assert!(matches!(body["refcount"], Value::Null) || body["refcount"] == 0);
    assert_eq!(body["manifest"], Value::Null);
    assert!(matches!(body["object_digests"], Value::Null) || body["object_digests"] == json!([]));
    let whole = cell.record(&id).await;
    assert_eq!(whole["refcount"], 1);
    assert_eq!(whole["object_digests"].as_array().unwrap().len(), 2);
    assert_eq!(whole["manifest"]["artifact_id"], id);

    let mut read_before = cell
        .read(|tx| artifacts::load(tx, &id, Lock::None, false))
        .unwrap()
        .unwrap();
    assert!(hold("two"));
    read_before.record.created_by = "someone else".to_owned();
    cell.write(|tx| artifacts::save(tx, &mut read_before.clone(), false))
        .unwrap();
    let after = cell.record(&id).await;
    assert_eq!(after["created_by"], "someone else");
    assert_eq!(after["refcount"], 2);
    assert_eq!(after["manifest"], whole["manifest"]);
    assert_eq!(after["object_digests"], whole["object_digests"]);
}

/// A reference is a row, so one that is dropped twice is not dropped for another holder.
#[tokio::test]
async fn a_reference_is_counted_once_and_dropped_once() {
    let cell = Cell::new().await;
    let id = ready_startup(&cell, TENANT, 1).await;
    let add = |id: &str, holder: &str| {
        cell.write(|tx| artifacts::add_ref(tx, id, holder, artifacts::refs::PARENT))
    };
    let drop_one = |id: &str, holder: &str| {
        cell.write(|tx| artifacts::drop_ref(tx, id, holder))
            .unwrap()
    };
    let count = async || cell.record(&id).await["refcount"].as_u64().unwrap();
    assert_eq!(count().await, 0);
    assert!(add(&id, "one").unwrap());
    assert!(!add(&id, "one").unwrap());
    assert!(add(&id, "two").unwrap());
    assert_eq!(count().await, 2);
    assert_eq!(drop_one(&id, "one"), Some(1));
    assert_eq!(drop_one(&id, "one"), None);
    assert_eq!(count().await, 1);
    assert_eq!(drop_one(&id, "two"), Some(0));
    assert_eq!(drop_one(&id, "two"), None);
    assert_eq!(count().await, 0);
    let nobody_s = template_artifact(TENANT, 99);
    assert_eq!(drop_one(&nobody_s, "one"), None);
    assert!(add(&nobody_s, "one").is_err());
}

/// The bytes of an archive are the sandbox's for as long as it is archived.
#[tokio::test]
async fn an_archive_s_objects_are_reached_until_its_sandbox_is_killed() {
    let cell = Cell::new().await;
    let sb = sandbox(TAG_A, 1);
    let commit = Commit::new(&sb, 0, 1);
    let artifact = &commit.request()["artifact"];
    let objects: Vec<String> = serde_json::from_value(artifact["object_digests"].clone()).unwrap();
    let reached = async || cell.reached("o1", &objects).await.len();
    assert_eq!(reached().await, 0);
    let body = commit.body(&cell.a);
    assert_eq!(cell.commit(body).await, "committed");
    cell.clock.advance(30 * 86_400_000);
    assert_eq!(reached().await, objects.len());
    let kill = killed(archived(&commit), 100);
    cell.command(&sb, kill).await.expect(200);
    let record = cell.record(&commit.artifact_id()).await;
    assert_eq!(record["state"], "deleting");
    assert_eq!(record["deleted_at"], cell.clock_ms());
    // A start that began before the kill may read them for an hour more.
    cell.clock.advance(3_600_001);
    assert_eq!(reached().await, 0);
}
